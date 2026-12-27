//! Video options, the countdown and the panel shown while recording.

use std::time::Duration;

use crate::app::{Msg, post};
use crate::geometry::{MonitorInfo, Rect, toolbar_position, video_size};
use crate::i18n::{t, tf};
use crate::platform::{Result, camera, clip, presses};
use crate::platform::frame::Frame;
use crate::recorder::{MAX_VIDEO, Watch, microphones};
use crate::settings::{Quality, RecordOptions};
use crate::state;
use crate::ui::canvas::{Align, Font, R, measure};
use crate::ui::icons::Icon;
use crate::ui::widgets::{ButtonKind, ROW, TEXT, Ui, VK_ESCAPE};
use crate::ui::window::{Kind, View, Window};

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

/// Chosen for one recording only, so it is missing in the Settings window.
fn offers_presses(region: Option<(i32, i32)>) -> bool {
    presses::AVAILABLE && region.is_some()
}

pub fn options_height(ui: &Ui, region: Option<(i32, i32)>) -> f32 {
    let rows = 6 + [camera::AVAILABLE, offers_presses(region), clip::AVAILABLE, scaled(region).is_some()].into_iter().filter(|shown| *shown).count();
    let rows = rows as f32;
    ui.s(28.0) + rows * ui.s(ROW) + (rows - 1.0) * ui.s(GAP)
}

/// What can be chosen for a video, as (id, name).
#[derive(Default)]
pub struct Devices {
    microphones: Vec<(String, String)>,
    cameras: Vec<(String, String)>,
}

impl Devices {
    pub fn connected() -> Devices {
        Devices { microphones: microphones(), cameras: camera::cameras() }
    }
}

/// A list with "Off" first. A chosen device that is not connected stays in it.
fn device(ui: &mut Ui, r: R, connected: &[(String, String)], (off, missing): (&str, &str), chosen: &mut Option<String>) {
    let mut ids: Vec<Option<&str>> = vec![None];
    let mut names = vec![off.to_owned()];
    for (id, name) in connected {
        ids.push(Some(id));
        names.push(name.clone());
    }
    let before = chosen.clone();
    if let Some(id) = &before
        && !ids.contains(&Some(id))
    {
        ids.push(Some(id));
        names.push(missing.to_owned());
    }
    let mut at = ids.iter().position(|id| *id == before.as_deref()).unwrap_or(0);
    if ui.dropdown(r, &names, &mut at) {
        *chosen = ids[at].map(str::to_owned);
    }
}

/// The video options. `region` adds a note when the video will be scaled down.
pub fn options_panel(ui: &mut Ui, r: R, o: &mut RecordOptions, devices: &Devices, region: Option<(i32, i32)>) -> bool {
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
    device(ui, field(3.0), &devices.microphones, (t("video_mic_off"), t("mic_lost")), &mut o.microphone);
    let mut last = 4.0;
    if camera::AVAILABLE {
        ui.label(name(last), t("video_camera"));
        device(ui, field(last), &devices.cameras, (t("video_camera_off"), t("camera_lost")), &mut o.camera);
        last += 1.0;
    }

    ui.checkbox(line(last), t("video_sound"), &mut o.system_audio);
    ui.checkbox(line(last + 1.0), t("video_cursor"), &mut o.cursor);
    last += 2.0;
    if offers_presses(region) {
        ui.checkbox(line(last), t("video_presses"), &mut o.presses);
        last += 1.0;
    }
    if clip::AVAILABLE {
        ui.checkbox(line(last), t("video_edit"), &mut o.edit);
        last += 1.0;
    }
    if let Some((w, h)) = scaled(region) {
        let text = tf("video_scaled", &[("w", &w.to_string()), ("h", &h.to_string())]);
        ui.text(line(last), &text, Font::Text, Align::Left, ui.palette.muted);
    }
    *o != before
}

