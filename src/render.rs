//! Drawing without help from the system, for Linux and Mac. Windows uses
//! Direct2D and this only with the feature `software`, to compare the two.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use cosmic_text::{Attrs, Buffer, Command, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, LayoutGlyph, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap};
use tiny_skia::{FillRule, LineCap, LineJoin, Mask, Path, PathBuilder, Stroke, Transform};

use crate::platform::Result;
use crate::ui::canvas::{Align, Font, R, UPHILL};

/// Fonts of the systems, the first one present is used.
const FAMILIES: [&str; 8] = ["Segoe UI", "Adwaita Sans", "Cantarell", "Ubuntu Sans", "Ubuntu", "Noto Sans", "DejaVu Sans", "Helvetica Neue"];
/// Texts whose layout is remembered.
const REMEMBERED: usize = 500;

/// Lines of glyphs and how the font places them.
struct Layout {
    lines: Vec<(f32, Vec<LayoutGlyph>)>,
    ascent: f32,
    line_height: f32,
}

type LayoutKey = (String, Font, u32, Option<u32>, bool);

struct Texts {
    fonts: FontSystem,
    glyphs: SwashCache,
    family: Option<&'static str>,
    heights: HashMap<Font, (f32, f32)>,
    layouts: HashMap<LayoutKey, Rc<Layout>>,
}

thread_local! {
    static TEXTS: RefCell<Texts> = RefCell::new(Texts::new());
}

impl Texts {
    fn new() -> Texts {
        let fonts = FontSystem::new();
        let has = |name: &str| fonts.db().faces().any(|f| f.families.iter().any(|(n, _)| n == name));
        let family = FAMILIES.into_iter().find(|name| has(name));
        Texts { family, fonts, glyphs: SwashCache::new(), heights: HashMap::new(), layouts: HashMap::new() }
    }

    fn attrs(&self, font: Font) -> Attrs<'static> {
        let weight = if font == Font::Bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        Attrs::new().family(self.family.map_or(Family::SansSerif, Family::Name)).weight(weight)
    }

    /// Ascent and line height of the font at size 1. The library would centre
    /// lines by the glyphs in them, so an emoji would move the text around it.
    fn heights(&mut self, font: Font) -> (f32, f32) {
        if let Some(h) = self.heights.get(&font) {
            return *h;
        }
        let attrs = self.attrs(font);
        let mut b = Buffer::new_empty(Metrics::new(16.0, 20.0));
        b.set_text("x", &attrs, Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let used = b.layout_runs().next().and_then(|r| r.glyphs.first()).map(|g| g.font_id);
        let found = used.and_then(|id| self.fonts.get_font(id, attrs.weight)).map(|f| {
            let (m, em) = (f.metrics(), f32::from(f.metrics().units_per_em));
            (m.ascent / em, (m.ascent - m.descent + m.leading) / em)
        });
        let h = found.unwrap_or((1.0, 1.3));
        self.heights.insert(font, h);
        h
    }

    /// With `wrap` breaks lines at `width`, otherwise shortens the text to it.
    fn layout(&mut self, text: &str, font: Font, size: f32, width: Option<f32>, wrap: bool) -> Rc<Layout> {
        let key = (text.to_owned(), font, size.to_bits(), width.map(f32::to_bits), wrap);
        if let Some(l) = self.layouts.get(&key) {
            return l.clone();
        }
        let (ascent, line_height) = self.heights(font);
        let (ascent, line_height) = (ascent * size, line_height * size);
        let mut b = Buffer::new_empty(Metrics::new(size, line_height));
        b.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        if !wrap && width.is_some() {
            b.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        }
        b.set_size(width, None);
        b.set_text(text, &self.attrs(font), Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let lines = b.layout_runs().map(|r| (r.line_w, r.glyphs.to_vec())).collect();
        let layout = Rc::new(Layout { lines, ascent, line_height });
        if self.layouts.len() >= REMEMBERED {
            self.layouts.clear();
        }
        self.layouts.insert(key, layout.clone());
        layout
    }
}

/// Width and height of `text`; with `width` it wraps to that width.
pub fn measure(text: &str, font: Font, size: f32, width: Option<f32>) -> (f32, f32) {
    let l = TEXTS.with_borrow_mut(|t| t.layout(text, font, size, width, width.is_some()));
    let widest = l.lines.iter().map(|l| l.0).fold(0.0, f32::max);
    (widest.ceil(), (l.lines.len().max(1) as f32 * l.line_height).ceil())
}

/// Loads the fonts, which takes a moment.
pub fn warm_up() {
    measure("A", Font::Text, 13.0, None);
}

/// Top-down BGRA pixels.
pub struct Bitmap {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

/// Whole pixels from (left, top) up to (right, bottom).
#[derive(Clone, Copy)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    fn of(r: R) -> Area {
        Area { left: r.x.floor() as i32, top: r.y.floor() as i32, right: r.right().ceil() as i32, bottom: r.bottom().ceil() as i32 }
    }

    fn within(self, o: Area) -> Area {
        let (left, top) = (self.left.max(o.left), self.top.max(o.top));
        Area { left, top, right: self.right.min(o.right).max(left), bottom: self.bottom.min(o.bottom).max(top) }
    }

    fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
}

