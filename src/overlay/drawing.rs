//! Arrows, frames, text and blurring drawn over the selected area.
//! Positions are pixels of the frozen picture.

use crate::geometry::Rect;
use crate::platform;
use crate::screenshot::{Frozen, Image};
use crate::ui::canvas::{Align, Canvas, Font, R, measure, paint_over};

/// Red, yellow, green, blue, black, white.
pub const COLORS: [u32; 6] = [0xE5303A, 0xFFC814, 0x23A84A, 0x1F72E8, 0x000000, 0xFFFFFF];

const LINE: f32 = 3.0;
const TEXT_SIZE: f32 = 20.0;
/// Large enough to make text unreadable, not just soft.
const SQUARE: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Frame,
    Text,
    Blur,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Arrow { from: (i32, i32), to: (i32, i32) },
    Frame(Rect),
    Text { at: (i32, i32), text: String },
    Blur { area: Rect, blocks: Vec<(Rect, u32)> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    color: u32,
    scale: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Busy {
    #[default]
    No,
    Dragging((i32, i32)),
    Typing,
}

#[derive(Default)]
pub struct Drawing {
    /// While drawing or typing, the last one is the unfinished one.
    shapes: Vec<Shape>,
    busy: Busy,
}

fn between(a: (i32, i32), b: (i32, i32)) -> Rect {
    Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
}

impl Drawing {
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    pub fn typing(&self) -> bool {
        self.busy == Busy::Typing
    }

    pub fn dragging(&self) -> bool {
        matches!(self.busy, Busy::Dragging(_))
    }

    pub fn press(&mut self, tool: Tool, p: (i32, i32), color: usize, scale: f32) {
        if self.typing() {
            self.finish();
            return;
        }
        let nothing = between(p, p);
        let (kind, busy) = match tool {
            Tool::Arrow => (Kind::Arrow { from: p, to: p }, Busy::Dragging(p)),
            Tool::Frame => (Kind::Frame(nothing), Busy::Dragging(p)),
            Tool::Blur => (Kind::Blur { area: nothing, blocks: Vec::new() }, Busy::Dragging(p)),
            Tool::Text => (Kind::Text { at: p, text: String::new() }, Busy::Typing),
        };
        self.shapes.push(Shape { kind, color: COLORS[color % COLORS.len()], scale });
        self.busy = busy;
    }

    pub fn moved(&mut self, p: (i32, i32), picture: &Frozen) {
        let (Busy::Dragging(start), Some(shape)) = (self.busy, self.shapes.last_mut()) else { return };
        match &mut shape.kind {
            Kind::Arrow { to, .. } => *to = p,
            Kind::Frame(r) => *r = between(start, p),
            Kind::Blur { area, blocks } => {
                let new = between(start, p);
                if *area != new {
                    *area = new;
                    *blocks = squares(picture, new, (SQUARE * shape.scale) as i32);
                }
            }
            Kind::Text { .. } => {}
        }
    }

    pub fn release(&mut self) {
        if self.dragging() {
            self.finish();
        }
    }

    /// Keeps what is being drawn or typed, unless there is nothing to see.
    pub fn finish(&mut self) {
        if self.busy == Busy::No {
            return;
        }
        self.busy = Busy::No;
        let visible = self.shapes.last().is_some_and(|s| match &s.kind {
            Kind::Arrow { from, to } => (from.0 - to.0).abs().max((from.1 - to.1).abs()) >= 8,
            Kind::Frame(r) | Kind::Blur { area: r, .. } => r.w >= 4 && r.h >= 4,
            Kind::Text { text, .. } => !text.trim().is_empty(),
        });
        if !visible {
            self.shapes.pop();
        }
    }

    pub fn undo(&mut self) {
        self.busy = Busy::No;
        self.shapes.pop();
    }

    fn text(&mut self) -> Option<&mut String> {
        match self.shapes.last_mut().filter(|_| self.busy == Busy::Typing).map(|s| &mut s.kind) {
            Some(Kind::Text { text, .. }) => Some(text),
            _ => None,
        }
    }

    pub fn type_char(&mut self, c: char) {
        if let Some(t) = self.text().filter(|_| !c.is_control()) {
            t.push(c);
        }
    }

    pub fn erase(&mut self) {
        if let Some(t) = self.text() {
            t.pop();
        }
    }
}

/// `area` cut into squares, each with the average colour of what it covers.
fn squares(picture: &Frozen, area: Rect, side: i32) -> Vec<(Rect, u32)> {
    let mut out = Vec::new();
    for y in (area.y..area.bottom()).step_by(side as usize) {
        for x in (area.x..area.right()).step_by(side as usize) {
            let r = Rect { x, y, w: side.min(area.right() - x), h: side.min(area.bottom() - y) };
            let mut sum = [0u32; 3];
            let mut count = 0;
            for row in r.y.max(0)..r.bottom().min(picture.h) {
                let at = |x: i32| ((row * picture.w + x) * 4) as usize;
                let (from, to) = (r.x.max(0), r.right().min(picture.w));
                for p in picture.bgra[at(from)..at(to.max(from))].as_chunks::<4>().0 {
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += u32::from(*v);
                    }
                    count += 1;
                }
            }
            let [b, g, red] = sum.map(|s| s / count.max(1));
            out.push((r, red << 16 | g << 8 | b));
        }
    }
    out
}

