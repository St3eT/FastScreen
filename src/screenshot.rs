//! A picture of the whole desktop and saving parts of it.

use std::fs;
use std::io::{self, BufWriter};
use std::path::Path;

use crate::geometry::Rect;
use crate::settings::ImageFormat;

/// Top-down BGRA pixels, always opaque.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// The desktop as it was when the selection opened.
pub struct Frozen {
    pub origin: (i32, i32),
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

impl Frozen {
    /// The same desktop with `image` at `at`, in screen pixels.
    pub fn with(&self, image: &Image, at: (i32, i32)) -> Frozen {
        let mut bgra = self.bgra.clone();
        let (x, y) = (at.0 - self.origin.0, at.1 - self.origin.1);
        let (left, right) = (x.max(0), (x + image.w as i32).min(self.w));
        for row in y.max(0)..(y + image.h as i32).min(self.h) {
            if left < right {
                let from = (((row - y) * image.w as i32 + left - x) * 4) as usize;
                let to = ((row * self.w + left) * 4) as usize;
                let n = ((right - left) * 4) as usize;
                bgra[to..to + n].copy_from_slice(&image.bgra[from..from + n]);
            }
        }
        Frozen { bgra, ..*self }
    }

    /// `r` is in screen pixels; anything outside the desktop is left out.
    pub fn crop(&self, r: Rect) -> Image {
        let (left, top) = ((r.x - self.origin.0).max(0), (r.y - self.origin.1).max(0));
        let right = (r.right() - self.origin.0).clamp(left, self.w.max(left));
        let bottom = (r.bottom() - self.origin.1).clamp(top, self.h.max(top));
        let mut bgra = Vec::with_capacity(((right - left) * (bottom - top) * 4) as usize);
        for y in top..bottom {
            let row = (y * self.w) as usize;
            bgra.extend_from_slice(&self.bgra[(row + left as usize) * 4..(row + right as usize) * 4]);
        }
        bgra.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Image { w: (right - left) as u32, h: (bottom - top) as u32, bgra }
    }
}

pub fn encode(image: &Image, format: ImageFormat, jpeg_quality: u8) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    match format {
        ImageFormat::Png => {
            let mut e = png::Encoder::new(BufWriter::new(&mut out), image.w, image.h);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::Fast);
            let rgb: Vec<u8> = image.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
            let mut w = e.write_header()?;
            w.write_image_data(&rgb)?;
            w.finish()?;
        }
        ImageFormat::Jpeg => {
            let e = jpeg_encoder::Encoder::new(&mut out, jpeg_quality);
            e.encode(&image.bgra, image.w as u16, image.h as u16, jpeg_encoder::ColorType::Bgra).map_err(io::Error::other)?;
        }
    }
    Ok(out)
}

/// Reads a PNG picture. Transparency is kept.
pub fn decode(png: &[u8]) -> io::Result<Image> {
    let mut d = png::Decoder::new(io::Cursor::new(png));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = d.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or_else(|| io::Error::other("the picture is too large"))?];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    let bgra = match info.color_type {
        png::ColorType::Rgba => {
            data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
            data
        }
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        other => return Err(io::Error::other(format!("unexpected picture: {other:?}"))),
    };
    Ok(Image { w: info.width, h: info.height, bgra })
}

pub fn save(image: &Image, path: &Path, format: ImageFormat, jpeg_quality: u8) -> io::Result<()> {
    let bytes = encode(image, format, jpeg_quality)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4 × 3 desktop starting at (-2, -1); each pixel holds its own position.
    fn desktop() -> Frozen {
        let mut bgra = vec![];
        for y in 0..3u8 {
            for x in 0..4u8 {
                bgra.extend([x, y, 100 + x, 0]);
            }
        }
        Frozen { origin: (-2, -1), w: 4, h: 3, bgra }
    }

    #[test]
    fn picture_over_the_desktop_is_cut_at_its_edges() {
        let image = Image { w: 3, h: 2, bgra: (1..=6).flat_map(|i| [200 + i; 4]).collect() };
        let blue = |at| desktop().with(&image, at).bgra.chunks(4).map(|p| p[0]).collect::<Vec<_>>();
        assert_eq!(blue((-1, 0)), [0, 1, 2, 3, 0, 201, 202, 203, 0, 204, 205, 206]);
        assert_eq!(blue((-3, -2)), [205, 206, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3]);
        assert_eq!(blue((50, 0)), [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3]);
    }

    #[test]
    fn crop_counts_from_the_desktop_origin() {
        let i = desktop().crop(Rect { x: -1, y: 0, w: 2, h: 2 });
        assert_eq!((i.w, i.h), (2, 2));
        assert_eq!(i.bgra, [1, 1, 101, 255, 2, 1, 102, 255, 1, 2, 101, 255, 2, 2, 102, 255]);
    }

    #[test]
    fn crop_never_reads_outside() {
        let i = desktop().crop(Rect { x: 1, y: 1, w: 50, h: 50 });
        assert_eq!((i.w, i.h, i.bgra.len()), (1, 1, 4));
    }

    #[test]
    fn png_keeps_every_pixel() {
        let i = desktop().crop(Rect { x: -2, y: -1, w: 4, h: 3 });
        let bytes = encode(&i, ImageFormat::Png, 90).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut out = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut out).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (4, 3, png::ColorType::Rgb));
        let expected: Vec<u8> = i.bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        assert_eq!(&out[..info.buffer_size()], expected);
    }

    #[test]
    fn jpeg_quality_changes_the_size() {
        let mut seed = 1u32;
        let bgra = (0..64 * 64 * 4).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
        let i = Image { w: 64, h: 64, bgra };
        let (low, high) = (encode(&i, ImageFormat::Jpeg, 10).unwrap(), encode(&i, ImageFormat::Jpeg, 95).unwrap());
        assert_eq!(&low[..3], [0xFF, 0xD8, 0xFF]);
        assert!(low.len() * 2 < high.len());
    }

    #[test]
    fn png_reads_back_the_same() {
        let i = desktop().crop(Rect { x: -2, y: -1, w: 3, h: 2 });
        let back = decode(&encode(&i, ImageFormat::Png, 0).unwrap()).unwrap();
        assert_eq!((back.w, back.h, back.bgra), (3, 2, i.bgra));
        assert!(decode(b"GIF89a").is_err());
    }

    #[test]
    fn unwritable_folder_is_an_error() {
        let i = desktop().crop(Rect { x: -2, y: -1, w: 1, h: 1 });
        assert!(save(&i, Path::new(if cfg!(windows) { r"Q:\nowhere\a.png" } else { "/nowhere/a.png" }), ImageFormat::Png, 90).is_err());
    }
}