struct Pixels {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    shift: (f32, f32),
    clips: Vec<Area>,
}

fn mix(under: u8, over: u8, alpha: u32) -> u8 {
    ((u32::from(under) * (255 - alpha) + u32::from(over) * alpha + 127) / 255) as u8
}

impl Pixels {
    /// The part of `a` that may be drawn to.
    fn visible(&self, a: Area) -> Area {
        let all = Area { left: 0, top: 0, right: self.width as i32, bottom: self.height as i32 };
        let a = self.clips.iter().fold(a.within(all), |a, c| a.within(*c));
        // An empty area may lie outside, where there are no rows to take.
        if a.is_empty() { Area { left: 0, top: 0, right: 0, bottom: 0 } } else { a }
    }

    fn row(&mut self, y: i32, left: i32, right: i32) -> &mut [[u8; 4]] {
        let at = |x: i32| (y as usize * self.width as usize + x as usize) * 4;
        let (from, to) = (at(left), at(right));
        self.bgra[from..to].as_chunks_mut::<4>().0
    }

    fn shifted(&self, r: R) -> R {
        R { x: r.x + self.shift.0, y: r.y + self.shift.1, ..r }
    }

    fn fill(&mut self, a: Area, rgb: u32, alpha: f32) {
        let a = self.visible(a);
        let alpha = (alpha * 255.0).round() as u32;
        let [b, g, r, _] = rgb.to_le_bytes();
        for y in a.top..a.bottom {
            let row = self.row(y, a.left, a.right);
            if alpha == 255 {
                row.fill([b, g, r, 255]);
            } else {
                for p in row {
                    *p = [mix(p[0], b, alpha), mix(p[1], g, alpha), mix(p[2], r, alpha), 255];
                }
            }
        }
    }

    fn path(&mut self, path: &Path, rgb: u32) {
        self.see_through(path, rgb, 1.0);
    }

    fn see_through(&mut self, path: &Path, rgb: u32, alpha: f32) {
        let b = path.bounds();
        let a = self.visible(Area::of(R::new(b.x(), b.y(), b.width(), b.height())));
        if a.is_empty() {
            return;
        }
        let (w, h) = ((a.right - a.left) as u32, (a.bottom - a.top) as u32);
        let Some(mut mask) = Mask::new(w, h) else { return };
        mask.fill_path(path, FillRule::Winding, true, Transform::from_translate(-a.left as f32, -a.top as f32));
        self.stamp(a.left, a.top, w, rgb, mask.data(), |cover| (f32::from(cover) * alpha).round() as u8);
    }

    /// Colours the pixels by how much the shape covers them.
    fn stamp(&mut self, x: i32, y: i32, width: u32, rgb: u32, cover: &[u8], strength: impl Fn(u8) -> u8) {
        let [b, g, r, _] = rgb.to_le_bytes();
        self.each(x, y, width, cover.len() / width.max(1) as usize, |p, i| {
            let alpha = u32::from(strength(cover[i]));
            *p = [mix(p[0], b, alpha), mix(p[1], g, alpha), mix(p[2], r, alpha), 255];
        });
    }

