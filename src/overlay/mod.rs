//! The full-screen window where an area is chosen.

mod codes;
pub mod drawing;
mod model;
mod watermark;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::{Msg, post};
use crate::code;
use crate::controls::{Devices, options_height, options_panel};
use crate::geometry::{MARGIN, MIN_VIDEO, MonitorInfo, Rect, WindowInfo, RecordBlock, can_record, is_covered, toolbar_at_corner, tools_position};
use crate::i18n::{t, tf};
use crate::platform::{self, ocr, system};
use crate::screenshot::Frozen;
use crate::settings::{RecordOptions, Settings};
use crate::state;
use crate::ui::canvas::{Align, Bitmap, Canvas, Font, R, measure};
use crate::ui::icons::Icon;
use crate::ui::widgets::{ButtonKind, MOD_CONTROL, MOD_SHIFT, Pointer, TEXT, Ui, VK_BACK, VK_ESCAPE, VK_RETURN};
use crate::ui::window::{Kind, View, Window};
use codes::Codes;
use drawing::{COLORS, Drawing, SIZES, Shape, Style, Tool, draw};
use model::{Hit, Model};
use watermark::Watermark;

const DIM: f32 = 0.5;

/// Tools from the top, in two columns. The watermark takes the last place.
const TOOLS: [(Tool, &str); 9] = [
    (Tool::Arrow, "draw_arrow"),
    (Tool::Line, "draw_line"),
    (Tool::Frame, "draw_frame"),
    (Tool::Ellipse, "draw_ellipse"),
    (Tool::Pen, "draw_pen"),
    (Tool::Marker, "draw_marker"),
    (Tool::Text, "draw_text"),
    (Tool::Number, "draw_number"),
    (Tool::Blur, "draw_blur"),
];
const WATERMARK: usize = 9;
const COLOR: usize = 10;
const UNDO: usize = 11;
const REDO: usize = 12;

struct Overlay {
    picture: Arc<Frozen>,
    bitmap: Option<Bitmap>,
    /// The place of a window shown without what covered it, and the picture before that.
    alone: Option<(Rect, Arc<Frozen>)>,
    model: Model,
    drawing: Drawing,
    tool: Option<Tool>,
    color: usize,
    size: usize,
    show_colors: bool,
    watermark: Watermark,
    /// Positions relative to the window.
    monitors: Vec<Rect>,
    scales: Vec<f32>,
    /// Of other programs, the top one first.
    windows: Vec<WindowInfo>,
    options: RecordOptions,
    show_options: bool,
    devices: Devices,
    codes: Codes,
    again: Again,
}

/// An area on the screen to choose, set by the program.
pub type Again = Rc<Cell<Option<Rect>>>;

/// A mouse position over nothing.
const AWAY: (f32, f32) = (-1e6, -1e6);

