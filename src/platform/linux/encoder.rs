//! Writes H.264 and AAC into an MP4 file with GStreamer.

use std::cell::RefCell;
use std::io::{PipeWriter, Read, Write, pipe};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

use super::video::{Picture, Source, gstreamer};
use crate::recorder::{Res, VideoConfig};
use crate::timeline::SECOND;

pub fn load() {}

/// Nothing to prepare here.
pub struct Warm;

pub fn warm() -> Warm {
    Warm
}

struct Running {
    child: Child,
    video: ChildStdin,
    sound: Option<PipeWriter>,
    /// Pictures written so far. GStreamer gets them without a time, so a
    /// missing one is replaced by repeating the next.
    written: i64,
}

pub struct Encoder {
    running: RefCell<Running>,
    fps: i64,
}

fn has(element: &str) -> bool {
    Command::new("gst-inspect-1.0").args(["--exists", element]).status().is_ok_and(|s| s.success())
}

fn first(kind: &str, elements: &[(&str, String)]) -> Res<String> {
    let found = elements.iter().find(|(name, _)| has(name)).map(|(name, options)| format!("{name} {options}"));
    found.ok_or_else(|| format!("GStreamer has no {kind} encoder, install its plugins").into())
}

impl Encoder {
    pub fn create(path: &Path, config: &VideoConfig, _: &Source) -> Res<Encoder> {
        let ((w, h), fps) = (config.size, config.fps);
        let (bits, thousands) = (config.bitrate, config.bitrate / 1000);
        let h264 = first(
            "H.264",
            &[
                ("x264enc", format!("speed-preset=veryfast bitrate={thousands} key-int-max={}", fps * 4)),
                ("openh264enc", format!("bitrate={bits} gop-size={}", fps * 4)),
                ("vah264enc", format!("bitrate={thousands}")),
            ],
        )?;
        // The two tracks do not arrive at the same moment.
        const WAIT: &str = "queue max-size-time=3000000000 max-size-buffers=0 max-size-bytes=0";
        // Written at once, so that a crash loses only the last fragment.
        const FILE: &str = "filesink buffer-mode=unbuffered";
        let mut pipeline = format!(
            "fdsrc fd=0 blocksize={} ! rawvideoparse format=bgrx width={w} height={h} framerate={fps}/1 ! videoconvert ! video/x-raw,format=I420 ! {h264} ! h264parse ! {WAIT} ! mp4mux name=mux fragment-duration=1000",
            w * h * 4
        );
        let sound = config.audio_bytes.map(|bytes| -> Res<_> {
            let bits = bytes * 8;
            let aac = first("AAC", &["fdkaacenc", "avenc_aac", "voaacenc"].map(|name| (name, format!("bitrate={bits}"))))?;
            pipeline += &format!(
                " ! {FILE} fdsrc fd=3 ! rawaudioparse format=pcm pcm-format=s16le sample-rate=48000 num-channels=2 ! audioconvert ! {aac} ! aacparse ! {WAIT} ! mux."
            );
            Ok(pipe()?)
        });
        let (extra, sound): (Option<OwnedFd>, _) = match sound.transpose()? {
            Some((read, write)) => (Some(read.into()), Some(write)),
            None => {
                pipeline += &format!(" ! {FILE}");
                (None, None)
            }
        };
        let mut command = gstreamer(&pipeline, path, extra.as_ref());
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("GStreamer (gst-launch-1.0): {e}"))?;
        let video = child.stdin.take().ok_or("no input")?;
        Ok(Encoder { running: RefCell::new(Running { child, video, sound, written: 0 }), fps: fps.into() })
    }

    pub fn write_frame(&self, picture: &Picture, at: i64) -> Res<()> {
        let mut r = self.running.borrow_mut();
        let number = (at * self.fps + SECOND / 2) / SECOND;
        while r.written <= number {
            if let Err(e) = r.video.write_all(picture) {
                return Err(r.complaint(&e.to_string()).into());
            }
            r.written += 1;
        }
        Ok(())
    }

    pub fn write_sound(&self, pcm: &[i16], _at: i64) -> Res<()> {
        let mut r = self.running.borrow_mut();
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        if let Some(Err(e)) = r.sound.as_mut().map(|s| s.write_all(&bytes)) {
            return Err(r.complaint(&e.to_string()).into());
        }
        Ok(())
    }

    pub fn finish(self) -> Res<()> {
        let Running { mut child, video, sound, .. } = self.running.into_inner();
        drop((video, sound));
        let mut text = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut text);
        }
        if child.wait()?.success() { Ok(()) } else { Err(format!("GStreamer: {}", text.trim().replace('\n', " ")).into()) }
    }
}

impl Running {
    /// Why GStreamer ended.
    fn complaint(&mut self, otherwise: &str) -> String {
        let _ = self.child.kill();
        let mut text = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut text);
        }
        let text = text.trim();
        format!("GStreamer: {}", if text.is_empty() { otherwise } else { text }.replace('\n', " "))
    }
}
