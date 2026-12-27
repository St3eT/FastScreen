//! Records a screen region with sound into an MP4 file.

use std::error::Error;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::geometry::{Rect, video_size};
use crate::log::log;
use crate::mixer::{Mixer, RATE};
use crate::mp4;
use crate::platform::system::now;
use crate::platform::presses::Watcher;
use crate::platform::{audio, encoder, video};
use crate::settings::{Hotkey, Quality, RecordOptions};
use crate::timeline::{FramePacer, SECOND, Timeline};

pub use crate::platform::audio::microphones;

/// Largest video the encoder reliably takes, see docs/trial-result.md.
pub const MAX_VIDEO: (u32, u32) = (4096, 2304);
/// Sound is written this late, so packets from every source have arrived.
const AUDIO_DELAY: i64 = SECOND / 5;

pub type RecordError = Box<dyn Error + Send + Sync>;
pub type Res<T> = Result<T, RecordError>;

pub struct RecordRequest {
    pub region: Rect,
    /// [`crate::geometry::MonitorInfo::handle`] of the monitor containing the region.
    pub monitor: isize,
    /// Record this window wherever it goes. The region then only gives the size.
    pub window: Option<isize>,
    pub options: RecordOptions,
    /// The program's own shortcut, which stops the recording and is not shown in it.
    pub hotkey: Option<Hotkey>,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioSource {
    System,
    Microphone,
}

#[derive(Debug)]
pub enum RecorderEvent {
    /// The first picture is in. Says whether a window is followed; `false` also when the
    /// chosen window could not be captured and its place is recorded.
    Started(bool),
    /// Stopped before it started, so there is no file.
    Cancelled,
    AudioLost(AudioSource),
    Finished(PathBuf),
    /// Ended by itself; `saved` is the playable part, if any.
    Failed { saved: Option<PathBuf>, reason: String },
}

const RUN: u8 = 0;
const STOP: u8 = 1;
const DISCARD: u8 = 2;

/// What the encoder is asked for.
pub struct VideoConfig {
    pub size: (u32, u32),
    pub fps: u32,
    pub bitrate: u32,
    /// Bytes per second, `None` without sound.
    pub audio_bytes: Option<u32>,
}

/// State shared by the recorder's threads.
pub struct Session {
    pub timeline: Mutex<Timeline>,
    command: AtomicU8,
    started: AtomicBool,
    /// Sound threads outlive the stop command until the last packets are in.
    listening: AtomicBool,
    on_event: Mutex<Box<dyn Fn(RecorderEvent) + Send>>,
}

impl Session {
    fn running(&self) -> bool {
        self.command.load(Ordering::SeqCst) == RUN
    }

    pub fn listening(&self) -> bool {
        self.listening.load(Ordering::SeqCst)
    }

    pub fn emit(&self, e: RecorderEvent) {
        (self.on_event.lock().unwrap())(e);
    }
}

pub struct Recorder {
    session: Arc<Session>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
}

pub struct Watch(Arc<Session>);

impl Watch {
    pub fn has_started(&self) -> bool {
        self.0.started.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.0.timeline.lock().unwrap().is_paused()
    }

    pub fn elapsed(&self) -> Duration {
        Duration::from_nanos(self.0.timeline.lock().unwrap().elapsed(now()) as u64 * 100)
    }

    pub fn toggle_pause(&self) {
        self.set_paused(!self.is_paused());
    }

    /// Does nothing once the recording is ending.
    fn set_paused(&self, paused: bool) {
        if self.0.running() {
            let mut line = self.0.timeline.lock().unwrap();
            if paused { line.pause(now()) } else { line.resume(now()) }
        }
    }
}

impl Recorder {
    /// Returns at once. [`RecorderEvent::Started`] follows, or `Failed`.
    pub fn begin(request: RecordRequest, on_event: impl Fn(RecorderEvent) + Send + 'static) -> Result<Recorder, RecordError> {
        Self::spawn(request, on_event, |session, result| {
            session.emit(match result {
                Ok(window) => RecorderEvent::Started(window),
                Err(e) => RecorderEvent::Failed { saved: None, reason: e.to_string() },
            });
        })
    }

