//! The frame around the recorded area.

use super::Result;
use super::window::Window;
use crate::geometry::Rect;
use crate::ui::widgets::Ui;
use crate::ui::window::{Kind, View};

/// Red frame on the screen until dropped, made of four thin windows.
pub struct Frame([Window; 4]);

struct Line;

impl View for Line {
    fn build(&mut self, ui: &mut Ui) {
        if let Some(c) = ui.canvas {
            c.fill(ui.area, 0xE5303A, 1.0);
        }
    }
}

impl Frame {
    /// A line of the given thickness along the inside of `r`.
    pub fn show(r: Rect, line: i32) -> Result<Frame> {
        let side = |r: Rect| Window::create(Kind::Floating, "FastScreen", r, 1.0, Box::new(Line));
        Ok(Frame([
            side(Rect { h: line, ..r })?,
            side(Rect { y: r.bottom() - line, h: line, ..r })?,
            side(Rect { y: r.y + line, w: line, h: r.h - 2 * line, ..r })?,
            side(Rect { x: r.right() - line, y: r.y + line, w: line, h: r.h - 2 * line })?,
        ]))
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.0.iter().for_each(|w| w.destroy());
    }
}
