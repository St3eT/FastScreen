//! Arrows, frames, text and blurring drawn over the selected area.
//! Positions are pixels of the frozen picture.

use crate::geometry::Rect;
use crate::platform;
use crate::screenshot::{Frozen, Image};
use crate::ui::canvas::{Align, Canvas, Font, R, UPHILL, measure, paint_over};

/// Red, yellow, green, blue, black, white.
pub const COLORS: [u32; 6] = [0xE5303A, 0xFFC814, 0x23A84A, 0x1F72E8, 0x000000, 0xFFFFFF];

const LINE: f32 = 3.0;
const MARKER: f32 = 16.0;
const TEXT_SIZE: f32 = 20.0;
/// Large enough to make text unreadable, not just soft.
const SQUARE: f32 = 16.0;
/// How much thicker lines and larger letters are for each size.
const THICKER: [f32; SIZES] = [1.0, 1.7, 3.0];
const LARGER: [f32; SIZES] = [1.0, 1.5, 2.2];
pub const SIZES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Line,
    Frame,
    Ellipse,
    Pen,
    Marker,
    Text,
    Number,
    Blur,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Arrow { from: (i32, i32), to: (i32, i32) },
    Line { from: (i32, i32), to: (i32, i32) },
    /// A wide line that can be seen through.
    Marker { from: (i32, i32), to: (i32, i32) },
    Frame(Rect),
    Ellipse(Rect),
    Pen(Vec<(i32, i32)>),
    Text { at: (i32, i32), text: String },
    /// Steps of a guide: 1, 2, 3.
    Number { at: (i32, i32), value: usize },
    Blur { area: Rect, blocks: Vec<(Rect, u32)> },
    Watermark { area: Rect, text: String },
}

/// How the next shape will look.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Index into [`COLORS`].
    pub color: usize,
    /// Less than [`SIZES`].
    pub size: usize,
    pub scale: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    color: u32,
    size: usize,
    scale: f32,
}

impl Shape {
    fn line(&self) -> f32 {
        (LINE * THICKER[self.size] * self.scale).round()
    }

    fn marker(&self) -> f32 {
        (MARKER * LARGER[self.size] * self.scale).round()
    }

    fn letters(&self) -> f32 {
        (TEXT_SIZE * LARGER[self.size] * self.scale).round()
    }

    /// Whether the mouse at `p` can take hold of it.
    fn is_near(&self, p: (i32, i32), reach: f32) -> bool {
        let reach_line = reach + self.line() / 2.0;
        match &self.kind {
            Kind::Arrow { from, to } | Kind::Line { from, to } => distance(p, *from, *to) <= reach_line,
            Kind::Marker { from, to } => distance(p, *from, *to) <= self.marker() / 2.0,
            Kind::Pen(points) => points.windows(2).any(|w| distance(p, w[0], w[1]) <= reach_line),
            Kind::Frame(r) => {
                let inside = |d: f32| area(*r).inset(d).contains((p.0 as f32, p.1 as f32));
                inside(-reach) && !inside(reach_line + self.line() / 2.0)
            }
            Kind::Ellipse(r) => {
                let edge = ellipse(area(*r));
                let round = |p: (f32, f32)| (p.0.round() as i32, p.1.round() as i32);
                (0..edge.len()).any(|i| distance(p, round(edge[i]), round(edge[(i + 1) % edge.len()])) <= reach_line)
            }
            Kind::Text { at, text } => {
                let (w, h) = measure(text, Font::Bold, self.letters(), None);
                R::new(at.0 as f32, at.1 as f32 - h / 2.0, w, h).inset(-reach / 2.0).contains((p.0 as f32, p.1 as f32))
            }
            Kind::Number { at, .. } => distance(p, *at, *at) <= self.letters(),
            Kind::Blur { area, .. } => area.contains(p),
            Kind::Watermark { .. } => false,
        }
    }

