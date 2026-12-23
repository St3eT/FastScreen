//! Records a screen region with sound into an MP4 file.

mod audio;
mod encoder;
mod video;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

use crate::geometry::{Rect, video_size};
use crate::mixer::{Mixer, RATE};
use crate::settings::{Quality, RecordOptions};
use crate::timeline::{FramePacer, SECOND, Timeline};
use crate::win::now;

pub use audio::microphones;

/// Largest video the encoder reliably takes, see docs/trial-result.md.
pub const MAX_VIDEO: (u32, u32) = (4096, 2304);
/// Sound is written this late, so packets from every source have arrived.
const AUDIO_DELAY: i64 = SECOND / 5;

pub type RecordError = Box<dyn Error + Send + Sync>;
type Res<T> = Result<T, RecordError>;

pub struct RecordRequest {
    pub region: Rect,
    /// `HMONITOR` of the monitor containing the region.
    pub monitor: isize,
    pub options: RecordOptions,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioSource {
    System,
    Microphone,
}

#[derive(Debug)]
pub enum RecorderEvent {
    AudioLost(AudioSource),
    Finished(PathBuf),
    /// Ended by itself; `saved` is the playable part, if any.
    Failed { saved: Option<PathBuf>, reason: String },
}

const RUN: u8 = 0;
const STOP: u8 = 1;
const DISCARD: u8 = 2;

/// State shared by the recorder's threads.
struct Session {
    timeline: Mutex<Timeline>,
    command: AtomicU8,
    /// Sound threads outlive the stop command until the last packets are in.
    listening: AtomicBool,
    on_event: Mutex<Box<dyn Fn(RecorderEvent) + Send>>,
}

impl Session {
    fn running(&self) -> bool {
        self.command.load(Ordering::SeqCst) == RUN
    }

    fn listening(&self) -> bool {
        self.listening.load(Ordering::SeqCst)
    }

    fn emit(&self, e: RecorderEvent) {
        (self.on_event.lock().unwrap())(e);
    }
}

pub struct Recorder {
    session: Arc<Session>,
    thread: Option<JoinHandle<()>>,
}

pub struct Watch(Arc<Session>);

impl Watch {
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
    /// Returns once the first frame is captured and the file is open.
    pub fn start(request: RecordRequest, on_event: impl Fn(RecorderEvent) + Send + 'static) -> Result<Recorder, RecordError> {
        let session = Arc::new(Session {
            timeline: Mutex::new(Timeline::new(i64::MAX)),
            command: AtomicU8::new(RUN),
            listening: AtomicBool::new(true),
            on_event: Mutex::new(Box::new(on_event)),
        });
        let (ready, started) = channel();
        let s = session.clone();
        let thread = thread::Builder::new().name("recorder".into()).spawn(move || run(&s, request, ready))?;
        started.recv().map_err(|_| "the recorder thread ended")??;
        Ok(Recorder { session, thread: Some(thread) })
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

fn run(session: &Arc<Session>, request: RecordRequest, ready: Sender<Res<()>>) {
    keep_media_loaded();
    let path = request.path.clone();
    match prepare(&request) {
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            let _ = ready.send(Err(e));
        }
        Ok((source, encoder)) => {
            *session.timeline.lock().unwrap() = Timeline::new(now());
            let _ = ready.send(Ok(()));
            let result = record(session, &request, &source, &encoder);
            session.listening.store(false, Ordering::SeqCst);
            let finalized = encoder.finish();
            drop(source);
            conclude(session, &path, result, finalized);
        }
    }
}

/// Loads COM and Media Foundation once for the whole process. Unloading them
/// between recordings crashes the next one, because threads owned by the
/// encoder and capture outlive the recording for a moment.
fn keep_media_loaded() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| unsafe {
        let _ = CoIncrementMTAUsage();
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    });
}

fn conclude(session: &Session, path: &Path, result: Res<()>, finalized: Res<()>) {
    if session.command.load(Ordering::SeqCst) == DISCARD {
        let _ = std::fs::remove_file(path);
        return;
    }
    let saved = finalized.is_ok().then(|| path.to_owned());
    session.emit(match (result, finalized) {
        (Ok(()), Ok(())) => RecorderEvent::Finished(path.to_owned()),
        (Err(e), _) | (Ok(()), Err(e)) => RecorderEvent::Failed { saved, reason: e.to_string() },
    });
}

fn prepare(request: &RecordRequest) -> Res<(video::Source, encoder::Encoder)> {
    let o = &request.options;
    let (w, h) = video_size(request.region.w, request.region.h, MAX_VIDEO);
    let source = video::Source::start(request.monitor, request.region, (w, h), o.cursor)?;
    let pixels = f64::from(w) * f64::from(h) * f64::from(o.fps);
    let (bits, audio_bytes) = match o.quality {
        Quality::High => (0.15, 24_000),
        Quality::Small => (0.05, 16_000),
    };
    let config = encoder::Config {
        size: (w, h),
        fps: o.fps,
        bitrate: ((pixels * bits) as u32).max(1_000_000),
        audio_bytes: (o.system_audio || o.microphone.is_some()).then_some(audio_bytes),
    };
    let encoder = encoder::Encoder::create(&request.path, &config, &source.device)?;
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
        if let Some(ts) = position.and_then(|p| pacer.due(p)) {
            source.with_frame(|texture| encoder.write_frame(texture, ts))?;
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
