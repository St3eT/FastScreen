//! The full-screen window where an area is chosen.

mod model;

use std::rc::Rc;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::app::{Msg, post};
use crate::controls::{options_height, options_panel};
use crate::geometry::{MARGIN, MIN_VIDEO, Rect, RecordBlock, can_record, toolbar_position};
use crate::i18n::{t, tf};
use crate::recorder::microphones;
use crate::screenshot::Frozen;
use crate::settings::RecordOptions;
use crate::state;
use crate::ui::canvas::{Align, Canvas, Font, R, measure};
use crate::ui::widgets::{ButtonKind, MOD_CONTROL, Pointer, TEXT, Ui, VK_ESCAPE, VK_RETURN, icons};
use crate::ui::window::{Kind, View, Window};
use crate::win::MonitorInfo;
use model::{Hit, Model};

const DIM: f32 = 0.5;

struct Overlay {
    picture: Rc<Frozen>,
    bitmap: Option<ID2D1Bitmap>,
    model: Model,
    /// Positions relative to the window.
    monitors: Vec<Rect>,
    scales: Vec<f32>,
    options: RecordOptions,
    show_options: bool,
    microphones: Vec<(String, String)>,
}

pub fn open(picture: Rc<Frozen>, monitors: &[MonitorInfo], options: RecordOptions) -> windows::core::Result<Window> {
    let (x, y) = picture.origin;
    let (w, h) = (picture.w, picture.h);
    let view = Overlay {
        bitmap: None,
        model: Model::new(Rect { x: 0, y: 0, w, h }),
        monitors: monitors.iter().map(|m| Rect { x: m.rect.x - x, y: m.rect.y - y, ..m.rect }).collect(),
        scales: monitors.iter().map(|m| m.scale).collect(),
        picture,
        options,
        show_options: false,
        microphones: Vec::new(),
    };
    Window::create(Kind::Overlay, "FastScreen", Rect { x, y, w, h }, 1.0, Box::new(view))
}

