//! A picture pinned to the desktop: a small window that stays above others.

use std::sync::Arc;

use crate::app::{Msg, post};
use crate::clip::shrink;
use crate::geometry::Rect;
use crate::platform::Result;
use crate::screenshot::Image;
use crate::ui::canvas::{Bitmap, R};
use crate::ui::icons::Icon;
use crate::ui::widgets::{ButtonKind, Pointer, Ui};
use crate::ui::window::{Kind, View, Window};

/// Shorter side of the smallest window.
const LEAST: f32 = 48.0;

struct Pinned {
    picture: Arc<Image>,
    zoom: f32,
    bitmap: Option<((u32, u32), Bitmap)>,
}

/// Shows the picture at `place`, which is as large as the picture.
pub fn show(picture: Image, place: Rect, scale: f32) -> Result<Window> {
    let view = Pinned { picture: Arc::new(picture), zoom: 1.0, bitmap: None };
    Window::create(Kind::Recorded, "FastScreen", place, scale, Box::new(view))
}

/// Size after the wheel turned; never larger than the picture itself.
fn zoomed(size: (u32, u32), zoom: f32, wheel: f32) -> (f32, (i32, i32)) {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let zoom = (zoom * 1.1f32.powf(wheel)).clamp((LEAST / w.min(h)).min(1.0), 1.0);
    (zoom, ((w * zoom).round() as i32, (h * zoom).round() as i32))
}

impl Pinned {
    fn buttons(&self, ui: &mut Ui) {
        let (pad, side, gap) = (ui.s(4.0), ui.s(32.0), ui.s(4.0));
        let size = (3.0 * side + 2.0 * gap + 2.0 * pad, side + 2.0 * pad);
        // A small picture can only be closed with the right button.
        if ui.area.w < size.0 || ui.area.h < size.1 || !ui.area.contains(ui.input.mouse) {
            return;
        }
        let bar = R::new(ui.area.w - size.0, 0.0, size.0, size.1);
        if let Some(c) = ui.canvas {
            c.fill(bar, ui.palette.background, 1.0);
        }
        ui.over_control |= bar.contains(ui.input.mouse);
        for (i, icon) in [Icon::Copy, Icon::Save, Icon::Close].into_iter().enumerate() {
            let r = R::new(bar.x + pad + i as f32 * (side + gap), pad, side, side);
            if ui.icon_button(r, Some((icon, ui.palette.text)), "", ButtonKind::Flat) {
                match icon {
                    Icon::Copy => post(Msg::CopyPinned(self.picture.clone())),
                    Icon::Save => post(Msg::SavePinned(self.picture.clone())),
                    _ => ui.close = true,
                }
            }
        }
    }
}

impl View for Pinned {
    fn build(&mut self, ui: &mut Ui) {
        if ui.input.wheel != 0.0 {
            let (zoom, size) = zoomed((self.picture.w, self.picture.h), self.zoom, ui.input.wheel);
            if zoom != self.zoom {
                self.zoom = zoom;
                ui.size = Some(size);
            }
        }
        if let Some(c) = ui.canvas {
            let size = (ui.area.w as u32, ui.area.h as u32);
            if self.bitmap.as_ref().is_none_or(|(s, _)| *s != size) {
                let small = shrink(&self.picture, size);
                self.bitmap = c.bitmap(size.0, size.1, &small.bgra).ok().map(|b| (size, b));
            }
            if let Some((_, b)) = &self.bitmap {
                c.image(b, ui.area);
            }
        }
        self.buttons(ui);
        if let Some(c) = ui.canvas {
            // Without an edge it would look like a part of what is behind it.
            c.stroke_round(ui.area, 0.0, ui.s(1.0).max(1.0), ui.palette.accent);
        }
        if ui.input.right_clicked {
            ui.close = true;
        }
        if !ui.over_control {
            ui.pointer = Pointer::Move;
            ui.drag_window = ui.input.pressed;
        }
    }

    fn device_lost(&mut self) {
        self.bitmap = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_makes_it_smaller_and_back_but_never_larger() {
        let (zoom, size) = zoomed((1000, 500), 1.0, -1.0);
        assert_eq!(size, (909, 455));
        assert_eq!(zoomed((1000, 500), zoom, 1.0), (1.0, (1000, 500)));
        assert_eq!(zoomed((1000, 500), 1.0, 5.0).1, (1000, 500));
        assert_eq!(zoomed((1000, 500), 1.0, -100.0).1, (96, 48));
        // Already smaller than the smallest size.
        assert_eq!(zoomed((300, 20), 1.0, -3.0), (1.0, (300, 20)));
    }

    #[cfg(any(not(windows), feature = "software"))]
    #[test]
    fn picture() {
        let bgra = (0..400 * 200).flat_map(|i| [(i % 400 / 2) as u8, 150, 90, 255]).collect();
        let mut view = Pinned { picture: Arc::new(Image { w: 400, h: 200, bgra }), zoom: 1.0, bitmap: None };
        crate::render::window_picture("pin", &mut view, (300, 150), 1.0, crate::settings::ThemeChoice::Dark);
    }
}
