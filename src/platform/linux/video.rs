//! Captures a part of a monitor with GStreamer.

use std::ffi::OsString;
use std::io::Read;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::{portal, system};
use crate::geometry::Rect;
use crate::recorder::Res;

/// Pixels in the order blue, green, red, unused.
pub type Picture = Vec<u8>;

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<Picture>>>,
    lost: AtomicBool,
}

pub struct Source {
    child: Child,
    shared: Arc<Shared>,
    _cast: Option<portal::Cast>,
}

/// GStreamer running the given pipeline, with `extra` as its file 3.
/// `filesink` in it writes into `file`.
pub(super) fn gstreamer(pipeline: &str, file: &Path, extra: Option<&OwnedFd>) -> Command {
    let mut c = Command::new("gst-launch-1.0");
    c.arg("-q");
    for word in pipeline.split_whitespace() {
        c.arg(word);
        if word == "filesink" {
            let mut location = OsString::from("location=");
            location.push(file);
            c.arg(location);
        }
    }
    if let Some(from) = extra.map(AsRawFd::as_raw_fd) {
        let pass = move || {
            let result = unsafe { if from == 3 { libc::fcntl(3, libc::F_SETFD, 0) } else { libc::dup2(from, 3) } };
            if result < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        };
        unsafe { c.pre_exec(pass) };
    }
    c
}

/// `region` is in pixels of the whole desktop, `monitor` is the one it lies in.
fn pipeline(cast: Option<u32>, monitor: Rect, region: Rect, size: (u32, u32), fps: u32, cursor: bool) -> String {
    let (w, h) = size;
    let from = match cast {
        None => format!(
            "ximagesrc use-damage=false show-pointer={cursor} startx={} starty={} endx={} endy={}",
            region.x,
            region.y,
            region.right() - 1,
            region.bottom() - 1
        ),
        // A still screen sends nothing by itself.
        Some(node) => format!(
            "pipewiresrc fd=3 path={node} do-timestamp=true keepalive-time=100 ! videoconvert ! videoscale ! video/x-raw,width={},height={} ! videocrop left={} top={} right={} bottom={}",
            monitor.w,
            monitor.h,
            region.x - monitor.x,
            region.y - monitor.y,
            monitor.right() - region.right(),
            monitor.bottom() - region.bottom()
        ),
    };
    format!("{from} ! videorate ! video/x-raw,framerate={fps}/1 ! videoconvert ! videoscale ! video/x-raw,format=BGRx,width={w},height={h} ! fdsink fd=1 sync=false")
}

impl Source {
    /// `size` is the size of the video; a region one pixel larger is cropped to it.
    pub fn start((monitor, _): (isize, Option<isize>), region: Rect, size: (u32, u32), cursor: bool, fps: u32) -> Res<Source> {
        let monitor = system::monitors().iter().find(|m| m.handle == monitor).ok_or("the monitor is gone")?.rect;
        let unscaled = region.w - size.0 as i32 <= 1 && region.h - size.1 as i32 <= 1;
        let region = if unscaled { Rect { w: size.0 as i32, h: size.1 as i32, ..region } } else { region };
        let cast = portal::is_wayland().then(|| portal::cast(cursor)).transpose()?;
        let pipeline = pipeline(cast.as_ref().map(|c| c.node), monitor, region, size, fps, cursor);
        let mut command = gstreamer(&pipeline, Path::new(""), cast.as_ref().map(|c| &c.pipewire));
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("GStreamer (gst-launch-1.0): {e}"))?;
        let mut out = child.stdout.take().ok_or("no output")?;
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let length = size.0 as usize * size.1 as usize * 4;
        std::thread::spawn(move || {
            loop {
                let mut picture = vec![0; length];
                if out.read_exact(&mut picture).is_err() {
                    break;
                }
                *s.latest.lock().unwrap() = Some(Arc::new(picture));
            }
            s.lost.store(true, Ordering::SeqCst);
        });
        let mut source = Source { child, shared, _cast: cast };
        let began = Instant::now();
        while source.shared.latest.lock().unwrap().is_none() {
            if source.shared.lost.load(Ordering::SeqCst) || began.elapsed() > Duration::from_secs(10) {
                return Err(format!("no picture of the screen: {}", source.complaint()).into());
            }
            sleep(Duration::from_millis(2));
        }
        Ok(source)
    }

    /// What GStreamer wrote before it ended.
    fn complaint(&mut self) -> String {
        let _ = self.child.kill();
        let mut text = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut text);
        }
        text.trim().replace('\n', " ")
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
        latest.map_or(Ok(()), |p| f(&p))
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_is_cut_out_of_its_monitor() {
        let monitor = Rect { x: 1920, y: 0, w: 1000, h: 800 };
        let region = Rect { x: 1930, y: 20, w: 300, h: 200 };
        let x11 = pipeline(None, monitor, region, (300, 200), 30, true);
        assert!(x11.contains("show-pointer=true startx=1930 starty=20 endx=2229 endy=219"), "{x11}");
        let wayland = pipeline(Some(42), monitor, region, (300, 200), 30, true);
        assert!(wayland.contains("path=42") && wayland.contains("left=10 top=20 right=690 bottom=580"), "{wayland}");
    }
}