    /// Visits the visible pixels of a picture placed at (x, y).
    fn each(&mut self, x: i32, y: i32, width: u32, height: usize, mut f: impl FnMut(&mut [u8; 4], usize)) {
        let a = self.visible(Area { left: x, top: y, right: x + width as i32, bottom: y + height as i32 });
        for row in a.top..a.bottom {
            let from = (row - y) as usize * width as usize + (a.left - x) as usize;
            for (i, p) in self.row(row, a.left, a.right).iter_mut().enumerate() {
                f(p, from + i);
            }
        }
    }
}

/// Rounded with curves that match a circle to a thousandth.
fn rounded(r: R, radius: f32) -> Option<Path> {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let d = radius * (1.0 - 0.552_284_8);
    let (l, t, right, b) = (r.x, r.y, r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + radius, t);
    p.line_to(right - radius, t);
    p.cubic_to(right - d, t, right, t + d, right, t + radius);
    p.line_to(right, b - radius);
    p.cubic_to(right, b - d, right - d, b, right - radius, b);
    p.line_to(l + radius, b);
    p.cubic_to(l + d, b, l, b - d, l, b - radius);
    p.line_to(l, t + radius);
    p.cubic_to(l, t + d, l + d, t, l + radius, t);
    p.close();
    p.finish()
}

/// How much a glyph covers a pixel, corrected so that light text does not look
/// thinner than dark text. Follows what Direct2D does.
fn contrast(rgb: u32) -> [u8; 256] {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    let light = 0.3 * part(16) + 0.59 * part(8) + 0.11 * part(0);
    let k = (1.4 * light).min(1.0);
    std::array::from_fn(|cover| {
        let c = cover as f32 / 255.0;
        (c * (k + 1.0) / (c * k + 1.0) * 255.0).round() as u8
    })
}

fn is_whole(r: R) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.fract() == 0.0)
}

type Present = Box<dyn Fn(&[u8], u32, u32) -> Result<()>>;

pub struct Canvas {
    pixels: RefCell<Pixels>,
    present: Present,
}

/// Draws over top-down BGRA pixels, which become opaque.
pub fn paint_over(width: u32, height: u32, bgra: &mut [u8], draw: impl FnOnce(&Canvas)) -> Result<()> {
    let canvas = Canvas::new(width, height, Box::new(|_, _, _| Ok(())));
    canvas.pixels.borrow_mut().bgra.copy_from_slice(bgra);
    canvas.begin();
    draw(&canvas);
    canvas.end()?;
    bgra.copy_from_slice(&canvas.pixels.borrow().bgra);
    bgra.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    Ok(())
}

impl Canvas {
    /// `present` shows the finished picture.
    pub fn new(width: u32, height: u32, present: Present) -> Canvas {
        let bgra = vec![0; (width * height * 4) as usize];
        Canvas { pixels: RefCell::new(Pixels { width, height, bgra, shift: (0.0, 0.0), clips: Vec::new() }), present }
    }

    pub fn resize(&self, width: u32, height: u32) {
        let mut p = self.pixels.borrow_mut();
        (p.width, p.height) = (width, height);
        p.bgra = vec![0; (width * height * 4) as usize];
    }

    pub fn begin(&self) {
        let mut p = self.pixels.borrow_mut();
        p.shift = (0.0, 0.0);
        p.clips.clear();
    }

    pub fn end(&self) -> Result<()> {
        let p = self.pixels.borrow();
        (self.present)(&p.bgra, p.width, p.height)
    }

    pub fn fill(&self, r: R, rgb: u32, alpha: f32) {
        let mut p = self.pixels.borrow_mut();
        let r = p.shifted(r);
        if is_whole(r) || alpha < 1.0 {
            p.fill(Area { left: r.x.round() as i32, top: r.y.round() as i32, right: r.right().round() as i32, bottom: r.bottom().round() as i32 }, rgb, alpha);
        } else if let Some(path) = rounded(r, 0.0) {
            p.path(&path, rgb);
        }
    }

    pub fn fill_round(&self, r: R, radius: f32, rgb: u32) {
        let mut p = self.pixels.borrow_mut();
        if let Some(path) = rounded(p.shifted(r), radius) {
            p.path(&path, rgb);
        }
    }

