//! Saves a part of a video as a GIF. Only what changed is stored, so a mostly
//! still screen makes a small file.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use gif::{DisposalMethod, Encoder, Frame, Repeat};

use crate::clip::{Finder, Progress, fit, shrink};
use crate::platform::clip::Reader;
use crate::recorder::Res;
use crate::screenshot::Image;
use crate::timeline::SECOND;

/// Hundredths of a second between frames.
const DELAY: u16 = 8;
const LARGEST: (u32, u32) = (800, 800);
/// Longer ones would have hundreds of megabytes.
pub const LONGEST: i64 = 60 * SECOND;
/// Compression of the video changes still pixels this much.
const NOISE: u8 = 8;

/// Puts frames after each other.
struct Writer<W: Write> {
    encoder: Encoder<W>,
    /// What the viewer sees now.
    shown: Vec<u8>,
    size: (u32, u32),
    /// Its delay is known only when the next change comes.
    waiting: Option<Frame<'static>>,
}

impl<W: Write> Writer<W> {
    fn new(out: W, size: (u32, u32)) -> Res<Self> {
        let mut encoder = Encoder::new(out, u16::try_from(size.0)?, u16::try_from(size.1)?, &[])?;
        encoder.set_repeat(Repeat::Infinite)?;
        Ok(Self { encoder, shown: Vec::new(), size, waiting: None })
    }

    fn add(&mut self, image: &Image) -> Res<()> {
        let part = if self.shown.is_empty() { Some((0, 0, self.size.0, self.size.1)) } else { changed(&self.shown, &image.bgra, self.size.0) };
        let Some((x, y, w, h)) = part else {
            self.wait();
            return Ok(());
        };
        let first = self.shown.is_empty();
        if first {
            self.shown = image.bgra.clone();
        }
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            for column in x..x + w {
                let i = ((row * self.size.0 + column) * 4) as usize;
                let new = &image.bgra[i..i + 4];
                if first || differs(&self.shown[i..i + 4], new) {
                    rgba.extend([new[2], new[1], new[0], 255]);
                    self.shown[i..i + 4].copy_from_slice(new);
                } else {
                    rgba.extend([0; 4]);
                }
            }
        }
        let mut frame = Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 10);
        (frame.left, frame.top) = (x as u16, y as u16);
        frame.dispose = DisposalMethod::Keep;
        frame.delay = DELAY;
        frame.buffer = Cow::Owned(frame.buffer.into_owned());
        if let Some(before) = self.waiting.replace(frame) {
            self.encoder.write_frame(&before)?;
        }
        Ok(())
    }

    /// Nothing changed.
    fn wait(&mut self) {
        if let Some(f) = &mut self.waiting {
            f.delay = f.delay.saturating_add(DELAY);
        }
    }

    fn finish(mut self) -> Res<()> {
        if let Some(f) = self.waiting.take() {
            self.encoder.write_frame(&f)?;
        }
        self.encoder.into_inner()?.flush()?;
        Ok(())
    }
}

fn differs(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).take(3).any(|(a, b)| a.abs_diff(*b) > NOISE)
}

/// The smallest rectangle with every difference: left, top, width, height.
fn changed(a: &[u8], b: &[u8], width: u32) -> Option<(u32, u32, u32, u32)> {
    let row = width as usize * 4;
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for (y, (a, b)) in a.chunks_exact(row).zip(b.chunks_exact(row)).enumerate() {
        if a == b {
            continue;
        }
        let different = |x: &u32| differs(&a[*x as usize * 4..][..4], &b[*x as usize * 4..][..4]);
        let (Some(left), Some(right)) = ((0..width).find(different), (0..width).rfind(different)) else { continue };
        let y = y as u32;
        found = Some(found.map_or((left, y, right, y), |(l, t, r, _)| (l.min(left), t, r.max(right), y)));
    }
    found.map(|(l, t, r, b)| (l, t, r - l + 1, b - t + 1))
}

/// Saves the part between two times.
pub fn write(from: &Path, to: &Path, (start, end): (i64, i64), progress: &Progress) -> Res<()> {
    let reader = Reader::open(from)?;
    let size = fit(reader.size(), LARGEST);
    let mut finder = Finder::new(reader);
    let mut out = Writer::new(BufWriter::new(File::create(to)?), size)?;
    let mut t = start;
    while t < end {
        if progress.stopped() {
            return Err("stopped".into());
        }
        match finder.at(t)? {
            (true, Some(shot)) => out.add(&shrink(&shot.image()?, size))?,
            _ => out.wait(),
        }
        progress.set((t - start) as f32 / (end - start) as f32);
        t += i64::from(DELAY) * SECOND / 100;
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(value: u8) -> Image {
        Image { w: 20, h: 10, bgra: [value, value, value, 255].repeat(200) }
    }

    fn with_dot(mut image: Image, x: usize, y: usize) -> Image {
        image.bgra[(y * 20 + x) * 4..][..3].copy_from_slice(&[0, 0, 255]);
        image
    }

    /// Position, size and delay of every frame.
    fn frames(images: &[Image]) -> Vec<(u16, u16, u16, u16, u16)> {
        let path = std::env::temp_dir().join(format!("fastscreen-{}-{:?}.gif", std::process::id(), thread_id()));
        let mut w = Writer::new(File::create(&path).unwrap(), (20, 10)).unwrap();
        images.iter().for_each(|i| w.add(i).unwrap());
        w.finish().unwrap();
        let mut d = gif::DecodeOptions::new().read_info(File::open(&path).unwrap()).unwrap();
        let mut out = vec![];
        while let Some(f) = d.read_next_frame().unwrap() {
            out.push((f.left, f.top, f.width, f.height, f.delay));
        }
        std::fs::remove_file(path).unwrap();
        out
    }

    fn thread_id() -> std::thread::ThreadId {
        std::thread::current().id()
    }

    #[test]
    fn still_picture_is_stored_once() {
        assert_eq!(frames(&[flat(100), flat(100), flat(103)]), [(0, 0, 20, 10, 24)]);
    }

    #[test]
    fn only_the_changed_part_is_stored() {
        let two = with_dot(with_dot(flat(100), 5, 3), 9, 6);
        assert_eq!(frames(&[flat(100), two, flat(100)]), [(0, 0, 20, 10, 8), (5, 3, 5, 4, 8), (5, 3, 5, 4, 8)]);
    }

    /// Each step alone looks like noise, together they are a change.
    #[test]
    fn slow_change_is_not_lost() {
        let images: Vec<_> = (0..10).map(|i| flat(100 + i * 5)).collect();
        assert!(frames(&images).len() >= 4);
    }
}