/// Outline of an arrow that gets thicker towards its head.
pub fn arrow(from: (f32, f32), to: (f32, f32), scale: f32) -> [(f32, f32); 7] {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.hypot(dy).max(0.01);
    let (ux, uy) = (dx / length, dy / length);
    let head = (22.0 * scale).min(length);
    let size = head / 22.0;
    // Distance along the arrow and to its side.
    let at = |along: f32, side: f32| (from.0 + ux * along - uy * side, from.1 + uy * along + ux * side);
    let neck = length - head * 0.85;
    [at(0.0, size), at(neck, 2.6 * size), at(length - head, 10.0 * size), to, at(length - head, -10.0 * size), at(neck, -2.6 * size), at(0.0, -size)]
}

fn area(r: Rect) -> R {
    R::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// Draws the shapes the same way on the screen and into a picture.
pub fn draw(c: &Canvas, shapes: &[Shape], typing: bool) {
    for (i, s) in shapes.iter().enumerate() {
        let line = (LINE * s.scale).round();
        match &s.kind {
            Kind::Arrow { from, to } => {
                let f = |p: &(i32, i32)| (p.0 as f32, p.1 as f32);
                if from != to {
                    c.polygon(&arrow(f(from), f(to), s.scale), s.color);
                }
            }
            Kind::Frame(r) => c.stroke_round(area(*r), 0.0, line, s.color),
            Kind::Blur { blocks, .. } => blocks.iter().for_each(|(r, color)| c.fill(area(*r), *color, 1.0)),
            Kind::Text { at, text } => {
                let size = (TEXT_SIZE * s.scale).round();
                let (w, h) = measure(text, Font::Bold, size, None);
                // The click marks the middle of the line.
                // Wider than the text, so it is never shortened.
                let r = R::new(at.0 as f32, (at.1 as f32 - h / 2.0).round(), w + size, h);
                c.text(r, text, Font::Bold, size, Align::Left, s.color);
                if typing && i + 1 == shapes.len() {
                    c.fill(R::new(r.x + w + 1.0, r.y, (2.0 * s.scale).round(), h), s.color, 1.0);
                }
            }
        }
    }
}

/// Draws into `image`, whose top-left corner is at `origin` of the picture.
pub fn paint(image: &mut Image, shapes: &[Shape], origin: (i32, i32)) -> platform::Result<()> {
    if shapes.is_empty() {
        return Ok(());
    }
    paint_over(image.w, image.h, &mut image.bgra, |c| {
        c.shift(-origin.0 as f32, -origin.1 as f32);
        draw(c, shapes, false);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Frozen {
        // Left half white, right half black.
        let bgra = (0..200 * 100).flat_map(|i| if i % 200 < 100 { [255; 4] } else { [0, 0, 0, 255] }).collect();
        Frozen { origin: (0, 0), w: 200, h: 100, bgra }
    }

    fn drag(d: &mut Drawing, tool: Tool, from: (i32, i32), to: (i32, i32)) {
        d.press(tool, from, 1, 1.0);
        d.moved(to, &picture());
        d.release();
    }

    #[test]
    fn dragging_draws_and_undo_takes_it_back() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Arrow, (10, 10), (50, 40));
        drag(&mut d, Tool::Frame, (80, 60), (20, 30));
        assert_eq!(d.shapes().len(), 2);
        assert_eq!(d.shapes()[0].kind, Kind::Arrow { from: (10, 10), to: (50, 40) });
        assert_eq!(d.shapes()[1].kind, Kind::Frame(Rect { x: 20, y: 30, w: 60, h: 30 }));
        d.undo();
        assert_eq!(d.shapes().len(), 1);
        d.undo();
        d.undo();
        assert!(d.is_empty());
    }

    #[test]
    fn a_click_without_dragging_draws_nothing() {
        let mut d = Drawing::default();
        for t in [Tool::Arrow, Tool::Frame, Tool::Blur] {
            drag(&mut d, t, (10, 10), (11, 11));
        }
        assert!(d.is_empty());
    }

    #[test]
    fn typing_ends_with_a_click_elsewhere_and_empty_text_disappears() {
        let mut d = Drawing::default();
        d.press(Tool::Text, (10, 10), 1, 1.0);
        assert!(d.typing());
        for c in "Žluť\r\u{8}x".chars() {
            d.type_char(c);
        }
        d.erase();
        assert_eq!(d.shapes()[0].kind, Kind::Text { at: (10, 10), text: "Žluť".into() });
        d.press(Tool::Text, (90, 90), 1, 1.0);
        assert!(!d.typing());
        assert_eq!(d.shapes().len(), 1);
        d.press(Tool::Text, (90, 90), 1, 1.0);
        d.finish();
        assert_eq!(d.shapes().len(), 1);
    }

    #[test]
    fn undo_while_typing_removes_only_the_text() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Arrow, (10, 10), (50, 40));
        d.press(Tool::Text, (10, 10), 1, 1.0);
        d.type_char('a');
        d.undo();
        assert!(!d.typing());
        assert_eq!(d.shapes().len(), 1);
    }

    #[test]
    fn blur_covers_the_whole_area_with_flat_squares() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Blur, (90, 10), (130, 50));
        let shapes = d.shapes();
        let Kind::Blur { area, blocks } = &shapes[0].kind else { panic!() };
        assert_eq!(*area, Rect { x: 90, y: 10, w: 40, h: 40 });
        assert_eq!(blocks.iter().map(|(r, _)| r.w * r.h).sum::<i32>(), 1600);
        assert!(blocks.iter().all(|(r, _)| area.encloses(*r)));
        // The first square is 10 white and 6 black columns, mixed to one grey.
        let grey = 255 * 10 / 16;
        assert_eq!(blocks[0], (Rect { x: 90, y: 10, w: 16, h: 16 }, grey << 16 | grey << 8 | grey));
        assert_eq!(blocks[1].1, 0);
    }

    #[test]
    fn painted_picture_changes_only_where_drawn() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Frame, (20, 20), (80, 80));
        drag(&mut d, Tool::Blur, (100, 0), (140, 40));
        // Crop of the picture that starts at (10, 10).
        let mut image = picture().crop(Rect { x: 10, y: 10, w: 150, h: 80 });
        paint(&mut image, d.shapes(), (10, 10)).unwrap();
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&image.bgra[(y * 150 + x) * 4..][..4]).unwrap();
        let c = COLORS[1];
        assert_eq!(at(11, 40), [c as u8, (c >> 8) as u8, (c >> 16) as u8, 255], "edge of the frame");
        assert_eq!(at(40, 40), [255; 4], "inside the frame");
        assert_eq!(at(2, 2), [255; 4], "outside");
        assert_eq!(at(140, 70), [0, 0, 0, 255], "black half");
    }

    #[test]
    fn arrow_points_at_its_end() {
        let p = arrow((0.0, 0.0), (100.0, 0.0), 1.0);
        assert!(p.contains(&(100.0, 0.0)));
        assert!(p.iter().all(|p| p.0 <= 100.0 && p.1.abs() <= 12.0));
        // A short arrow does not turn inside out.
        assert!(arrow((0.0, 0.0), (9.0, 0.0), 1.0).iter().all(|p| p.0 >= -0.01));
    }
}