    fn shift(&mut self, (dx, dy): (i32, i32)) {
        let shift = |p: &mut (i32, i32)| *p = (p.0 + dx, p.1 + dy);
        match &mut self.kind {
            Kind::Arrow { from, to } | Kind::Line { from, to } | Kind::Marker { from, to } => {
                shift(from);
                shift(to);
            }
            Kind::Pen(points) => points.iter_mut().for_each(shift),
            Kind::Text { at, .. } | Kind::Number { at, .. } => shift(at),
            Kind::Frame(r) | Kind::Ellipse(r) | Kind::Blur { area: r, .. } | Kind::Watermark { area: r, .. } => {
                *r = Rect { x: r.x + dx, y: r.y + dy, ..*r };
            }
        }
    }
}

/// From a point to a line between two others.
fn distance(p: (i32, i32), a: (i32, i32), b: (i32, i32)) -> f32 {
    let v = |a: (i32, i32), b: (i32, i32)| ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
    let (line, to) = (v(a, b), v(a, p));
    let along = ((to.0 * line.0 + to.1 * line.1) / (line.0 * line.0 + line.1 * line.1).max(1.0)).clamp(0.0, 1.0);
    (to.0 - along * line.0).hypot(to.1 - along * line.1)
}

/// Points around an ellipse that fills `r`.
pub fn ellipse(r: R) -> Vec<(f32, f32)> {
    let n = 96;
    let turn = |i: i32| (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
    (0..n).map(turn).map(|(sin, cos)| (r.x + r.w / 2.0 * (1.0 + cos), r.y + r.h / 2.0 * (1.0 + sin))).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Busy {
    #[default]
    No,
    Dragging((i32, i32)),
    Typing,
    /// The number of the shape and where the mouse was last.
    Moving(usize, (i32, i32)),
}

#[derive(Default)]
pub struct Drawing {
    /// While drawing or typing, the last one is the unfinished one.
    shapes: Vec<Shape>,
    busy: Busy,
    /// Shapes as they were before each change, and before the unfinished one.
    past: Vec<Vec<Shape>>,
    /// Shapes before each undo.
    future: Vec<Vec<Shape>>,
    before: Vec<Shape>,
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

    /// Whether the mouse is drawing or moving something.
    pub fn dragging(&self) -> bool {
        matches!(self.busy, Busy::Dragging(_) | Busy::Moving(..))
    }

    /// Nothing to undo.
    pub fn is_untouched(&self) -> bool {
        self.busy == Busy::No && self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn press(&mut self, tool: Tool, p: (i32, i32), style: Style) {
        if self.typing() {
            self.finish();
            return;
        }
        let nothing = between(p, p);
        let drag = Busy::Dragging(p);
        let (kind, busy) = match tool {
            Tool::Arrow => (Kind::Arrow { from: p, to: p }, drag),
            Tool::Line => (Kind::Line { from: p, to: p }, drag),
            Tool::Marker => (Kind::Marker { from: p, to: p }, drag),
            Tool::Frame => (Kind::Frame(nothing), drag),
            Tool::Ellipse => (Kind::Ellipse(nothing), drag),
            Tool::Pen => (Kind::Pen(vec![p]), drag),
            Tool::Blur => (Kind::Blur { area: nothing, blocks: Vec::new() }, drag),
            Tool::Number => {
                let used = self.shapes.iter().map(|s| if let Kind::Number { value, .. } = s.kind { value } else { 0 });
                (Kind::Number { at: p, value: used.max().unwrap_or(0) + 1 }, drag)
            }
            Tool::Text => (Kind::Text { at: p, text: String::new() }, Busy::Typing),
        };
        self.before = self.shapes.clone();
        self.shapes.push(Shape { kind, color: COLORS[style.color % COLORS.len()], size: style.size.min(SIZES - 1), scale: style.scale });
        self.busy = busy;
    }

    /// The shape under the mouse, the one on top first.
    fn under(&self, p: (i32, i32), reach: f32) -> Option<usize> {
        self.shapes.iter().rposition(|s| s.is_near(p, reach))
    }

    pub fn can_grab(&self, p: (i32, i32), reach: f32) -> bool {
        self.busy == Busy::No && self.under(p, reach).is_some()
    }

    /// Starts moving the shape under the mouse, if there is one.
    pub fn grab(&mut self, p: (i32, i32), reach: f32) -> bool {
        self.finish();
        let Some(i) = self.under(p, reach) else { return false };
        self.start_moving(i, p);
        true
    }

    fn start_moving(&mut self, i: usize, p: (i32, i32)) {
        self.before = self.shapes.clone();
        self.busy = Busy::Moving(i, p);
    }

    /// The text under the mouse, also the one being typed once it has letters.
    fn text_under(&self, p: (i32, i32), reach: f32) -> Option<usize> {
        let is_text = |s: &Shape| matches!(&s.kind, Kind::Text { text, .. } if !text.trim().is_empty());
        self.shapes.iter().rposition(|s| is_text(s) && s.is_near(p, reach))
    }

    pub fn can_grab_text(&self, p: (i32, i32), reach: f32) -> bool {
        !self.dragging() && self.text_under(p, reach).is_some()
    }

    /// Starts moving the text under the mouse, for when the text tool is chosen.
    pub fn grab_text(&mut self, p: (i32, i32), reach: f32) -> bool {
        let Some(i) = self.text_under(p, reach) else { return false };
        self.finish();
        self.start_moving(i, p);
        true
    }

    pub fn moved(&mut self, p: (i32, i32), picture: &Frozen) {
        if let Busy::Moving(i, last) = self.busy {
            let shape = &mut self.shapes[i];
            shape.shift((p.0 - last.0, p.1 - last.1));
            if let Kind::Blur { area, blocks } = &mut shape.kind
                && p != last
            {
                *blocks = squares(picture, *area, (SQUARE * shape.scale) as i32);
            }
            self.busy = Busy::Moving(i, p);
            return;
        }
        let (Busy::Dragging(start), Some(shape)) = (self.busy, self.shapes.last_mut()) else { return };
        match &mut shape.kind {
            Kind::Arrow { to, .. } | Kind::Line { to, .. } | Kind::Marker { to, .. } => *to = p,
            Kind::Frame(r) | Kind::Ellipse(r) => *r = between(start, p),
            Kind::Pen(points) => {
                if points.last().is_none_or(|l| (l.0 - p.0).abs().max((l.1 - p.1).abs()) >= 2) {
                    points.push(p);
                }
            }
            Kind::Number { at, .. } => *at = p,
            Kind::Blur { area, blocks } => {
                let new = between(start, p);
                if *area != new {
                    *area = new;
                    *blocks = squares(picture, new, (SQUARE * shape.scale) as i32);
                }
            }
            Kind::Text { .. } | Kind::Watermark { .. } => {}
        }
    }

    pub fn release(&mut self) {
        if self.dragging() {
            self.finish();
        }
    }

    /// Keeps what is being drawn, typed or moved, unless there is nothing to see.
    pub fn finish(&mut self) {
        let busy = std::mem::take(&mut self.busy);
        if busy == Busy::No {
            return;
        }
        let long = |from: &(i32, i32), to: &(i32, i32)| (from.0 - to.0).abs().max((from.1 - to.1).abs()) >= 8;
        let visible = matches!(busy, Busy::Moving(..))
            || self.shapes.last().is_some_and(|s| match &s.kind {
                Kind::Arrow { from, to } | Kind::Line { from, to } | Kind::Marker { from, to } => long(from, to),
                Kind::Frame(r) | Kind::Ellipse(r) | Kind::Blur { area: r, .. } => r.w >= 4 && r.h >= 4,
                Kind::Pen(points) => points.len() > 1,
                Kind::Number { .. } => true,
                Kind::Text { text, .. } | Kind::Watermark { text, .. } => !text.trim().is_empty(),
            });
        let before = std::mem::take(&mut self.before);
        if !visible {
            self.shapes = before;
        } else if self.shapes != before {
            self.past.push(before);
            self.future.clear();
        }
    }

    /// Takes back the last change, or what is just being drawn.
    pub fn undo(&mut self) {
        if std::mem::take(&mut self.busy) != Busy::No {
            self.shapes = std::mem::take(&mut self.before);
        } else if let Some(before) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.shapes, before));
        }
    }

    pub fn redo(&mut self) {
        self.finish();
        if let Some(after) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.shapes, after));
        }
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
                let from = r.x.clamp(0, picture.w);
                let to = r.right().clamp(from, picture.w);
                for p in picture.bgra[at(from)..at(to)].as_chunks::<4>().0 {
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

fn is_light(rgb: u32) -> bool {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f32;
    0.3 * part(16) + 0.59 * part(8) + 0.11 * part(0) > 150.0
}

fn area(r: Rect) -> R {
    R::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// Draws the shapes the same way on the screen and into a picture.
pub fn draw(c: &Canvas, shapes: &[Shape], typing: bool) {
    for (i, s) in shapes.iter().enumerate() {
        let f = |p: &(i32, i32)| (p.0 as f32, p.1 as f32);
        match &s.kind {
            Kind::Arrow { from, to } => {
                if from != to {
                    c.polygon(&arrow(f(from), f(to), s.scale * LARGER[s.size]), s.color);
                }
            }
            Kind::Line { from, to } => c.line(&[f(from), f(to)], false, s.line(), s.color, 1.0),
            Kind::Marker { from, to } => c.line(&[f(from), f(to)], false, s.marker(), s.color, 0.4),
            Kind::Pen(points) => c.line(&points.iter().map(f).collect::<Vec<_>>(), false, s.line(), s.color, 1.0),
            Kind::Frame(r) => c.stroke_round(area(*r), 0.0, s.line(), s.color),
            Kind::Ellipse(r) => {
                if r.w > 0 && r.h > 0 {
                    c.line(&ellipse(area(*r).inset(s.line() / 2.0)), true, s.line(), s.color, 1.0);
                }
            }
            Kind::Number { at, value } => {
                let (x, y) = f(at);
                let size = s.letters();
                let r = R::new(x - size, y - size, 2.0 * size, 2.0 * size);
                c.fill_round(r, size, s.color);
                c.text(r, &value.to_string(), Font::Bold, size, Align::Center, if is_light(s.color) { 0x000000 } else { 0xFFFFFF });
            }
            Kind::Blur { blocks, .. } => blocks.iter().for_each(|(r, color)| c.fill(area(*r), *color, 1.0)),
            Kind::Watermark { area: a, text } => {
                let a = area(*a);
                // A small picture gets smaller text, so that all of it fits.
                let full = (TEXT_SIZE * s.scale).round();
                let fits = full * a.w * 0.9 / measure(text, Font::Bold, full, None).0.max(1.0);
                let size = fits.clamp((full / 2.0).round(), full);
                let places = copies(a, measure(text, Font::Bold, size, None).0, size);
                let edge = s.scale.max(1.0);
                let under: Vec<_> = places.iter().map(|p| (p.0 + edge, p.1 + edge)).collect();
                c.clip(a);
                // Light with a dark edge can be seen on every colour.
                c.uphill(&under, text, size, 0x000000, 0.35);
                c.uphill(&places, text, size, s.color, 0.45);
                c.unclip();
            }
            Kind::Text { at, text } => {
                let size = s.letters();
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

/// Middles of the texts `width` wide that cover `a`. One is in its middle.
fn copies(a: R, width: f32, size: f32) -> Vec<(f32, f32)> {
    let (step, row) = (width + 3.0 * size, 5.0 * size);
    let (sin, cos) = UPHILL.sin_cos();
    let reach = a.w.hypot(a.h) / 2.0 + width / 2.0;
    let (across, down) = ((reach / step) as i32 + 1, (reach / row) as i32 + 1);
    let mut out = Vec::new();
    for j in -down..=down {
        for i in -across..=across {
            // Every other row is moved by half a step, like bricks.
            let along = (i as f32 + (j & 1) as f32 / 2.0) * step;
            let side = j as f32 * row;
            let p = (a.x + a.w / 2.0 + along * cos - side * sin, a.y + a.h / 2.0 + along * sin + side * cos);
            let near = width / 2.0 + size;
            if R::new(a.x - near, a.y - near, a.w + 2.0 * near, a.h + 2.0 * near).contains(p) {
                out.push(p);
            }
        }
    }
    out
}

/// `text` repeated over the whole `area`.
pub fn watermark(area: Rect, text: &str, scale: f32) -> Shape {
    Shape { kind: Kind::Watermark { area, text: text.to_owned() }, color: 0xFFFFFF, size: 0, scale }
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

    const STYLE: Style = Style { color: 1, size: 0, scale: 1.0 };

    fn picture() -> Frozen {
        // Left half white, right half black.
        let bgra = (0..200 * 100).flat_map(|i| if i % 200 < 100 { [255; 4] } else { [0, 0, 0, 255] }).collect();
        Frozen { origin: (0, 0), w: 200, h: 100, bgra }
    }

    fn drag(d: &mut Drawing, tool: Tool, from: (i32, i32), to: (i32, i32)) {
        d.press(tool, from, STYLE);
        d.moved(to, &picture());
        d.release();
    }

    #[test]
    fn blur_can_be_moved_past_the_corner() {
        for to in [(195, 95), (400, 400), (-300, -300)] {
            let mut d = Drawing::default();
            drag(&mut d, Tool::Blur, (100, 40), (160, 90));
            assert!(d.grab((105, 45), 4.0));
            d.moved(to, &picture());
            d.release();
            assert_eq!(d.shapes().len(), 1);
        }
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
    fn pressed_tool_is_painted_before_the_mouse_moves() {
        // The screen is painted between the press and the first movement.
        for tool in [Tool::Pen, Tool::Arrow, Tool::Line, Tool::Marker, Tool::Frame, Tool::Ellipse, Tool::Blur, Tool::Number, Tool::Text] {
            for i in 0..300 {
                let mut d = Drawing::default();
                d.press(tool, (20 + i % 160, 50), Style { color: 1, size: i as usize % SIZES, scale: 1.5 });
                let mut image = picture().crop(Rect { x: 0, y: 0, w: 200, h: 100 });
                paint(&mut image, d.shapes(), (0, 0)).unwrap();
            }
        }
    }

    #[test]
    fn a_click_without_dragging_draws_nothing() {
        let mut d = Drawing::default();
        for t in [Tool::Arrow, Tool::Line, Tool::Marker, Tool::Frame, Tool::Ellipse, Tool::Pen, Tool::Blur] {
            drag(&mut d, t, (10, 10), (11, 11));
        }
        assert!(d.is_empty());
    }

    #[test]
    fn redo_returns_what_undo_took_until_something_new_is_drawn() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Line, (10, 10), (50, 40));
        drag(&mut d, Tool::Ellipse, (80, 60), (20, 30));
        let all = d.shapes().to_vec();
        d.undo();
        d.undo();
        assert!(d.is_empty() && d.can_redo());
        d.redo();
        d.redo();
        d.redo();
        assert_eq!(d.shapes(), all);
        d.undo();
        // A click that draws nothing does not matter.
        drag(&mut d, Tool::Line, (5, 5), (6, 6));
        assert!(d.can_redo());
        drag(&mut d, Tool::Pen, (5, 5), (60, 6));
        assert!(!d.can_redo());
        assert_eq!(d.shapes()[1].kind, Kind::Pen(vec![(5, 5), (60, 6)]));
    }

    #[test]
    fn numbers_count_up() {
        let mut d = Drawing::default();
        let numbers = |d: &Drawing| d.shapes().iter().map(|s| if let Kind::Number { value, .. } = s.kind { value } else { 0 }).collect::<Vec<_>>();
        for x in [10, 50, 90] {
            drag(&mut d, Tool::Number, (x, 10), (x, 10));
        }
        assert_eq!(numbers(&d), [1, 2, 3]);
        d.undo();
        drag(&mut d, Tool::Number, (90, 50), (95, 50));
        assert_eq!(numbers(&d), [1, 2, 3]);
        assert_eq!(d.shapes()[2].kind, Kind::Number { at: (95, 50), value: 3 });
    }

    #[test]
    fn finished_shapes_can_be_moved() {
        // A place that takes hold of each, and one that does not.
        for (tool, on, off) in [
            (Tool::Arrow, (30, 30), (45, 15)),
            (Tool::Line, (30, 30), (45, 15)),
            (Tool::Marker, (32, 30), (45, 15)),
            (Tool::Pen, (30, 30), (45, 15)),
            (Tool::Frame, (11, 30), (30, 30)),
            (Tool::Ellipse, (11, 30), (30, 30)),
            (Tool::Blur, (30, 30), (60, 60)),
            (Tool::Number, (55, 45), (90, 90)),
        ] {
            let mut d = Drawing::default();
            drag(&mut d, tool, (10, 10), (50, 50));
            let before = d.shapes().to_vec();
            assert!(!d.grab(off, 4.0), "{tool:?}");
            assert!(d.grab(on, 4.0), "{tool:?}");
            d.moved((on.0 + 7, on.1 - 5), &picture());
            d.moved((on.0 + 20, on.1 + 5), &picture());
            d.release();
            let mut expected = Drawing::default();
            drag(&mut expected, tool, (30, 15), (70, 55));
            if tool == Tool::Pen {
                assert_eq!(d.shapes()[0].kind, Kind::Pen(vec![(30, 15), (70, 55)]));
            } else {
                assert_eq!(d.shapes(), expected.shapes(), "{tool:?}");
            }
            d.undo();
            assert_eq!(d.shapes(), before, "{tool:?}");
        }
    }

    #[test]
    fn text_can_be_moved_and_a_click_changes_nothing() {
        let mut d = Drawing::default();
        d.press(Tool::Text, (10, 50), STYLE);
        "Hello".chars().for_each(|c| d.type_char(c));
        assert!(d.grab((20, 50), 4.0));
        d.release();
        assert!(d.grab((20, 50), 4.0));
        d.moved((25, 40), &picture());
        d.release();
        assert_eq!(d.shapes()[0].kind, Kind::Text { at: (15, 40), text: "Hello".into() });
        d.undo();
        d.undo();
        assert!(d.is_empty(), "the click is not a step");
    }

    #[test]
    fn marker_can_be_seen_through_and_sizes_differ() {
        let row = |tool, size| {
            let mut d = Drawing::default();
            d.press(tool, (20, 50), Style { color: 1, size, scale: 1.0 });
            d.moved((80, 50), &picture());
            d.release();
            let mut image = picture().crop(Rect { x: 0, y: 0, w: 200, h: 100 });
            paint(&mut image, d.shapes(), (0, 0)).unwrap();
            let blue = |y: usize| image.bgra[(y * 200 + 50) * 4];
            (blue(50), (0..100).filter(|y| blue(*y) < 250).count())
        };
        let yellow = COLORS[1] as u8;
        let (line, marker) = (row(Tool::Line, 0), row(Tool::Marker, 0));
        assert_eq!(line.0, yellow);
        assert!((3..=4).contains(&line.1) && (16..=17).contains(&marker.1), "{line:?} {marker:?}");
        assert!(marker.0 > yellow + 100 && marker.0 < 200);
        assert!(row(Tool::Line, 2).1 >= 9);
    }

    #[test]
    fn text_can_be_moved_while_the_text_tool_is_chosen() {
        let place = |d: &Drawing| d.shapes().iter().map(|s| if let Kind::Text { at, .. } = s.kind { at } else { (-1, -1) }).collect::<Vec<_>>();
        let mut d = Drawing::default();
        drag(&mut d, Tool::Frame, (5, 5), (190, 95));
        d.press(Tool::Text, (20, 50), STYLE);
        // A text without letters is not there yet.
        assert!(!d.grab_text((21, 50), 4.0));
        assert!(d.typing());
        "Hello".chars().for_each(|c| d.type_char(c));
        // It does not need to be finished first.
        assert!(d.can_grab_text((25, 50), 4.0));
        assert!(d.grab_text((25, 50), 4.0));
        assert!(!d.typing());
        d.moved((55, 60), &picture());
        d.release();
        assert_eq!(place(&d), [(-1, -1), (50, 60)]);
        // Again after it is finished.
        assert!(d.grab_text((55, 60), 4.0));
        d.moved((60, 40), &picture());
        d.release();
        assert_eq!(place(&d), [(-1, -1), (55, 40)]);
        // Other shapes stay, so that a text can start on them.
        assert!(!d.can_grab_text((5, 30), 4.0));
        assert!(!d.grab_text((5, 30), 4.0));
        d.undo();
        d.undo();
        assert_eq!(place(&d), [(-1, -1), (20, 50)]);
    }

    #[test]
    fn typing_ends_with_a_click_elsewhere_and_empty_text_disappears() {
        let mut d = Drawing::default();
        d.press(Tool::Text, (10, 10), STYLE);
        assert!(d.typing());
        for c in "Žluť\r\u{8}x".chars() {
            d.type_char(c);
        }
        d.erase();
        assert_eq!(d.shapes()[0].kind, Kind::Text { at: (10, 10), text: "Žluť".into() });
        d.press(Tool::Text, (90, 90), STYLE);
        assert!(!d.typing());
        assert_eq!(d.shapes().len(), 1);
        d.press(Tool::Text, (90, 90), STYLE);
        d.finish();
        assert_eq!(d.shapes().len(), 1);
    }

    #[test]
    fn undo_while_typing_removes_only_the_text() {
        let mut d = Drawing::default();
        drag(&mut d, Tool::Arrow, (10, 10), (50, 40));
        d.press(Tool::Text, (10, 10), STYLE);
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

    /// Paints a watermark over a flat colour. True where a pixel changed.
    fn marked(value: u8, (w, h): (i32, i32), mark: Rect, text: &str) -> Vec<bool> {
        let bgra = [value, value, value, 255].repeat((w * h) as usize);
        let mut image = Image { w: w as u32, h: h as u32, bgra };
        // The picture starts at (50, 40) of the screen.
        let mark = Rect { x: mark.x + 50, y: mark.y + 40, ..mark };
        paint(&mut image, &[watermark(mark, text, 1.0)], (50, 40)).unwrap();
        image.bgra.as_chunks::<4>().0.iter().map(|p| p[0].abs_diff(value) > 12).collect()
    }

    fn count(changed: &[bool], width: i32, r: Rect) -> usize {
        (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (y * width + x) as usize)).filter(|i| changed[*i]).count()
    }

    #[test]
    fn watermark_is_everywhere_on_every_colour() {
        let (w, h) = (1200, 800);
        for value in [0, 128, 255] {
            let changed = marked(value, (w, h), Rect { x: 0, y: 0, w, h }, "Petr Novák");
            for (x, y) in (0..w / 200).flat_map(|x| (0..h / 200).map(move |y| (x * 200, y * 200))) {
                let n = count(&changed, w, Rect { x, y, w: 200, h: 200 });
                assert!(n > 150, "{value}: only {n} pixels at {x}, {y}");
            }
            // The picture under it stays readable.
            assert!(count(&changed, w, Rect { x: 0, y: 0, w, h }) < (w * h / 5) as usize);
        }
    }

    #[test]
    fn watermark_keeps_to_its_area() {
        let (w, h) = (600, 400);
        let mark = Rect { x: 100, y: 100, w: 300, h: 200 };
        let changed = marked(128, (w, h), mark, "Petr Novák");
        let inside = count(&changed, w, mark);
        assert!(inside > 300);
        assert_eq!(count(&changed, w, Rect { x: 0, y: 0, w, h }), inside);
    }

    #[test]
    fn small_picture_has_the_whole_watermark() {
        let (w, h) = (90, 60);
        let changed = marked(128, (w, h), Rect { x: 0, y: 0, w, h }, "Petr Novák");
        // From one side to the other, but not cut off.
        let column = |x| count(&changed, w, Rect { x, y: 0, w: 1, h }) > 0;
        let (first, last) = ((0..w).find(|x| column(*x)).unwrap(), (0..w).rfind(|x| column(*x)).unwrap());
        assert!(first < 25 && last > 65, "{first} {last}");
    }

    #[test]
    fn watermark_goes_uphill() {
        let (w, h) = (90, 60);
        let changed = marked(128, (w, h), Rect { x: 0, y: 0, w, h }, "MMMMMM");
        let middle = |left: i32| {
            let rows: Vec<i32> = (0..h).filter(|y| count(&changed, w, Rect { x: left, y: *y, w: 15, h: 1 }) > 0).collect();
            rows.iter().sum::<i32>() / rows.len().max(1) as i32
        };
        assert!(middle(20) > middle(55) + 5, "{} {}", middle(20), middle(55));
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