/// Red frame around the recorded area, outside it where there is room, so it covers nothing.
fn frame(region: Rect, monitor: MonitorInfo) -> Result<Frame> {
    let line = (2.0 * monitor.scale).round() as i32;
    let (l, t) = ((region.x - line).max(monitor.rect.x), (region.y - line).max(monitor.rect.y));
    let (r, b) = ((region.right() + line).min(monitor.rect.right()), (region.bottom() + line).min(monitor.rect.bottom()));
    Frame::show(Rect { x: l, y: t, w: r - l, h: b - t }, line)
}

/// Frame and panel shown while recording. They disappear when dropped.
pub struct Controls {
    frame: Option<Frame>,
    panel: Window,
    region: Rect,
    monitor: MonitorInfo,
}

struct Panel {
    watch: Watch,
}

fn panel_buttons(paused: bool) -> [(Icon, &'static str); 3] {
    let first = if paused { (Icon::Play, t("rec_resume")) } else { (Icon::Pause, t("rec_pause")) };
    [first, (Icon::Stop, t("rec_stop")), (Icon::Delete, t("rec_discard"))]
}

/// Widths of the time and the buttons. The first button fits both of its texts.
fn panel_widths(scale: f32) -> [f32; 4] {
    let s = |v: f32| (v * scale).round();
    let button = |label: &str| measure(label, Font::Text, s(TEXT), None).0 + s(44.0);
    let [(_, pause), (_, stop), (_, discard)] = panel_buttons(false);
    [s(88.0), button(pause).max(button(t("rec_resume"))), button(stop), button(discard)]
}

impl Controls {
    /// Shown before the recording starts, so that a click is answered at once.
    /// A recorded window has a border from the system instead of the frame.
    pub fn show(region: Rect, monitor: MonitorInfo, watch: Watch, framed: bool) -> Result<Controls> {
        let s = |v: f32| (v * monitor.scale).round();
        let w = panel_widths(monitor.scale).iter().sum::<f32>() + 3.0 * s(4.0) + 2.0 * s(6.0);
        let h = s(44.0);
        let (x, y) = toolbar_position(region, (w as i32, h as i32), monitor.rect);
        let place = Rect { x, y, w: w as i32, h: h as i32 };
        let panel = Window::create(Kind::Floating, "FastScreen", place, monitor.scale, Box::new(Panel { watch }))?;
        panel.set_timer(200);
        let mut c = Controls { frame: None, panel, region, monitor };
        if framed {
            c.add_frame();
        }
        Ok(c)
    }

    pub fn add_frame(&mut self) {
        self.frame = frame(self.region, self.monitor).ok();
    }

    /// The recording has started.
    pub fn started(&self) {
        self.panel.invalidate();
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
        let (started, paused) = (self.watch.has_started(), self.watch.is_paused());
        let widths = panel_widths(ui.scale);
        let (pad, gap) = (ui.s(6.0), ui.s(4.0));
        let row = R::new(pad, pad, 0.0, ui.area.h - 2.0 * pad);
        if let Some(c) = ui.canvas {
            c.fill(ui.area, p.background, 1.0);
            let dot = ui.s(10.0);
            let y = ((ui.area.h - dot) / 2.0).round();
            c.fill_round(R::new(row.x + ui.s(8.0), y, dot, dot), dot / 2.0, if paused || !started { p.muted } else { p.danger });
            let time = R { x: row.x + ui.s(26.0), w: widths[0] - ui.s(26.0), ..row };
            c.text(time, &format_time(self.watch.elapsed()), Font::Bold, ui.s(14.0), Align::Left, p.text);
        }
        let mut x = row.x + widths[0] + gap;
        for (i, (icon, label)) in panel_buttons(paused).into_iter().enumerate() {
            let r = R { x, w: widths[i + 1], ..row };
            x += r.w + gap;
            let (tint, kind) = match (started, i) {
                (false, _) => (p.muted, ButtonKind::Disabled),
                (true, 1) => (p.danger, ButtonKind::Flat),
                (true, _) => (p.text, ButtonKind::Flat),
            };
            if ui.icon_button(r, Some((icon, tint)), label, kind) {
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