fn area(r: Rect) -> R {
    R::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

impl Overlay {
    /// Monitor under the middle of `r`.
    fn monitor(&self, r: Rect) -> usize {
        let middle = (r.x + r.w / 2, r.y + r.h / 2);
        self.monitors.iter().position(|m| m.contains(middle)).unwrap_or(0)
    }

    fn on_desktop(&self, r: Rect) -> Rect {
        Rect { x: r.x + self.picture.origin.0, y: r.y + self.picture.origin.1, ..r }
    }

    fn draw(&mut self, ui: &Ui, c: &Canvas) {
        let all = ui.area;
        if self.bitmap.is_none() {
            self.bitmap = c.bitmap(self.picture.w as u32, self.picture.h as u32, &self.picture.bgra).ok();
        }
        if let Some(b) = &self.bitmap {
            c.image(b, all);
        }
        let Some(sel) = self.model.selection() else {
            c.fill(all, 0, DIM);
            return;
        };
        let s = area(sel);
        for r in [
            R::new(0.0, 0.0, all.w, s.y),
            R::new(0.0, s.bottom(), all.w, all.h - s.bottom()),
            R::new(0.0, s.y, s.x, s.h),
            R::new(s.right(), s.y, all.w - s.right(), s.h),
        ] {
            c.fill(r, 0, DIM);
        }
        let line = ui.s(1.0).max(1.0);
        c.stroke_round(s.inset(-line), 0.0, line, 0xFFFFFF);
        let side = ui.s(7.0);
        for x in [s.x, s.x + s.w / 2.0, s.right()] {
            for y in [s.y, s.y + s.h / 2.0, s.bottom()] {
                if (x, y) != (s.x + s.w / 2.0, s.y + s.h / 2.0) {
                    let r = R::new((x - side / 2.0).round(), (y - side / 2.0).round(), side, side);
                    c.fill(r.inset(-line), 0x1B1C1F, 1.0);
                    c.fill(r, 0xFFFFFF, 1.0);
                }
            }
        }
        // Size above the top-left corner, or inside when there is no room.
        let label = format!("{} × {}", sel.w, sel.h);
        let w = measure(&label, Font::Text, ui.s(TEXT), None).0 + ui.s(16.0);
        let h = ui.s(24.0);
        let top = self.monitors[self.monitor(sel)].y as f32;
        let y = if s.y - h - ui.s(8.0) >= top { s.y - h - ui.s(8.0) } else { s.y + ui.s(8.0) };
        let r = R::new(s.x, y, w, h);
        c.fill_round(r, ui.s(4.0), 0x1B1C1F);
        c.text(r, &label, Font::Text, ui.s(TEXT), Align::Center, 0xFFFFFF);
    }

    fn toolbar(&mut self, ui: &mut Ui, sel: Rect, monitor: Rect) {
        let allowed = can_record(sel, &self.monitors);
        let (pad, h) = (ui.s(6.0), ui.s(32.0));
        let labels = [t("bar_save"), t("bar_copy"), t("bar_record"), "", ""];
        let widths = labels.map(|l| if l.is_empty() { h } else { ui.button_width(true, l) });
        let gap = ui.s(4.0);
        let size = (widths.iter().sum::<f32>() + gap * 4.0 + pad * 2.0, h + pad * 2.0);
        let (x, y) = toolbar_position(sel, (size.0 as i32, size.1 as i32), monitor);
        let bar = R::new(x as f32, y as f32, size.0, size.1);
        panel(ui, bar);

        let p = ui.palette;
        let mut x = bar.x + pad;
        let mut slot = |i: usize| {
            let r = R::new(x, bar.y + pad, widths[i], h);
            x += widths[i] + gap;
            r
        };
        let place = self.on_desktop(sel);
        if ui.icon_button(slot(0), Some((icons::SAVE, p.text)), labels[0], ButtonKind::Flat) {
            post(Msg::Save(place));
        }
        if ui.icon_button(slot(1), Some((icons::COPY, p.text)), labels[1], ButtonKind::Flat) {
            post(Msg::Copy(place));
        }
        let record = slot(2);
        let kind = if allowed.is_ok() { ButtonKind::Flat } else { ButtonKind::Disabled };
        if ui.icon_button(record, Some((icons::RECORD, p.danger)), labels[2], kind)
            && let Ok(m) = allowed
        {
            post(Msg::Record(place, m));
        }
        if ui.icon_button(slot(3), Some((icons::SETTINGS, p.text)), "", ButtonKind::Flat) {
            self.show_options = !self.show_options;
            if self.show_options {
                self.microphones = microphones();
            }
        }
        if ui.icon_button(slot(4), Some((icons::CLOSE, p.text)), "", ButtonKind::Flat) {
            post(Msg::Input(state::Input::Cancel));
        }

        let margin = MARGIN as f32;
        // Next to the bar, on the side with more room.
        let beside = |w: f32, h: f32| {
            let below = bar.bottom() + margin;
            let y = if below + h <= monitor.bottom() as f32 { below } else { (bar.y - margin - h).max(monitor.y as f32) };
            R::new((bar.right() - w).max(monitor.x as f32), y, w, h)
        };
        if let Err(why) = allowed
            && record.contains(ui.input.mouse)
        {
            let text = match why {
                RecordBlock::TooSmall => tf("block_small", &[("min", &MIN_VIDEO.to_string())]),
                RecordBlock::MultipleMonitors => t("block_monitors").to_owned(),
            };
            let (w, h) = measure(&text, Font::Text, ui.s(TEXT), None);
            let r = beside(w + ui.s(20.0), h + ui.s(14.0));
            panel(ui, r);
            ui.text(r, &text, Font::Text, Align::Center, p.text);
        } else if self.show_options {
            let video = allowed.is_ok().then_some((sel.w, sel.h));
            let r = beside(ui.s(380.0).min(monitor.w as f32), options_height(ui, video));
            panel(ui, r);
            if options_panel(ui, r.inset(ui.s(14.0)), &mut self.options, &self.microphones, video) {
                post(Msg::Options(self.options.clone()));
            }
        }
    }

    fn mouse(&mut self, ui: &mut Ui) {
        let at = (ui.input.mouse.0 as i32, ui.input.mouse.1 as i32);
        let reach = ui.s(8.0) as i32;
        if ui.input.pressed && !ui.over_control {
            self.model.press(at, reach);
        }
        if self.model.dragging() && ui.input.mouse.0 > -1e5 {
            self.model.moved(at);
        }
        if ui.input.released {
            self.model.release();
        }
        if !ui.over_control {
            ui.pointer = match self.model.hit(at, reach) {
                Hit::Outside => Pointer::Cross,
                Hit::Inside => Pointer::Move,
                Hit::Edge { x: 0, .. } => Pointer::SizeNS,
                Hit::Edge { y: 0, .. } => Pointer::SizeWE,
                Hit::Edge { x, y } if x == y => Pointer::SizeNWSE,
                Hit::Edge { .. } => Pointer::SizeNESW,
            };
        }
    }

    fn keys(&mut self, ui: &mut Ui) {
        if ui.take_key(VK_ESCAPE, 0) || ui.input.right_pressed {
            post(Msg::Input(state::Input::Cancel));
        }
        let Some(sel) = self.model.selection().filter(|_| !self.model.dragging()) else { return };
        let place = self.on_desktop(sel);
        if ui.take_key(u32::from(b'S'), MOD_CONTROL) {
            post(Msg::Save(place));
        }
        if ui.take_key(u32::from(b'C'), MOD_CONTROL) || ui.take_key(VK_RETURN, 0) {
            post(Msg::Copy(place));
        }
        if ui.take_key(u32::from(b'R'), 0)
            && let Ok(m) = can_record(sel, &self.monitors)
        {
            post(Msg::Record(place, m));
        }
    }
}

/// Background of a floating panel. The mouse does not reach what is under it.
fn panel(ui: &mut Ui, r: R) {
    if r.contains(ui.input.mouse) {
        ui.over_control = true;
    }
    if let Some(c) = ui.canvas {
        c.fill_round(r, ui.s(8.0), ui.palette.background);
        c.stroke_round(r, ui.s(8.0), ui.s(1.0), ui.palette.border);
    }
}

impl View for Overlay {
    fn build(&mut self, ui: &mut Ui) {
        let monitor = self.model.selection().map_or(0, |s| self.monitor(s));
        ui.scale = self.scales[monitor];
        if let Some(c) = ui.canvas {
            self.draw(ui, c);
        }
        if let Some(sel) = self.model.selection().filter(|_| !self.model.dragging()) {
            // Lists opened from the panel stay on this monitor.
            ui.area = area(self.monitors[monitor]);
            self.toolbar(ui, sel, self.monitors[monitor]);
        }
        if ui.canvas.is_none() {
            self.mouse(ui);
            self.keys(ui);
        }
    }

    fn closed(&mut self) {
        post(Msg::Input(state::Input::Cancel));
    }

    fn device_lost(&mut self) {
        self.bitmap = None;
    }
}