    pub fn stroke_round(&self, r: R, radius: f32, width: f32, rgb: u32) {
        let mut p = self.pixels.borrow_mut();
        let r = p.shifted(r);
        if radius == 0.0 && is_whole(r) && width.fract() == 0.0 {
            // Four bars, because a frame can be as large as the screen.
            let (a, w) = (Area::of(r), width as i32);
            let (top, bottom) = ((a.top + w).min(a.bottom), (a.bottom - w).max(a.top + w));
            for bar in [
                Area { bottom: top, ..a },
                Area { top: bottom, ..a },
                Area { top, bottom, right: a.left + w, ..a },
                Area { top, bottom, left: a.right - w, ..a },
            ] {
                p.fill(bar, rgb, 1.0);
            }
            return;
        }
        let stroke = Stroke { width, ..Default::default() };
        if let Some(path) = rounded(r.inset(width / 2.0), radius).and_then(|path| path.stroke(&stroke, 1.0)) {
            p.path(&path, rgb);
        }
    }

    /// Moves everything drawn from now on.
    pub fn shift(&self, x: f32, y: f32) {
        self.pixels.borrow_mut().shift = (x, y);
    }

    /// Limits drawing to `r` until [`Canvas::unclip`].
    pub fn clip(&self, r: R) {
        let mut p = self.pixels.borrow_mut();
        let r = p.shifted(r);
        p.clips.push(Area { left: r.x.round() as i32, top: r.y.round() as i32, right: r.right().round() as i32, bottom: r.bottom().round() as i32 });
    }

    pub fn unclip(&self) {
        self.pixels.borrow_mut().clips.pop();
    }