    /// Like [`Recorder::begin`], but returns once it has started.
    pub fn start(request: RecordRequest, on_event: impl Fn(RecorderEvent) + Send + 'static) -> Result<Recorder, RecordError> {
        let (ready, started) = channel();
        let recorder = Self::spawn(request, on_event, move |_, result| {
            let _ = ready.send(result);
        })?;
        started.recv().map_err(|_| "the recorder thread ended")??;
        Ok(recorder)
    }

    fn spawn(request: RecordRequest, on_event: impl Fn(RecorderEvent) + Send + 'static, ready: impl FnOnce(&Session, Res<bool>) + Send + 'static) -> Res<Recorder> {
        let session = Arc::new(Session {
            timeline: Mutex::new(Timeline::new(i64::MAX)),
            command: AtomicU8::new(RUN),
            started: AtomicBool::new(false),
            listening: AtomicBool::new(true),
            on_event: Mutex::new(Box::new(on_event)),
        });
        let s = session.clone();
        let path = request.path.clone();
        let thread = thread::Builder::new().name("recorder".into()).spawn(move || run(&s, request, ready))?;
        Ok(Recorder { session, thread: Some(thread), path })
    }

    /// The file being written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn pause(&self) {
        self.watch().set_paused(true);
    }

    pub fn resume(&self) {
        self.watch().set_paused(false);
    }

    pub fn is_paused(&self) -> bool {
        self.watch().is_paused()
    }

    pub fn elapsed(&self) -> Duration {
        self.watch().elapsed()
    }

    /// Lets the control panel follow and pause the recording.
    pub fn watch(&self) -> Watch {
        Watch(self.session.clone())
    }

    /// Finishes in the background and ends with an event.
    /// Keep the recorder until then to be able to wait for the file.
    pub fn stop(&self) {
        self.end(STOP);
    }

    /// Like [`Recorder::stop`], but returns only when the file is complete.
    pub fn stop_and_wait(mut self) {
        self.end(STOP);
        self.join();
    }

    /// Deletes the file. No event follows.
    pub fn discard(mut self) {
        self.end(DISCARD);
        self.join();
    }

    fn end(&self, command: u8) {
        // Freezing the clock makes the video end exactly here.
        self.pause();
        self.session.command.store(command, Ordering::SeqCst);
    }

