//! Captures a part of a monitor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{CVPixelBuffer, kCVPixelFormatType_32BGRA};
use objc2_screen_capture_kit::{SCStreamConfiguration, SCStreamOutputType};

use super::capture::{Carry, Receiver, Stream};
use super::system::part;
use crate::geometry::Rect;
use crate::log::log;
use crate::recorder::Res;

pub type Picture = CVPixelBuffer;

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<Carry<CFRetained<Picture>>>>>,
    lost: AtomicBool,
}

impl Receiver for Arc<Shared> {
    fn sample(&self, buffer: &CMSampleBuffer) {
        // A screen that did not change comes without a picture.
        if let Some(picture) = unsafe { buffer.image_buffer() } {
            *self.latest.lock().unwrap() = Some(Arc::new(Carry(picture)));
        }
    }

    fn ended(&self, reason: String) {
        log(&format!("capture ended: {reason}"));
        self.lost.store(true, Ordering::SeqCst);
    }
}

pub struct Source {
    shared: Arc<Shared>,
    _stream: Stream,
}

impl Source {
    /// `size` is the size of the video; a region one pixel larger is cropped to it.
    pub fn start((monitor, _): (isize, Option<isize>), region: Rect, size: (u32, u32), cursor: bool, fps: u32) -> Res<Source> {
        let unscaled = region.w - size.0 as i32 <= 1 && region.h - size.1 as i32 <= 1;
        let region = if unscaled { Rect { w: size.0 as i32, h: size.1 as i32, ..region } } else { region };
        let shared = Arc::new(Shared::default());
        let stream = unsafe {
            let s = SCStreamConfiguration::new();
            s.setWidth(size.0 as usize);
            s.setHeight(size.1 as usize);
            s.setSourceRect(part(monitor, region).ok_or("the monitor is gone")?);
            s.setScalesToFit(true);
            s.setPixelFormat(kCVPixelFormatType_32BGRA);
            s.setMinimumFrameInterval(CMTime::new(1, fps as i32));
            s.setShowsCursor(cursor);
            // Some of them wait in the encoder.
            s.setQueueDepth(8);
            Stream::start(Some(monitor), &s, SCStreamOutputType::Screen, Box::new(shared.clone()))?
        };
        let began = Instant::now();
        while shared.latest.lock().unwrap().is_none() {
            if shared.lost.load(Ordering::SeqCst) || began.elapsed() > Duration::from_secs(5) {
                return Err("no picture of the screen".into());
            }
            sleep(Duration::from_millis(2));
        }
        Ok(Source { shared, _stream: stream })
    }

    /// Whether a window is followed. Not possible here yet.
    pub fn is_window(&self) -> bool {
        false
    }

    pub fn check(&self) -> Res<()> {
        if self.shared.lost.load(Ordering::SeqCst) { Err("the screen can no longer be captured".into()) } else { Ok(()) }
    }

    pub fn with_frame(&self, f: impl FnOnce(&Picture) -> Res<()>) -> Res<()> {
        let latest = self.shared.latest.lock().unwrap().clone();
        latest.map_or(Ok(()), |p| f(&p.0))
    }
}