    fn points(&self, points: &[(f32, f32)], closed: bool) -> Option<Path> {
        let (dx, dy) = self.pixels.borrow().shift;
        let mut b = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 { b.move_to(x + dx, y + dy) } else { b.line_to(x + dx, y + dy) }
        }
        if closed {
            b.close();
        }
        b.finish()
    }

    pub fn polygon(&self, points: &[(f32, f32)], rgb: u32) {
        if let Some(path) = self.points(points, true) {
            self.pixels.borrow_mut().path(&path, rgb);
        }
    }

    /// A line through the points with round ends and corners.
    pub fn line(&self, points: &[(f32, f32)], closed: bool, width: f32, rgb: u32, alpha: f32) {
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        if let Some(path) = self.points(points, closed).and_then(|p| p.stroke(&stroke, 1.0)) {
            self.pixels.borrow_mut().see_through(&path, rgb, alpha);
        }
    }

    /// One line, centred vertically, shortened with an ellipsis.
    pub fn text(&self, r: R, text: &str, font: Font, size: f32, align: Align, rgb: u32) {
        self.write(r, text, font, size, align, rgb, false);
    }

    /// Several lines from the top.
    pub fn paragraph(&self, r: R, text: &str, size: f32, rgb: u32) {
        self.write(r, text, Font::Text, size, Align::Left, rgb, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, r: R, text: &str, font: Font, size: f32, align: Align, rgb: u32, wrap: bool) {
        let mut p = self.pixels.borrow_mut();
        let r = p.shifted(r);
        p.clips.push(Area::of(r));
        let stronger = contrast(rgb);
        TEXTS.with_borrow_mut(|t| {
            let l = t.layout(text, font, size, Some(r.w), wrap);
            let top = if wrap { r.y } else { r.y + (r.h - l.line_height) / 2.0 };
            for (n, (width, glyphs)) in l.lines.iter().enumerate() {
                let x = r.x
                    + match align {
                        Align::Left => 0.0,
                        Align::Center => (r.w - width) / 2.0,
                        Align::Right => r.w - width,
                    };
                let baseline = (top + n as f32 * l.line_height + l.ascent).round();
                for g in glyphs {
                    let g = g.physical((x, baseline), 1.0);
                    let Some(image) = t.glyphs.get_image(&mut t.fonts, g.cache_key) else { continue };
                    let (x, y, w) = (g.x + image.placement.left, g.y - image.placement.top, image.placement.width);
                    match image.content {
                        SwashContent::Mask => p.stamp(x, y, w, rgb, &image.data, |cover| stronger[usize::from(cover)]),
                        // Emoji bring their own colours.
                        SwashContent::Color => p.each(x, y, w, image.placement.height as usize, |under, i| {
                            let [r, g, b, a] = [0, 1, 2, 3].map(|c| image.data[i * 4 + c]);
                            let alpha = u32::from(a);
                            *under = [mix(under[0], b, alpha), mix(under[1], g, alpha), mix(under[2], r, alpha), 255];
                        }),
                        SwashContent::SubpixelMask => {}
                    }
                }
            }
        });
        p.clips.pop();
    }

    /// The text turned by [`UPHILL`], with its middle at each of `places`.
    pub fn uphill(&self, places: &[(f32, f32)], text: &str, size: f32, rgb: u32, alpha: f32) {
        let mut b = PathBuilder::new();
        TEXTS.with_borrow_mut(|t| {
            let l = t.layout(text, Font::Bold, size, None, false);
            let Some((width, glyphs)) = l.lines.first() else { return };
            let (sin, cos) = UPHILL.sin_cos();
            for g in glyphs {
                let (left, base) = (g.x + g.x_offset * size - width / 2.0, l.ascent - l.line_height / 2.0 - g.y_offset * size);
                let key = g.physical((0.0, 0.0), 1.0).cache_key;
                // Outlines go up from the line the letters stand on.
                let p = |x: f32, y: f32| {
                    let (x, y) = (left + x, base - y);
                    (x * cos - y * sin, x * sin + y * cos)
                };
                for c in t.glyphs.get_outline_commands(&mut t.fonts, key).unwrap_or_default() {
                    match *c {
                        Command::MoveTo(a) => {
                            let a = p(a.x, a.y);
                            b.move_to(a.0, a.1);
                        }
                        Command::LineTo(a) => {
                            let a = p(a.x, a.y);
                            b.line_to(a.0, a.1);
                        }
                        Command::QuadTo(a, z) => {
                            let (a, z) = (p(a.x, a.y), p(z.x, z.y));
                            b.quad_to(a.0, a.1, z.0, z.1);
                        }
                        Command::CurveTo(a, c, z) => {
                            let (a, c, z) = (p(a.x, a.y), p(c.x, c.y), p(z.x, z.y));
                            b.cubic_to(a.0, a.1, c.0, c.1, z.0, z.1);
                        }
                        Command::Close => b.close(),
                    }
                }
            }
        });
        let Some(path) = b.finish() else { return };
        // Drawn once, then only copied.
        let around = Area::of(R::new(path.bounds().x(), path.bounds().y(), path.bounds().width(), path.bounds().height()));
        let (w, h) = ((around.right - around.left) as u32, (around.bottom - around.top) as u32);
        let Some(mut mask) = Mask::new(w, h) else { return };
        mask.fill_path(&path, FillRule::Winding, true, Transform::from_translate(-around.left as f32, -around.top as f32));
        let mut pixels = self.pixels.borrow_mut();
        for (x, y) in places {
            let at = pixels.shifted(R::new(*x, *y, 0.0, 0.0));
            let (x, y) = (at.x.round() as i32 + around.left, at.y.round() as i32 + around.top);
            pixels.stamp(x, y, w, rgb, mask.data(), |cover| (f32::from(cover) * alpha) as u8);
        }
    }

    /// Prepares top-down BGRA pixels for drawing.
    pub fn bitmap(&self, width: u32, height: u32, bgra: &[u8]) -> Result<Bitmap> {
        Ok(Bitmap { width, height, bgra: bgra.to_vec() })
    }

    /// Draws at the picture's own size from the top-left corner of `r`.
    pub fn image(&self, bitmap: &Bitmap, r: R) {
        let mut p = self.pixels.borrow_mut();
        let r = p.shifted(r);
        let (x, y) = (r.x.round() as i32, r.y.round() as i32);
        let a = p.visible(Area { left: x, top: y, right: x + bitmap.width as i32, bottom: y + bitmap.height as i32 });
        for row in a.top..a.bottom {
            let from = ((row - y) as usize * bitmap.width as usize + (a.left - x) as usize) * 4;
            let to = p.row(row, a.left, a.right).as_flattened_mut();
            to.copy_from_slice(&bitmap.bgra[from..from + to.len()]);
        }
    }
}

