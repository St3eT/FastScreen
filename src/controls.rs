//! Video options, the countdown and the panel shown while recording.

use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::app::{Msg, post};
use crate::geometry::{Rect, toolbar_position, video_size};
use crate::i18n::{t, tf};
use crate::recorder::{MAX_VIDEO, Watch};
use crate::settings::{Quality, RecordOptions};
use crate::state;
use crate::ui::canvas::{Align, Font, R, measure};
use crate::ui::widgets::{ButtonKind, ROW, TEXT, Ui, VK_ESCAPE, icons};
use crate::ui::window::{Kind, View, Window, hide_from_capture};
use crate::win::MonitorInfo;

pub fn format_time(t: Duration) -> String {
    let s = t.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

const GAP: f32 = 8.0;

/// Final size when the region is larger than the encoder takes.
fn scaled(region: Option<(i32, i32)>) -> Option<(u32, u32)> {
    let (w, h) = region?;
    let size = video_size(w, h, MAX_VIDEO);
    (w - size.0 as i32 > 1 || h - size.1 as i32 > 1).then_some(size)
}

pub fn options_height(ui: &Ui, region: Option<(i32, i32)>) -> f32 {
    let rows = if scaled(region).is_some() { 7.0 } else { 6.0 };
    ui.s(28.0) + rows * ui.s(ROW) + (rows - 1.0) * ui.s(GAP)
}

/// The six video options. `region` adds a note when the video will be scaled down.
pub fn options_panel(ui: &mut Ui, r: R, o: &mut RecordOptions, mics: &[(String, String)], region: Option<(i32, i32)>) -> bool {
    let before = o.clone();
    let (row, step) = (ui.s(ROW), ui.s(ROW) + ui.s(GAP));
    let split = (r.w * 0.46).round();
    let line = |i: f32| R { y: r.y + i * step, h: row, ..r };
    let field = |i: f32| R { x: r.x + split, w: r.w - split, ..line(i) };
    let name = |i: f32| R { w: split - 6.0, ..line(i) };

    ui.label(name(0.0), t("video_quality"));
    let mut quality = usize::from(o.quality == Quality::High);
    ui.dropdown(field(0.0), &[t("video_small").to_owned(), t("video_high").to_owned()], &mut quality);
    o.quality = [Quality::Small, Quality::High][quality];

    ui.label(name(1.0), t("video_fps"));
    let mut fps = usize::from(o.fps == 60);
    ui.dropdown(field(1.0), &["30".to_owned(), "60".to_owned()], &mut fps);
    o.fps = [30, 60][fps];

    ui.label(name(2.0), t("video_countdown"));
    let mut countdown = usize::from(o.countdown == 3);
    ui.dropdown(field(2.0), &[t("video_countdown_off").to_owned(), "3 s".to_owned()], &mut countdown);
    o.countdown = [0, 3][countdown];

    ui.label(name(3.0), t("video_mic"));
    let mut ids: Vec<Option<&str>> = vec![None];
    let mut names = vec![t("video_mic_off").to_owned()];
    for (id, name) in mics {
        ids.push(Some(id));
        names.push(name.clone());
    }
    if let Some(id) = &before.microphone
        && !ids.contains(&Some(id))
    {
        ids.push(Some(id));
        names.push(t("mic_lost").to_owned());
    }
    let mut mic = ids.iter().position(|id| *id == before.microphone.as_deref()).unwrap_or(0);
    if ui.dropdown(field(3.0), &names, &mut mic) {
        o.microphone = ids[mic].map(str::to_owned);
    }

    ui.checkbox(line(4.0), t("video_sound"), &mut o.system_audio);
    ui.checkbox(line(5.0), t("video_cursor"), &mut o.cursor);
    if let Some((w, h)) = scaled(region) {
        let text = tf("video_scaled", &[("w", &w.to_string()), ("h", &h.to_string())]);
        ui.text(line(6.0), &text, Font::Text, Align::Left, ui.palette.muted);
    }
    *o != before
}

/// Red frame around the recorded area. Clicks pass through it.
struct Frame(HWND);

impl Frame {
    fn show(region: Rect, monitor: MonitorInfo) -> Result<Frame> {
        let line = (2.0 * monitor.scale).round() as i32;
        // Outside the area where there is room, so it covers nothing.
        let (l, t) = ((region.x - line).max(monitor.rect.x), (region.y - line).max(monitor.rect.y));
        let (r, b) = ((region.right() + line).min(monitor.rect.right()), (region.bottom() + line).min(monitor.rect.bottom()));
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(frame_procedure),
                hInstance: module,
                lpszClassName: w!("FastScreenFrame"),
                hbrBackground: CreateSolidBrush(COLORREF(0x003A_30E5)),
                ..Default::default()
            };
            RegisterClassW(&class);
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(ex, w!("FastScreenFrame"), w!(""), WS_POPUP, l, t, r - l, b - t, None, None, Some(module), None)?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            hide_from_capture(hwnd);
            let shape = CreateRectRgn(0, 0, r - l, b - t);
            let hole = CreateRectRgn(line, line, r - l - line, b - t - line);
            CombineRgn(Some(shape), Some(shape), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
            SetWindowRgn(hwnd, Some(shape), true);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(Frame(hwnd))
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn frame_procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Frame and panel shown while recording. They disappear when dropped.
pub struct Controls {
    _frame: Option<Frame>,
    panel: Window,
}

struct Panel {
    watch: Watch,
}

fn panel_buttons(paused: bool) -> [(char, &'static str); 3] {
    let first = if paused { (icons::PLAY, t("rec_resume")) } else { (icons::PAUSE, t("rec_pause")) };
    [first, (icons::STOP, t("rec_stop")), (icons::DELETE, t("rec_discard"))]
}

/// Widths of the time and the buttons. The first button fits both of its texts.
fn panel_widths(scale: f32) -> [f32; 4] {
    let s = |v: f32| (v * scale).round();
    let button = |label: &str| measure(label, Font::Text, s(TEXT), None).0 + s(44.0);
    let [(_, pause), (_, stop), (_, discard)] = panel_buttons(false);
    [s(88.0), button(pause).max(button(t("rec_resume"))), button(stop), button(discard)]
}

impl Controls {
    pub fn show(region: Rect, monitor: MonitorInfo, watch: Watch) -> Result<Controls> {
        let s = |v: f32| (v * monitor.scale).round();
        let w = panel_widths(monitor.scale).iter().sum::<f32>() + 3.0 * s(4.0) + 2.0 * s(6.0);
        let h = s(44.0);
        let (x, y) = toolbar_position(region, (w as i32, h as i32), monitor.rect);
        let place = Rect { x, y, w: w as i32, h: h as i32 };
        let panel = Window::create(Kind::Floating, "FastScreen", place, monitor.scale, Box::new(Panel { watch }))?;
        panel.set_timer(200);
        Ok(Controls { _frame: Frame::show(region, monitor).ok(), panel })
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.panel.destroy();
    }
}

impl View for Panel {
    fn build(&mut self, ui: &mut Ui) {
        let p = ui.palette;
        let paused = self.watch.is_paused();
        let widths = panel_widths(ui.scale);
        let (pad, gap) = (ui.s(6.0), ui.s(4.0));
        let row = R::new(pad, pad, 0.0, ui.area.h - 2.0 * pad);
        if let Some(c) = ui.canvas {
            c.fill(ui.area, p.background, 1.0);
            let dot = ui.s(10.0);
            let y = ((ui.area.h - dot) / 2.0).round();
            c.fill_round(R::new(row.x + ui.s(8.0), y, dot, dot), dot / 2.0, if paused { p.muted } else { p.danger });
            let time = R { x: row.x + ui.s(26.0), w: widths[0] - ui.s(26.0), ..row };
            c.text(time, &format_time(self.watch.elapsed()), Font::Bold, ui.s(14.0), Align::Left, p.text);
        }
        let mut x = row.x + widths[0] + gap;
        for (i, (icon, label)) in panel_buttons(paused).into_iter().enumerate() {
            let r = R { x, w: widths[i + 1], ..row };
            x += r.w + gap;
            let tint = if i == 1 { p.danger } else { p.text };
            if ui.icon_button(r, Some((icon, tint)), label, ButtonKind::Flat) {
                match i {
                    0 => self.watch.toggle_pause(),
                    1 => post(Msg::Input(state::Input::StopClicked)),
                    _ => post(Msg::AskDiscard),
                }
            }
        }
        if ui.input.pressed && !ui.over_control {
            ui.drag_window = true;
        }
    }

    // Alt+F4 must not lose the only visible way to stop.
    fn closed(&mut self) {
        post(Msg::Input(state::Input::StopClicked));
    }
}

struct Countdown {
    left: u32,
}

/// Counts down in the middle of the area. A click cancels it.
pub fn countdown(region: Rect, monitor: MonitorInfo, seconds: u32) -> Result<Window> {
    let side = (110.0 * monitor.scale) as i32;
    let place = Rect { x: region.x + (region.w - side) / 2, y: region.y + (region.h - side) / 2, w: side, h: side };
    let w = Window::create(Kind::Floating, "FastScreen", place, monitor.scale, Box::new(Countdown { left: seconds }))?;
    w.set_timer(1000);
    Ok(w)
}

impl View for Countdown {
    fn build(&mut self, ui: &mut Ui) {
        if ui.input.timer {
            self.left = self.left.saturating_sub(1);
            if self.left == 0 {
                post(Msg::Input(state::Input::CountdownDone));
            }
        }
        if ui.input.pressed || ui.take_key(VK_ESCAPE, 0) {
            post(Msg::Input(state::Input::Cancel));
        }
        if let Some(c) = ui.canvas {
            c.fill(ui.area, ui.palette.background, 1.0);
            c.text(ui.area, &self.left.max(1).to_string(), Font::Bold, ui.s(56.0), Align::Center, ui.palette.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_shows_hours_only_when_needed() {
        for (s, text) in [(0, "00:00"), (42, "00:42"), (600, "10:00"), (3661, "1:01:01")] {
            assert_eq!(format_time(Duration::from_secs(s)), text);
        }
    }
}