pub fn open(picture: Arc<Frozen>, monitors: &[MonitorInfo], windows: &[WindowInfo], settings: &Settings, again: Again) -> platform::Result<Window> {
    let (x, y) = picture.origin;
    let (w, h) = (picture.w, picture.h);
    let view = Overlay {
        bitmap: None,
        model: Model::new(Rect { x: 0, y: 0, w, h }),
        drawing: Drawing::default(),
        tool: None,
        color: settings.draw_color,
        size: settings.draw_size,
        show_colors: false,
        watermark: Watermark::new(settings.watermark, &settings.watermark_text),
        monitors: monitors.iter().map(|m| Rect { x: m.rect.x - x, y: m.rect.y - y, ..m.rect }).collect(),
        scales: monitors.iter().map(|m| m.scale).collect(),
        windows: windows.iter().map(|w| WindowInfo { rect: Rect { x: w.rect.x - x, y: w.rect.y - y, ..w.rect }, ..*w }).collect(),
        picture,
        alone: None,
        options: settings.record.clone(),
        show_options: false,
        devices: Devices::default(),
        codes: Codes::default(),
        again,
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

    /// The window under the mouse.
    fn under(&self, mouse: (f32, f32)) -> Option<&WindowInfo> {
        self.windows.iter().find(|w| w.rect.contains((mouse.0 as i32, mouse.1 as i32)))
    }

    /// The window that is exactly selected. Its part outside the desktop cannot be.
    fn chosen_window(&self, sel: Rect) -> Option<isize> {
        self.windows.iter().find(|w| model::whole(w.rect, self.model.desktop()) == Some(sel)).map(|w| w.handle)
    }

    /// Shows the chosen window without what lies over it, like a video of it.
    fn uncover(&mut self) {
        self.cover();
        let Some(w) = self.model.selection().and_then(|s| self.chosen_window(s)) else { return };
        let Some(rect) = self.windows.iter().find(|i| i.handle == w).map(|i| i.rect).filter(|_| is_covered(w, &self.windows)) else { return };
        let place = self.on_desktop(rect);
        if let Some(image) = system::window_picture(w, place) {
            let alone = Arc::new(self.picture.with(&image, (place.x, place.y)));
            let before = std::mem::replace(&mut self.picture, alone);
            self.alone = Some((rect, before));
            self.picture_changed();
        }
    }

    /// Back to the desktop as it was.
    fn cover(&mut self) {
        if let Some((_, before)) = self.alone.take() {
            self.picture = before;
            self.picture_changed();
        }
    }

    fn picture_changed(&mut self) {
        self.bitmap = None;
        post(Msg::Picture(self.picture.clone()));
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
            // What a click would select.
            if let (Some(w), Some(b)) = (self.under(ui.input.mouse), &self.bitmap) {
                let r = area(w.rect);
                c.clip(r);
                c.image(b, all);
                c.unclip();
                c.stroke_round(r, 0.0, ui.s(3.0), ui.palette.accent);
            }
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
        c.clip(s);
        draw(c, self.drawing.shapes(), self.drawing.typing());
        draw(c, self.mark(sel).as_slice(), false);
        c.unclip();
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
        // The buttons are above when the mouse ended there.
        let y = if s.y - h - ui.s(8.0) >= top && !self.model.corner().1 { s.y - h - ui.s(8.0) } else { s.y + ui.s(8.0) };
        let r = R::new(s.x, y, w, h);
        c.fill_round(r, ui.s(4.0), 0x1B1C1F);
        c.text(r, &label, Font::Text, ui.s(TEXT), Align::Center, 0xFFFFFF);
    }

    /// The monitor to record, or why it is not possible.
    fn recordable(&self, sel: Rect) -> Result<usize, String> {
        if !self.drawing.is_empty() {
            return Err(t("block_drawing").to_owned());
        }
        // Without it the video would go out unmarked.
        if self.watermark.is_on() {
            return Err(t("block_watermark").to_owned());
        }
        can_record(sel, &self.monitors).map_err(|why| match why {
            RecordBlock::TooSmall => tf("block_small", &[("min", &MIN_VIDEO.to_string())]),
            RecordBlock::MultipleMonitors => t("block_monitors").to_owned(),
        })
    }

    /// The watermark over the selection, when it is on.
    fn mark(&self, sel: Rect) -> Option<Shape> {
        let text = self.watermark.shown()?;
        Some(drawing::watermark(sel, text, self.scales[self.monitor(sel)]))
    }

    /// Everything to paint into the picture.
    fn finished(&mut self, sel: Rect) -> Vec<Shape> {
        self.drawing.finish();
        self.end_watermark();
        self.drawing.shapes().iter().cloned().chain(self.mark(sel)).collect()
    }

    /// Chooses the area used last, unless something would be lost by it.
    fn choose_again(&mut self) {
        let Some(r) = self.again.take() else { return };
        if self.drawing.is_empty() && !self.model.dragging() {
            self.model.choose(Rect { x: r.x - self.picture.origin.0, y: r.y - self.picture.origin.1, ..r });
            self.uncover();
        }
    }

    fn end_watermark(&mut self) {
        if self.watermark.typing() {
            self.watermark.finish();
            self.keep_watermark();
        }
    }

    fn keep_watermark(&self) {
        post(Msg::Watermark(self.watermark.is_on(), self.watermark.text().to_owned()));
    }

    fn save(&mut self, sel: Rect) {
        let shapes = self.finished(sel);
        post(Msg::Save(self.on_desktop(sel), shapes));
    }

    fn copy(&mut self, sel: Rect) {
        let shapes = self.finished(sel);
        post(Msg::Copy(self.on_desktop(sel), shapes));
    }

    fn pin(&mut self, sel: Rect) {
        let shapes = self.finished(sel);
        post(Msg::Pin(self.on_desktop(sel), shapes));
    }

    /// Leaves one thing at a time: typing, the tool, the selection.
    fn back(&mut self) {
        if self.watermark.typing() {
            self.end_watermark();
        } else if self.drawing.typing() {
            self.drawing.finish();
        } else if self.tool.take().is_none() {
            post(Msg::Input(state::Input::Cancel));
        }
        self.show_colors = false;
    }

    /// Where the tools are, and the list of colors opened from them.
    fn tools_places(ui: &Ui, sel: Rect, bar: R, monitor: Rect) -> (R, R) {
        let (pad, side, gap) = (ui.s(6.0), ui.s(32.0), ui.s(4.0));
        let size = (2.0 * side + gap + 2.0 * pad, 7.0 * side + 6.0 * gap + 2.0 * pad);
        let bar = Rect { x: bar.x as i32, y: bar.y as i32, w: bar.w.ceil() as i32, h: bar.h.ceil() as i32 };
        let (x, y) = tools_position(sel, (size.0 as i32, size.1 as i32), bar, monitor);
        let r = R::new(x as f32, y as f32, size.0, size.1);
        let (w, h) = (COLORS.len() as f32 * (side + gap) - gap + 2.0 * pad, 2.0 * side + gap + 2.0 * pad);
        let y = (r.y + 5.0 * (side + gap)).min(monitor.bottom() as f32 - h);
        (r, R::new(beside_tools(r, w, gap, monitor), y, w, h))
    }

    /// Drawing tools beside the selection.
    fn tools(&mut self, ui: &mut Ui, r: R, monitor: Rect) {
        let (pad, side, gap) = (ui.s(6.0), ui.s(32.0), ui.s(4.0));
        panel(ui, r);
        let slot = |i: usize| match i {
            // The colour is as wide as both columns.
            COLOR => R::new(r.x + pad, r.y + pad + 5.0 * (side + gap), 2.0 * side + gap, side),
            i => {
                let place = if i > COLOR { i + 1 } else { i };
                R::new(r.x + pad + (place % 2) as f32 * (side + gap), r.y + pad + (place / 2) as f32 * (side + gap), side, side)
            }
        };
        let p = ui.palette;

        for (i, (tool, _)) in TOOLS.into_iter().enumerate() {
            let on = self.tool == Some(tool);
            if let Some(c) = ui.canvas.filter(|_| on) {
                c.fill_round(slot(i), ui.s(4.0), p.accent);
            }
            if ui.icon_button(slot(i), None, "", ButtonKind::Flat) {
                self.drawing.finish();
                self.end_watermark();
                self.tool = (!on).then_some(tool);
                self.show_colors = false;
            }
            if let Some(c) = ui.canvas {
                let hover = slot(i).contains(ui.input.mouse);
                tool_icon(ui, c, slot(i), tool, if on && !hover { p.on_accent } else { p.text });
            }
        }
        let on = self.watermark.is_on();
        if let Some(c) = ui.canvas.filter(|_| on) {
            c.fill_round(slot(WATERMARK), ui.s(4.0), p.accent);
        }
        let tint = if on && !slot(WATERMARK).contains(ui.input.mouse) { p.on_accent } else { p.text };
        if ui.icon_button(slot(WATERMARK), Some((Icon::Watermark, tint)), "", ButtonKind::Flat) {
            self.drawing.finish();
            self.show_colors = false;
            if self.watermark.typing() { self.end_watermark() } else { self.watermark.open() }
        }
        if ui.icon_button(slot(COLOR), None, "", ButtonKind::Flat) {
            self.end_watermark();
            self.show_colors = !self.show_colors;
        }
        if let Some(c) = ui.canvas {
            let r = slot(COLOR);
            swatch(ui, c, R { w: side, ..r }, COLORS[self.color], false);
            size_icon(ui, c, R { x: r.right() - side, w: side, ..r }, self.size, p.text);
        }
        for (i, icon, can) in [(UNDO, Icon::Undo, !self.drawing.is_untouched()), (REDO, Icon::Redo, self.drawing.can_redo())] {
            let kind = if can { ButtonKind::Flat } else { ButtonKind::Disabled };
            if ui.icon_button(slot(i), Some((icon, p.text)), "", kind) {
                if icon == Icon::Undo { self.drawing.undo() } else { self.drawing.redo() }
            }
        }

        let names = TOOLS.iter().map(|(_, name)| *name).chain(["draw_watermark", "draw_color", "draw_undo", "draw_redo"]);
        if !self.show_colors
            && !self.watermark.typing()
            && let Some((i, name)) = names.enumerate().find(|(i, _)| slot(*i).contains(ui.input.mouse))
        {
            let w = measure(t(name), Font::Text, ui.s(TEXT), None).0;
            let (w, h) = (w + ui.s(20.0), ui.s(28.0));
            let at = R::new(beside_tools(r, w, gap, monitor), slot(i).y + (side - h) / 2.0, w, h);
            if let Some(c) = ui.canvas {
                c.fill_round(at, ui.s(4.0), p.background);
                c.stroke_round(at, ui.s(4.0), ui.s(1.0), p.border);
            }
            ui.text(at, t(name), Font::Text, Align::Center, p.text);
        }
    }

    fn colors(&mut self, ui: &mut Ui, r: R) {
        let (pad, side, gap) = (ui.s(6.0), ui.s(32.0), ui.s(4.0));
        panel(ui, r);
        for (i, color) in COLORS.into_iter().enumerate() {
            let at = R::new(r.x + pad + i as f32 * (side + gap), r.y + pad, side, side);
            if ui.icon_button(at, None, "", ButtonKind::Flat) {
                self.color = i;
                self.show_colors = false;
                post(Msg::DrawStyle(self.color, self.size));
            }
            if let Some(c) = ui.canvas {
                swatch(ui, c, at, color, i == self.color);
            }
        }
        for i in 0..SIZES {
            let at = R::new(r.x + pad + i as f32 * (side + gap), r.y + pad + side + gap, side, side);
            if ui.icon_button(at, None, "", ButtonKind::Flat) {
                self.size = i;
                self.show_colors = false;
                post(Msg::DrawStyle(self.color, self.size));
            }
            if let Some(c) = ui.canvas {
                size_icon(ui, c, at, i, ui.palette.text);
                if i == self.size {
                    c.stroke_round(at.inset(ui.s(3.0)), ui.s(4.0), ui.s(2.0), ui.palette.accent);
                }
            }
        }
        if ui.input.pressed && !ui.over_control {
            self.show_colors = false;
        }
    }

    /// Beside its button: the text, and a button that turns it off.
    fn watermark_place(ui: &Ui, tools: R, monitor: Rect) -> R {
        let (pad, side, gap) = (ui.s(6.0), ui.s(32.0), ui.s(4.0));
        let w = ui.s(240.0) + gap + ui.button_width(false, t("watermark_off")) + 2.0 * pad;
        R::new(beside_tools(tools, w, gap, monitor), tools.y + 4.0 * (side + gap), w, side + 2.0 * pad)
    }

    fn watermark_panel(&mut self, ui: &mut Ui, r: R) {
        let (pad, side, gap) = (ui.s(6.0), ui.s(32.0), ui.s(4.0));
        panel(ui, r);
        let p = ui.palette;
        let field = R::new(r.x + pad, r.y + pad, ui.s(240.0), side);
        if let Some(c) = ui.canvas {
            c.fill_round(field, ui.s(4.0), p.surface);
            c.stroke_round(field, ui.s(4.0), ui.s(1.0), p.accent);
            let inside = R { x: field.x + ui.s(8.0), w: field.w - ui.s(16.0), ..field };
            let (text, size) = (self.watermark.text(), ui.s(TEXT));
            let (w, h) = measure(text, Font::Text, size, None);
            // The end of a long text stays in sight.
            let line = R { x: inside.x - (w - inside.w).max(0.0), w: w + size, ..inside };
            let bar = R::new(line.x, (field.y + (field.h - h) / 2.0).round(), w, h);
            c.clip(inside);
            if self.watermark.is_chosen() {
                c.fill(bar, p.accent, 1.0);
            }
            c.text(line, text, Font::Text, size, Align::Left, if self.watermark.is_chosen() { p.on_accent } else { p.text });
            if text.is_empty() {
                c.text(R { x: inside.x + ui.s(4.0), w: inside.w - ui.s(4.0), ..inside }, t("watermark_hint"), Font::Text, size, Align::Left, p.muted);
            }
            c.unclip();
            if !self.watermark.is_chosen() {
                c.fill(R { x: (bar.x + w).min(inside.right()), w: ui.s(1.0).max(1.0), ..bar }, p.text, 1.0);
            }
        }
        let off = R::new(field.right() + gap, field.y, r.right() - pad - field.right() - gap, side);
        if ui.button(off, t("watermark_off"), ButtonKind::Flat) {
            self.watermark.turn_off();
            self.keep_watermark();
        } else if ui.input.pressed && !ui.over_control {
            // This click only closes the panel.
            self.end_watermark();
            ui.over_control = true;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, sel: Rect, monitor: Rect) {
        let allowed = self.recordable(sel);
        let (pad, h) = (ui.s(6.0), ui.s(32.0));
        // Copying is used the most, so it is the closest to the mouse.
        let labels = ["", "", t("bar_record"), "", "", t("bar_save"), t("bar_copy")];
        let mut widths = labels.map(|l| if l.is_empty() { h } else { ui.button_width(true, l) });
        let gap = ui.s(4.0);
        if !ocr::AVAILABLE {
            // Takes no room, not even the gap.
            widths[4] = -gap;
        }
        let size = (widths.iter().sum::<f32>() + gap * 6.0 + pad * 2.0, h + pad * 2.0);
        let (x, y) = toolbar_at_corner(sel, (size.0 as i32, size.1 as i32), (widths[6] + pad) as i32, self.model.corner(), monitor);
        let bar = R::new(x as f32, y as f32, size.0, size.1);
        let (tools, colors) = Self::tools_places(ui, sel, bar, monitor);
        let mouse = ui.input.mouse;
        let mark = Self::watermark_place(ui, tools, monitor);
        let covered = self.show_colors && colors.contains(mouse) || self.watermark.typing() && mark.contains(mouse);
        if covered && !self.show_options {
            // What opens from the tools may lie over buttons, which must not see the mouse.
            ui.input.mouse = AWAY;
        }
        panel(ui, bar);

        let p = ui.palette;
        let mut x = bar.x + pad;
        let mut slot = |i: usize| {
            let r = R::new(x, bar.y + pad, widths[i], h);
            x += widths[i] + gap;
            r
        };
        let place = self.on_desktop(sel);
        if ui.icon_button(slot(0), Some((Icon::Close, p.text)), labels[0], ButtonKind::Flat) {
            post(Msg::Input(state::Input::Cancel));
        }
        if ui.icon_button(slot(1), Some((Icon::Settings, p.text)), labels[1], ButtonKind::Flat) {
            self.end_watermark();
            self.show_options = !self.show_options;
            if self.show_options {
                self.devices = Devices::connected();
            }
        }
        let record = slot(2);
        let kind = if allowed.is_ok() { ButtonKind::Flat } else { ButtonKind::Disabled };
        if ui.icon_button(record, Some((Icon::Record, p.danger)), labels[2], kind)
            && let Ok(m) = &allowed
        {
            post(Msg::Record(place, *m, self.chosen_window(sel)));
        }
        let pin = slot(3);
        if ui.icon_button(pin, Some((Icon::Pin, p.text)), labels[3], ButtonKind::Flat) {
            self.pin(sel);
        }
        let text = slot(4);
        if ocr::AVAILABLE && ui.icon_button(text, Some((Icon::Text, p.text)), labels[4], ButtonKind::Flat) {
            post(Msg::ReadText(place));
        }
        if ui.icon_button(slot(5), Some((Icon::Save, p.text)), labels[5], ButtonKind::Flat) {
            self.save(sel);
        }
        if ui.icon_button(slot(6), Some((Icon::Copy, p.text)), labels[6], ButtonKind::Flat) {
            self.copy(sel);
        }

        let margin = MARGIN as f32;
        // Next to the bar, on the side with more room.
        let beside = |w: f32, h: f32| {
            let below = bar.bottom() + margin;
            let y = if below + h <= monitor.bottom() as f32 { below } else { (bar.y - margin - h).max(monitor.y as f32) };
            R::new((bar.right() - w).max(monitor.x as f32), y, w, h)
        };
        let hint = match &allowed {
            _ if pin.contains(ui.input.mouse) => Some(t("bar_pin")),
            _ if text.contains(ui.input.mouse) => Some(t("bar_text")),
            Err(text) if record.contains(ui.input.mouse) => Some(text.as_str()),
            _ => None,
        };
        if let Some(text) = hint {
            let (w, h) = measure(text, Font::Text, ui.s(TEXT), None);
            let r = beside(w + ui.s(20.0), h + ui.s(14.0));
            panel(ui, r);
            ui.text(r, text, Font::Text, Align::Center, p.text);
        } else if self.show_options {
            let video = allowed.is_ok().then_some((sel.w, sel.h));
            let r = beside(ui.s(380.0).min(monitor.w as f32), options_height(ui, video));
            panel(ui, r);
            if options_panel(ui, r.inset(ui.s(14.0)), &mut self.options, &self.devices, video) {
                post(Msg::Options(self.options.clone()));
            }
        } else if let Some(text) = self.codes.text(sel) {
            code_panel(ui, text, monitor, beside);
        }
        if !self.show_options {
            self.tools(ui, tools, monitor);
            ui.input.mouse = mouse;
            if self.show_colors {
                self.colors(ui, colors);
            }
            if self.watermark.typing() {
                self.watermark_panel(ui, mark);
            }
        }
        ui.input.mouse = mouse;
    }

    fn mouse(&mut self, ui: &mut Ui) {
        let at = (ui.input.mouse.0 as i32, ui.input.mouse.1 as i32);
        let reach = ui.s(8.0) as i32;
        let near = ui.s(5.0);
        let hit = self.model.hit(at, reach);
        if let Some(sel) = self.model.selection().filter(|_| self.tool.is_some() || !self.drawing.is_empty()) {
            // Pressing outside would start a new selection and lose the drawing.
            let clamped = (at.0.clamp(sel.x, sel.right()), at.1.clamp(sel.y, sel.bottom()));
            if ui.input.pressed && !ui.over_control {
                match (hit, self.tool) {
                    (Hit::Inside, Some(Tool::Text)) if self.drawing.grab_text(at, near) => {}
                    (Hit::Inside, Some(tool)) => self.drawing.press(tool, at, Style { color: self.color, size: self.size, scale: ui.scale }),
                    (Hit::Inside, None) if self.drawing.grab(at, near) => {}
                    (Hit::Outside, _) => self.drawing.finish(),
                    _ => {
                        self.drawing.finish();
                        self.model.press(at, reach);
                    }
                }
            }
            if ui.input.mouse.0 > -1e5 {
                self.drawing.moved(clamped, &self.picture);
            }
            if ui.input.released {
                self.drawing.release();
            }
        } else if ui.input.pressed && !ui.over_control {
            self.model.press(at, reach);
        }
        if self.model.dragging() && ui.input.mouse.0 > -1e5 {
            self.model.moved(at);
        }
        if ui.input.released {
            let clicked = self.model.dragging() && self.model.selection().is_none();
            self.model.release();
            if let Some(w) = self.under(ui.input.mouse).filter(|_| clicked).map(|w| w.rect) {
                self.model.choose(w);
                self.uncover();
            }
        }
        // Elsewhere the window would be cut off where the selection goes on.
        if let (Some((r, _)), Some(s), true) = (&self.alone, self.model.selection(), self.drawing.is_empty())
            && (s.x < r.x || s.y < r.y || s.right() > r.right() || s.bottom() > r.bottom())
        {
            self.cover();
        }
        if !ui.over_control {
            ui.pointer = match self.model.hit(at, reach) {
                Hit::Outside if !self.drawing.is_empty() => Pointer::Arrow,
                Hit::Outside => Pointer::Cross,
                Hit::Inside if self.tool == Some(Tool::Text) && self.drawing.can_grab_text(at, near) => Pointer::Move,
                Hit::Inside if self.tool.is_some() => Pointer::Cross,
                Hit::Inside => Pointer::Move,
                Hit::Edge { x: 0, .. } => Pointer::SizeNS,
                Hit::Edge { y: 0, .. } => Pointer::SizeWE,
                Hit::Edge { x, y } if x == y => Pointer::SizeNWSE,
                Hit::Edge { .. } => Pointer::SizeNESW,
            };
        }
    }

    /// Takes the keyboard before any button or shortcut can.
    fn typing(&mut self, ui: &mut Ui) {
        let mark = self.watermark.typing();
        if !mark && !self.drawing.typing() {
            return;
        }
        if let Some(c) = ui.input.typed.take() {
            if mark { self.watermark.type_char(c) } else { self.drawing.type_char(c) }
        }
        if let Some(k) = ui.input.key.filter(|k| k.modifiers != MOD_CONTROL) {
            ui.input.key = None;
            match (k.vk, mark) {
                (VK_RETURN | VK_ESCAPE, true) => self.end_watermark(),
                (VK_RETURN | VK_ESCAPE, false) => self.drawing.finish(),
                (VK_BACK, true) => self.watermark.erase(),
                (VK_BACK, false) => self.drawing.erase(),
                _ => {}
            }
        }
    }

    fn keys(&mut self, ui: &mut Ui) {
        if ui.take_key(VK_ESCAPE, 0) || ui.input.right_clicked {
            self.back();
        }
        let Some(sel) = self.model.selection().filter(|_| !self.model.dragging()) else { return };
        let place = self.on_desktop(sel);
        if ui.take_key(u32::from(b'S'), MOD_CONTROL) {
            self.save(sel);
        }
        if ui.take_key(u32::from(b'C'), MOD_CONTROL) || ui.take_key(VK_RETURN, 0) {
            self.copy(sel);
        }
        if ui.take_key(u32::from(b'Z'), MOD_CONTROL) {
            self.drawing.undo();
        }
        if ui.take_key(u32::from(b'Y'), MOD_CONTROL) || ui.take_key(u32::from(b'Z'), MOD_CONTROL | MOD_SHIFT) {
            self.drawing.redo();
        }
        if ui.take_key(u32::from(b'P'), 0) {
            self.pin(sel);
        }
        if ocr::AVAILABLE && ui.take_key(u32::from(b'T'), 0) {
            post(Msg::ReadText(place));
        }
        if ui.take_key(u32::from(b'R'), 0)
            && let Ok(m) = self.recordable(sel)
        {
            post(Msg::Record(place, m, self.chosen_window(sel)));
        }
    }
}

/// Shows what a QR code says. Nothing opens without a click.
fn code_panel(ui: &mut Ui, text: &str, monitor: Rect, place: impl Fn(f32, f32) -> R) {
    let (pad, h, gap) = (ui.s(12.0), ui.s(32.0), ui.s(4.0));
    let shown = code::shown(text, code::LONGEST);
    let widest = ui.s(380.0).min(monitor.w as f32) - 2.0 * pad;
    let one = measure(&shown, Font::Text, ui.s(TEXT), None).0;
    let lines = measure(&shown, Font::Text, ui.s(TEXT), Some(widest)).1;
    let (copy, open) = (ui.button_width(true, t("code_copy")), ui.button_width(false, t("code_open")));
    let w = one.min(widest).max(copy + gap + open);
    let r = place(w + 2.0 * pad, lines + h + 2.5 * pad);
    panel(ui, r);
    if let Some(c) = ui.canvas {
        c.paragraph(R::new(r.x + pad, r.y + pad, w, lines), &shown, ui.s(TEXT), ui.palette.text);
    }
    let y = r.bottom() - pad / 2.0 - h;
    if ui.icon_button(R::new(r.x + pad / 2.0, y, copy, h), Some((Icon::Copy, ui.palette.text)), t("code_copy"), ButtonKind::Flat) {
        post(Msg::CopyText(text.to_owned()));
    }
    if code::is_link(text) && ui.button(R::new(r.x + pad / 2.0 + copy + gap, y, open, h), t("code_open"), ButtonKind::Flat) {
        post(Msg::OpenLink(text.to_owned()));
    }
}

/// Left edge of something `w` wide on the side of the tools with room for it.
fn beside_tools(tools: R, w: f32, gap: f32, monitor: Rect) -> f32 {
    let left = tools.x - w - gap;
    if left >= monitor.x as f32 { left } else { tools.right() + gap }
}

/// A filled circle with an outline that keeps black and white visible.
fn swatch(ui: &Ui, c: &Canvas, r: R, color: u32, chosen: bool) {
    let dot = r.inset(ui.s(8.0));
    c.fill_round(dot, dot.w / 2.0, color);
    c.stroke_round(dot, dot.w / 2.0, ui.s(1.0), ui.palette.muted);
    if chosen {
        c.stroke_round(r.inset(ui.s(4.0)), r.w, ui.s(2.0), ui.palette.accent);
    }
}

/// A dot as large as the lines will be.
fn size_icon(ui: &Ui, c: &Canvas, r: R, size: usize, color: u32) {
    let d = ui.s([4.0, 8.0, 14.0][size]);
    c.fill_round(R::new(r.x + ((r.w - d) / 2.0).round(), r.y + ((r.h - d) / 2.0).round(), d, d), d / 2.0, color);
}

fn tool_icon(ui: &Ui, c: &Canvas, r: R, tool: Tool, color: u32) {
    let r = r.inset(ui.s(8.0));
    match tool {
        Tool::Arrow => c.polygon(&drawing::arrow((r.x + ui.s(1.0), r.bottom() - ui.s(1.0)), (r.right(), r.y), 0.55 * ui.scale), color),
        Tool::Line => c.line(&[(r.x + ui.s(1.0), r.bottom() - ui.s(1.0)), (r.right() - ui.s(1.0), r.y + ui.s(1.0))], false, ui.s(2.0), color, 1.0),
        Tool::Frame => c.stroke_round(r.inset(ui.s(1.0)), 0.0, ui.s(2.0), color),
        Tool::Ellipse => c.line(&drawing::ellipse(R { y: r.y + ui.s(2.0), h: r.h - ui.s(4.0), ..r }.inset(ui.s(1.0))), true, ui.s(2.0), color, 1.0),
        Tool::Pen => {
            let wave = |i: i32| (r.x + r.w * i as f32 / 24.0, r.y + r.h * (0.5 - 0.35 * (i as f32 / 24.0 * std::f32::consts::TAU).sin()));
            c.line(&(0..=24).map(wave).collect::<Vec<_>>(), false, ui.s(2.0), color, 1.0);
        }
        Tool::Marker => {
            c.line(&[(r.x + ui.s(3.0), r.bottom() - ui.s(5.0)), (r.right() - ui.s(3.0), r.y + ui.s(5.0))], false, ui.s(7.0), color, 0.5);
            c.line(&[(r.x, r.bottom()), (r.right(), r.bottom())], false, ui.s(1.0), color, 1.0);
        }
        Tool::Number => {
            c.line(&drawing::ellipse(r.inset(-ui.s(1.0))), true, ui.s(1.5), color, 1.0);
            c.text(r, "1", Font::Bold, ui.s(12.0), Align::Center, color);
        }
        Tool::Text => c.text(r.inset(-ui.s(4.0)), "T", Font::Bold, ui.s(18.0), Align::Center, color),
        Tool::Blur => {
            let side = r.w / 4.0;
            for i in (0..16).filter(|i| (i % 4 + i / 4) % 2 == 0) {
                c.fill(R::new(r.x + (i % 4) as f32 * side, r.y + (i / 4) as f32 * side, side, side), color, 1.0);
            }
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
        self.choose_again();
        let monitor = self.model.selection().map_or(0, |s| self.monitor(s));
        ui.scale = self.scales[monitor];
        if let Some(c) = ui.canvas {
            self.draw(ui, c);
        }
        self.typing(ui);
        if let Some(sel) = self.model.selection().filter(|_| !self.model.dragging() && !self.drawing.dragging()) {
            let (picture, place) = (&self.picture, self.on_desktop(sel));
            self.codes.look(sel, |_| picture.crop(place));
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

#[cfg(all(test, any(not(windows), feature = "software")))]
mod pictures {
    use super::*;
    use crate::render::window_picture;
    use crate::settings::ThemeChoice;

    #[test]
    fn selection() {
        let mut watermark = Watermark::new(true, "Petr Novák");
        view("selection", watermark.clone(), true);
        watermark.open();
        view("watermark", watermark, false);
    }

    #[test]
    fn code() {
        let long = "https://example.com/a/very/long/address/that/does/not/fit/on/one/line?and=still&goes=on&and=on";
        let mut image = crate::code::tests::picture(long, 4, (0, 255));
        let (w, h) = (image.w as i32, image.h as i32);
        let mut view = Overlay {
            bitmap: None,
            model: Model::new(Rect { x: 0, y: 0, w: 900, h: 640 }),
            drawing: Drawing::default(),
            tool: None,
            color: 0,
            size: 0,
            show_colors: false,
            watermark: Watermark::new(false, ""),
            monitors: vec![Rect { x: 0, y: 0, w: 900, h: 640 }],
            scales: vec![1.0],
            windows: Vec::new(),
            picture: Arc::new(Frozen { origin: (0, 0), w: 900, h: 640, bgra: vec![200; 900 * 640 * 4] }),
            alone: None,
            options: RecordOptions::default(),
            show_options: false,
            devices: Devices::default(),
            codes: Codes::default(),
            again: Again::default(),
        };
        let frozen = Arc::get_mut(&mut view.picture).unwrap();
        for y in 0..h as usize {
            let row = w as usize * 4;
            frozen.bgra[(y + 40) * 3600 + 400..][..row].copy_from_slice(&image.bgra[y * row..][..row]);
        }
        image.bgra.clear();
        let sel = Rect { x: 100, y: 40, w, h };
        view.model.choose(sel);
        while view.codes.text(sel).is_none() {
            let picture = view.picture.clone();
            view.codes.look(sel, |r| picture.crop(r));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(view.codes.text(sel), Some(long));
        window_picture("code", &mut view, (900, 640), 1.0, ThemeChoice::Dark);
    }

    fn view(name: &str, watermark: Watermark, show_options: bool) {
        let (w, h) = (900, 640);
        let bgra = (0..w * h).flat_map(|i| [(i % w / 6) as u8, 120, (i / w / 4) as u8, 255]).collect();
        let picture = Arc::new(Frozen { origin: (0, 0), w, h, bgra });
        let desktop = Rect { x: 0, y: 0, w, h };
        let mut model = Model::new(desktop);
        model.press((60, 50), 5);
        model.moved((760, 330));
        model.release();
        let mut drawing = Drawing::default();
        for (tool, from, to) in [(Tool::Arrow, (100, 250), (260, 120)), (Tool::Frame, (300, 90), (460, 180)), (Tool::Blur, (500, 90), (640, 170)), (Tool::Ellipse, (300, 190), (460, 240)), (Tool::Marker, (120, 300), (280, 300))] {
            drawing.press(tool, from, Style { color: 0, size: 0, scale: 1.0 });
            drawing.moved(to, &picture);
            drawing.release();
        }
        drawing.press(Tool::Number, (120, 90), Style { color: 1, size: 0, scale: 1.0 });
        drawing.release();
        drawing.press(Tool::Text, (300, 260), Style { color: 2, size: 0, scale: 1.0 });
        "Žluť 1€ 😀".chars().for_each(|c| drawing.type_char(c));
        let mut view = Overlay {
            bitmap: None,
            model,
            drawing,
            tool: Some(Tool::Text),
            color: 2,
            size: 1,
            show_colors: false,
            watermark,
            monitors: vec![desktop],
            scales: vec![1.0],
            windows: Vec::new(),
            picture,
            alone: None,
            options: RecordOptions::default(),
            show_options,
            devices: Devices::default(),
            codes: Codes::default(),
            again: Again::default(),
        };
        window_picture(name, &mut view, (w as u32, h as u32), 1.0, ThemeChoice::Dark);
    }
}