    fn join(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(session: &Arc<Session>, request: RecordRequest, ready: impl FnOnce(&Session, Res<bool>)) {
    encoder::load();
    let path = request.path.clone();
    match prepare(&request) {
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            ready(session, Err(e));
        }
        Ok(unused) if !session.running() => {
            drop(unused);
            let _ = std::fs::remove_file(&path);
            if session.command.load(Ordering::SeqCst) == STOP {
                session.emit(RecorderEvent::Cancelled);
            }
        }
        Ok((source, encoder)) => {
            *session.timeline.lock().unwrap() = Timeline::new(now());
            session.started.store(true, Ordering::SeqCst);
            ready(session, Ok(source.is_window()));
            let result = record(session, &request, &source, &encoder);
            session.listening.store(false, Ordering::SeqCst);
            let finalized = encoder.finish();
            drop(source);
            conclude(session, &path, result, finalized);
        }
    }
}

fn conclude(session: &Session, path: &Path, result: Res<()>, finalized: Res<()>) {
    if session.command.load(Ordering::SeqCst) == DISCARD {
        let _ = std::fs::remove_file(path);
        return;
    }
    // Without the common index the video still plays, only not everywhere.
    let completed = complete(path).inspect_err(|e| log(&format!("index of the video: {e}")));
    let saved = (finalized.is_ok() || completed.is_ok()).then(|| path.to_owned());
    session.emit(match (result, finalized) {
        (Ok(()), Ok(())) => RecorderEvent::Finished(path.to_owned()),
        (Err(e), _) | (Ok(()), Err(e)) => RecorderEvent::Failed { saved, reason: e.to_string() },
    });
}

/// See [`mp4::finish`]. The encoder can hold the file for a moment longer.
pub fn complete(path: &Path) -> std::io::Result<()> {
    let mut left = 20;
    loop {
        match mp4::finish(path) {
            Err(e) if left > 0 && !matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::NotFound | ErrorKind::StorageFull) => {
                left -= 1;
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

fn prepare(request: &RecordRequest) -> Res<(video::Source, encoder::Encoder)> {
    let o = &request.options;
    let (w, h) = video_size(request.region.w, request.region.h, MAX_VIDEO);
    let source = video::Source::start((request.monitor, request.window), request.region, (w, h), o.cursor, o.fps)?;
    let pixels = f64::from(w) * f64::from(h) * f64::from(o.fps);
    let (bits, audio_bytes) = match o.quality {
        Quality::High => (0.15, 24_000),
        Quality::Small => (0.05, 16_000),
    };
    let config = VideoConfig {
        size: (w, h),
        fps: o.fps,
        bitrate: ((pixels * bits) as u32).max(1_000_000),
        audio_bytes: (o.system_audio || o.microphone.is_some()).then_some(audio_bytes),
    };
    let encoder = encoder::Encoder::create(&request.path, &config, &source)?;
    Ok((source, encoder))
}

fn record(session: &Arc<Session>, request: &RecordRequest, source: &video::Source, encoder: &encoder::Encoder) -> Res<()> {
    let o = &request.options;
    let mut inputs = Vec::new();
    if o.system_audio {
        inputs.push((AudioSource::System, None));
    }
    if let Some(id) = &o.microphone {
        inputs.push((AudioSource::Microphone, Some(id.clone())));
    }
    let has_audio = !inputs.is_empty();
    let mixer = Arc::new(Mutex::new(Mixer::new(inputs.len())));
    for (slot, (kind, id)) in inputs.into_iter().enumerate() {
        let (session, mixer) = (session.clone(), mixer.clone());
        thread::Builder::new().name("sound".into()).spawn(move || audio::capture(&session, &mixer, slot, kind, id))?;
    }

    let window = request.window.filter(|_| source.is_window());
    let mut presses = o.presses.then(|| Watcher::new(request.region, request.monitor, window, request.hotkey));
    let mut pacer = FramePacer::new(o.fps);
    let mut sent = 0i64; // sound frames written
    let mut stopped_at = None;
    loop {
        let t = now();
        if session.command.load(Ordering::SeqCst) == DISCARD {
            return Ok(());
        }
        if stopped_at.is_none() && !session.running() {
            stopped_at = Some(t);
        }
        source.check()?;
        let (position, length, late) = {
            let line = session.timeline.lock().unwrap();
            (line.media_time(t), line.elapsed(t), line.media_time(t - AUDIO_DELAY))
        };
        if let Some(p) = &mut presses {
            p.look(t, position.is_some() && stopped_at.is_none());
        }
        if let Some(ts) = position.and_then(|p| pacer.due(p)) {
            source.with_frame(|frame| match &mut presses {
                Some(p) => p.over(frame, t, |marked| encoder.write_frame(marked, ts)),
                None => encoder.write_frame(frame, ts),
            })?;
        }
        let done = stopped_at.is_some_and(|s| t >= s + AUDIO_DELAY || !has_audio);
        if has_audio {
            // While paused, everything up to the pause is written once it is old enough.
            let until = if done { Some(length) } else { late.map(|l| l.min(length)) };
            if let Some(until) = until {
                let pcm = mixer.lock().unwrap().drain(until);
                encoder.write_sound(&pcm, sent * SECOND / RATE)?;
                sent += pcm.len() as i64 / 2;
            }
        }
        if done {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(1));
    }
}