/// Draws a window without a window. Saved as PNG into the folder in
/// `FASTSCREEN_PICTURES`, if there is one.
#[cfg(test)]
pub fn window_picture(name: &str, view: &mut dyn crate::ui::window::View, (width, height): (u32, u32), scale: f32, theme: crate::settings::ThemeChoice) {
    use crate::screenshot::{Image, encode};
    use crate::ui::theme::palette;
    use crate::ui::widgets::{Input, Ui, UiState};

    let (w, h) = ((width as f32 * scale) as u32, (height as f32 * scale) as u32);
    let mut image = Image { w, h, bgra: vec![0; (w * h * 4) as usize] };
    let input = Input { mouse: (-1.0, -1.0), ..Default::default() };
    paint_over(w, h, &mut image.bgra, |c| {
        let mut state = UiState::default();
        let mut ui = Ui::new(&mut state, Some(c), input, palette(theme), scale, R::new(0.0, 0.0, w as f32, h as f32));
        view.build(&mut ui);
        ui.end();
    })
    .unwrap();
    let colours: std::collections::HashSet<_> = image.bgra.as_chunks::<4>().0.iter().collect();
    assert!(colours.len() > 20, "{name} is nearly empty: {} colours", colours.len());
    if let Some(dir) = std::env::var_os("FASTSCREEN_PICTURES") {
        let png = encode(&image, crate::settings::ImageFormat::Png, 100).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), png).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::icons::{self, Icon};

    const SIDE: u32 = 40;
    const ALL: R = R { x: 0.0, y: 0.0, w: SIDE as f32, h: SIDE as f32 };

    /// Draws on black and returns the red part of every pixel.
    fn picture(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
        let mut bgra = vec![0; (SIDE * SIDE * 4) as usize];
        paint_over(SIDE, SIDE, &mut bgra, draw).unwrap();
        assert!(bgra.iter().skip(3).step_by(4).all(|a| *a == 255));
        bgra.iter().skip(2).step_by(4).copied().collect()
    }

    fn at(p: &[u8], x: u32, y: u32) -> u8 {
        p[(y * SIDE + x) as usize]
    }

    /// The smallest rectangle with something in it: left, top, right, bottom.
    fn extent(p: &[u8]) -> Option<(u32, u32, u32, u32)> {
        let drawn = (0..SIDE * SIDE).filter(|i| p[*i as usize] > 0).map(|i| (i % SIDE, i / SIDE));
        drawn.fold(None, |e, (x, y)| {
            let (l, t, r, b) = e.unwrap_or((x, y, x + 1, y + 1));
            Some((l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)))
        })
    }

    #[test]
    fn colours_keep_their_order() {
        let mut bgra = vec![0; 4];
        paint_over(1, 1, &mut bgra, |c| c.fill(R::new(0.0, 0.0, 1.0, 1.0), 0x112233, 1.0)).unwrap();
        assert_eq!(bgra, [0x33, 0x22, 0x11, 255]);
        paint_over(1, 1, &mut bgra, |c| c.fill(R::new(0.0, 0.0, 1.0, 1.0), 0, 0.5)).unwrap();
        assert_eq!(bgra, [0x19, 0x11, 0x08, 255]);
    }

    #[test]
    fn nothing_leaves_the_clip() {
        let clip = R::new(10.0, 12.0, 15.0, 9.0);
        let p = picture(|c| {
            c.clip(clip);
            c.fill(ALL, 0xFFFFFF, 1.0);
            c.fill_round(ALL, 9.0, 0xFFFFFF);
            c.text(ALL, "MMMMMMMM", Font::Bold, 30.0, Align::Left, 0xFFFFFF);
            c.unclip();
        });
        assert_eq!(extent(&p), Some((10, 12, 25, 21)));
        let p = picture(|c| {
            c.clip(R::default());
            c.unclip();
            c.fill(ALL, 0xFFFFFF, 1.0);
        });
        assert_eq!(extent(&p), Some((0, 0, SIDE, SIDE)));
    }

    #[test]
    fn shapes_outside_the_picture_are_harmless() {
        let far = R::new(-500.0, -500.0, 100.0, 100.0);
        let p = picture(|c| {
            c.shift(-30.0, 5000.0);
            c.fill(far, 0xFFFFFF, 1.0);
            c.fill_round(far, 5.0, 0xFFFFFF);
            c.stroke_round(far, 0.0, 3.0, 0xFFFFFF);
            c.line(&[(0.0, 0.0), (9.0, 9.0)], false, 2.0, 0xFFFFFF, 1.0);
            c.text(far, "text", Font::Text, 13.0, Align::Left, 0xFFFFFF);
        });
        assert_eq!(extent(&p), None);
    }

    #[test]
    fn shapes_beside_the_last_row_are_harmless() {
        for beside in [R::new(60.0, 30.0, 9.0, 20.0), R::new(-60.0, 30.0, 9.0, 20.0), R::new(5.0, 90.0, 9.0, 20.0)] {
            let p = picture(|c| {
                c.fill(beside, 0xFFFFFF, 1.0);
                c.fill_round(beside, 3.0, 0xFFFFFF);
                c.text(beside, "text", Font::Text, 13.0, Align::Left, 0xFFFFFF);
            });
            assert_eq!(extent(&p), None);
        }
    }

    #[test]
    fn frame_is_drawn_inside_and_moves_with_the_picture() {
        let p = picture(|c| {
            c.shift(-5.0, 2.0);
            c.stroke_round(R::new(10.0, 10.0, 20.0, 12.0), 0.0, 3.0, 0xFFFFFF);
        });
        assert_eq!(extent(&p), Some((5, 12, 25, 24)));
        assert_eq!((at(&p, 7, 18), at(&p, 8, 18), at(&p, 21, 18), at(&p, 22, 18)), (255, 0, 0, 255));
    }

    #[test]
    fn long_text_is_shortened_to_its_place() {
        let place = R::new(2.0, 5.0, 30.0, 30.0);
        let p = picture(|c| c.text(place, "Kvalita obrazu", Font::Text, 13.0, Align::Left, 0xFFFFFF));
        let (l, _, r, _) = extent(&p).unwrap();
        assert!(l >= 2 && r <= 32, "{l} {r}");
        TEXTS.with_borrow_mut(|t| {
            let short = t.layout("Kvalita obrazu", Font::Text, 13.0, Some(30.0), false);
            assert!(short.lines.len() == 1 && short.lines[0].0 <= 30.0);
            assert!(short.lines[0].1.len() < 14);
        });
    }

    #[test]
    fn emoji_does_not_move_the_text() {
        let left = |text| {
            let p = picture(|c| c.text(R { w: 300.0, ..ALL }, text, Font::Bold, 24.0, Align::Left, 0xFFFFFF));
            (0..SIDE * SIDE).filter(|i| i % SIDE < 14).map(|i| p[i as usize]).collect::<Vec<_>>()
        };
        assert_eq!(left("H\u{2009}      "), left("H\u{2009}      😀"));
    }

    #[test]
    fn icons_fill_their_square_and_nothing_more() {
        use Icon::*;
        for icon in [Save, Copy, Settings, Close, Pause, Play, Stop, Delete, Down, Check, Undo, Redo, Record, Watermark] {
            for size in [10.0, 16.0, 24.0, 32.0] {
                let p = picture(|c| icons::draw(c, icon, ALL, size, 0xFFFFFF));
                let (l, t, r, b) = extent(&p).unwrap();
                let edge = ((SIDE as f32 - size) / 2.0).round() as u32;
                assert!(l >= edge && t >= edge && r <= SIDE - edge && b <= SIDE - edge, "{icon:?} {size}: {l} {t} {r} {b}");
                assert!((r - l).max(b - t) as f32 >= size * 0.6, "{icon:?} {size}: {l} {t} {r} {b}");
            }
        }
    }

    /// Every text of the program takes the same space as in Direct2D.
    #[cfg(windows)]
    #[test]
    fn texts_are_as_large_as_in_direct2d() {
        use crate::platform::direct2d;
        for text in crate::i18n::all_texts() {
            for (font, size, width) in [(Font::Text, 13.0, None), (Font::Text, 20.0, None), (Font::Bold, 16.0, None), (Font::Text, 13.0, Some(300.0))] {
                let (a, b) = (measure(text, font, size, width), direct2d::measure(text, font, size, width));
                // Direct2D counts the space a broken line ends with.
                assert!((width.is_some() || (a.0 - b.0).abs() <= 1.0) && (a.1 - b.1).abs() <= 1.0, "{text} {font:?} {size} {width:?}: {a:?}, Direct2D {b:?}");
            }
        }
    }
}
