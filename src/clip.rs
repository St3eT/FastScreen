//! Finished videos: showing a picture at a chosen time and saving a part.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::app::{Msg, post};
use crate::gif;
use crate::log::log;
use crate::platform::clip::{Reader, Shot, cut};
use crate::recorder::Res;
use crate::screenshot::Image;
use crate::timeline::SECOND;

/// How far work has got, and whether it should stop.
#[derive(Default)]
pub struct Progress {
    thousandths: AtomicU32,
    stop: AtomicBool,
}

impl Progress {
    pub fn set(&self, part: f32) {
        self.thousandths.store((part.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
    }

    pub fn part(&self) -> f32 {
        self.thousandths.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Size that fits into `limit` and keeps the shape. Never larger than before.
pub fn fit((w, h): (u32, u32), limit: (u32, u32)) -> (u32, u32) {
    let part = (f64::from(limit.0) / f64::from(w)).min(f64::from(limit.1) / f64::from(h)).min(1.0);
    let side = |v: u32| ((f64::from(v) * part).round() as u32).max(1);
    (side(w), side(h))
}

/// Every new pixel is the average of those it replaces.
pub fn shrink(image: &Image, (w, h): (u32, u32)) -> Image {
    if (image.w, image.h) == (w, h) {
        return Image { w, h, bgra: image.bgra.clone() };
    }
    let edge = |i: u32, from: u32, to: u32| (u64::from(i) * u64::from(from) / u64::from(to)) as usize;
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (top, bottom) = (edge(y, image.h, h), edge(y + 1, image.h, h).max(edge(y, image.h, h) + 1));
        for x in 0..w {
            let (left, right) = (edge(x, image.w, w), edge(x + 1, image.w, w).max(edge(x, image.w, w) + 1));
            let mut sum = [0u32; 3];
            for row in top..bottom {
                let at = row * image.w as usize;
                for p in image.bgra[(at + left) * 4..(at + right) * 4].as_chunks::<4>().0 {
                    sum.iter_mut().zip(p).for_each(|(s, v)| *s += u32::from(*v));
                }
            }
            let count = ((bottom - top) * (right - left)) as u32;
            bgra.extend(sum.map(|s| (s / count) as u8));
            bgra.push(255);
        }
    }
    Image { w, h, bgra }
}

/// Finds the picture shown at any time.
pub struct Finder {
    pub reader: Reader,
    current: Option<Shot>,
    next: Option<Shot>,
}

impl Finder {
    pub fn new(reader: Reader) -> Self {
        Self { reader, current: None, next: None }
    }

    /// Whether another picture than the last time is shown at `t`, and the picture.
    pub fn at(&mut self, t: i64) -> Res<(bool, Option<&Shot>)> {
        let near = self.current.as_ref().is_some_and(|c| c.at() <= t && t - c.at() < SECOND);
        let mut changed = false;
        if !near {
            self.reader.seek(t)?;
            self.current = self.reader.read()?;
            self.next = self.reader.read()?;
            changed = true;
        }
        while let Some(n) = self.next.take_if(|n| n.at() <= t) {
            self.current = Some(n);
            self.next = self.reader.read()?;
            changed = true;
        }
        Ok((changed, self.current.as_ref()))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub size: (u32, u32),
    pub length: i64,
    pub frame: i64,
}

#[derive(Default)]
struct Shared {
    wanted: Option<i64>,
    stop: bool,
    info: Option<Result<Info, ()>>,
    picture: Option<Image>,
}

/// Decodes pictures for the preview on its own thread. Only the last asked for matters.
pub struct Preview {
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

impl Preview {
    /// Pictures are made to fit into `limit`.
    pub fn open(path: PathBuf, limit: (u32, u32)) -> std::io::Result<Preview> {
        let shared = Arc::new((Mutex::new(Shared { wanted: Some(0), ..Default::default() }), Condvar::new()));
        let s = shared.clone();
        thread::Builder::new().name("preview".into()).spawn(move || {
            if let Err(e) = decode(&path, limit, &s) {
                log(&format!("video preview: {e}"));
                s.0.lock().unwrap().info = Some(Err(()));
            }
        })?;
        Ok(Preview { shared })
    }

    pub fn ask(&self, at: i64) {
        self.shared.0.lock().unwrap().wanted = Some(at);
        self.shared.1.notify_one();
    }

    /// `None` until the file is open, an error when it cannot be shown.
    pub fn info(&self) -> Option<Result<Info, ()>> {
        self.shared.0.lock().unwrap().info
    }

    /// A picture that arrived since the last call.
    pub fn take(&self) -> Option<Image> {
        self.shared.0.lock().unwrap().picture.take()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_one();
    }
}

fn decode(path: &Path, limit: (u32, u32), (shared, changed): &(Mutex<Shared>, Condvar)) -> Res<()> {
    let reader = Reader::open(path)?;
    let info = Info { size: reader.size(), length: reader.length(), frame: reader.frame_length() };
    let size = fit(info.size, limit);
    let mut finder = Finder::new(reader);
    shared.lock().unwrap().info = Some(Ok(info));
    loop {
        let at = {
            let mut s = changed.wait_while(shared.lock().unwrap(), |s| s.wanted.is_none() && !s.stop).unwrap();
            if s.stop {
                return Ok(());
            }
            s.wanted.take().unwrap_or_default()
        };
        if let (true, Some(shot)) = finder.at(at)? {
            let picture = shrink(&shot.image()?, size);
            shared.lock().unwrap().picture = Some(picture);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Video,
    Gif,
}

/// Saves a part of a video in the background. Dropping it stops the work.
pub struct Export {
    pub progress: Arc<Progress>,
    thread: Option<JoinHandle<()>>,
}

impl Export {
    /// Ends with [`Msg::Exported`], unless it is stopped.
    pub fn start(from: PathBuf, to: PathBuf, part: (i64, i64), format: Format) -> std::io::Result<Export> {
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let thread = thread::Builder::new().name("export".into()).spawn(move || {
            let result = match format {
                Format::Video => cut(&from, &to, part, &p),
                Format::Gif => gif::write(&from, &to, part, &p),
            };
            let stopped = p.stopped();
            if result.is_err() || stopped {
                let _ = fs::remove_file(&to);
            }
            if !stopped {
                post(Msg::Exported(format, result.map(|()| to).map_err(|e| e.to_string())));
            }
        })?;
        Ok(Export { progress, thread: Some(thread) })
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        self.progress.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_only_get_smaller_and_keep_their_shape() {
        assert_eq!(fit((1920, 1080), (800, 800)), (800, 450));
        assert_eq!(fit((300, 1200), (800, 800)), (200, 800));
        assert_eq!(fit((640, 360), (800, 800)), (640, 360));
        assert_eq!(fit((4000, 2), (800, 800)), (800, 1));
    }

    #[test]
    fn smaller_picture_has_the_average_colours() {
        // Columns 0, 100, 200 and 40.
        let row: Vec<u8> = [0u8, 100, 200, 40].into_iter().flat_map(|v| [v, v, v, 255]).collect();
        let image = Image { w: 4, h: 2, bgra: row.repeat(2) };
        let small = shrink(&image, (2, 1));
        assert_eq!((small.w, small.h, small.bgra), (2, 1, vec![50, 50, 50, 255, 120, 120, 120, 255]));
    }
}
