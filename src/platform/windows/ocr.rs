//! Reads text in pictures with what is built into Windows. Nothing leaves the computer.

use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use crate::platform::TextError;
use crate::screenshot::Image;

pub const AVAILABLE: bool = true;

/// Windows misses small letters, so all but large pictures are read enlarged.
const ENLARGED: u32 = 2;
const LARGE: u32 = 5_000_000;
/// Tiny pictures can be refused.
const SMALLEST: u32 = 50;

impl From<windows::core::Error> for TextError {
    fn from(e: windows::core::Error) -> Self {
        TextError::Other(e.message())
    }
}

/// The first language of the user that Windows can read, else any.
fn engine() -> Result<OcrEngine, TextError> {
    if let Ok(e) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(e);
    }
    let any: Option<Language> = OcrEngine::AvailableRecognizerLanguages()?.into_iter().next();
    any.and_then(|l| OcrEngine::TryCreateFromLanguage(&l).ok()).ok_or(TextError::NoLanguage)
}

/// `times` larger with smooth edges, and at least [`SMALLEST`] on each side.
fn enlarged(image: &Image, times: u32) -> Image {
    let (w, h) = ((image.w * times).max(SMALLEST), (image.h * times).max(SMALLEST));
    // Middles of pixels in the old picture, in 256ths. Its last pixels fill the rest.
    let places = |n: u32, old: u32| -> Vec<(usize, usize, u32)> {
        let place = |i: u32| {
            let at = ((2 * i + 1) * 128 / times).saturating_sub(128).min((old - 1) * 256);
            ((at / 256) as usize, (at / 256 + 1).min(old - 1) as usize, at % 256)
        };
        (0..n).map(place).collect()
    };
    let (columns, rows) = (places(w, image.w), places(h, image.h));
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    let row = |y: usize| &image.bgra[y * image.w as usize * 4..][..image.w as usize * 4];
    for (y, y2, down) in rows {
        let (a, b) = (row(y), row(y2));
        for &(x, x2, right) in &columns {
            for i in 0..4 {
                let across = |r: &[u8]| u32::from(r[x * 4 + i]) * (256 - right) + u32::from(r[x2 * 4 + i]) * right;
                bgra.push(((across(a) * (256 - down) + across(b) * down) >> 16) as u8);
            }
        }
    }
    Image { w, h, bgra }
}

/// The text line by line, empty when there is none.
pub fn read(image: &Image) -> Result<String, TextError> {
    if image.w == 0 || image.h == 0 {
        return Ok(String::new());
    }
    let engine = engine()?;
    let limit = OcrEngine::MaxImageDimension()?;
    let small = image.w * image.h <= LARGE && image.w.max(image.h) * ENLARGED <= limit;
    let image = enlarged(image, if small { ENLARGED } else { 1 });
    let writer = DataWriter::new()?;
    writer.WriteBytes(&image.bgra)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, image.w as i32, image.h as i32)?;
    let mut lines = Vec::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        lines.push(line.Text()?.to_string_lossy());
    }
    Ok(lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarging_keeps_the_picture() {
        let image = Image { w: 60, h: 2, bgra: (0..120).flat_map(|i| [(i % 60) as u8 * 4, if i < 60 { 0 } else { 200 }, 7, 255]).collect() };
        let same = enlarged(&image, 1);
        assert_eq!((same.w, same.h), (60, SMALLEST));
        assert_eq!(same.bgra[..480], image.bgra[..]);
        // Below the picture its last row goes on.
        assert_eq!(same.bgra[same.bgra.len() - 240..], image.bgra[240..]);
        let double = enlarged(&image, 2);
        assert_eq!((double.w, double.h, double.bgra.len()), (120, SMALLEST, 120 * 50 * 4));
        let at = |x: usize, y: usize| double.bgra[(y * 120 + x) * 4..][..4].to_vec();
        assert_eq!((at(0, 0), at(3, 0), at(0, 1)), (vec![0, 0, 7, 255], vec![5, 0, 7, 255], vec![0, 50, 7, 255]));
    }

    /// Text as programs show it, dark on light and the other way round.
    #[test]
    fn small_text_is_read() {
        use crate::ui::canvas::{Align, Font, R, paint_over};
        if engine().is_err() {
            println!("Windows here reads no language");
            return;
        }
        for (paper, ink) in [(255, 0x202020), (30, 0xE0E0E0)] {
            let mut image = Image { w: 420, h: 60, bgra: [paper, paper, paper, 255].repeat(420 * 60) };
            paint_over(image.w, image.h, &mut image.bgra, |c| {
                c.text(R::new(10.0, 5.0, 400.0, 24.0), "Error 1045: Access denied", Font::Text, 14.0, Align::Left, ink);
                c.text(R::new(10.0, 30.0, 400.0, 24.0), "The second line has 27 words", Font::Text, 14.0, Align::Left, ink);
            })
            .unwrap();
            assert_eq!(read(&image), Ok("Error 1045: Access denied\r\nThe second line has 27 words".into()));
        }
        assert_eq!(read(&Image { w: 3, h: 2, bgra: vec![255; 24] }), Ok(String::new()));
    }
}
