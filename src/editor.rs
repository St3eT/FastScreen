//! The window where a finished video is trimmed and saved as a video or a GIF.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::clip::{Export, Format, Info, Preview};
use crate::controls::format_time;
use crate::geometry::{MonitorInfo, Rect};
use crate::gif;
use crate::i18n::{t, tf};
use crate::log::log;
use crate::naming::free_path;
use crate::platform::{self, system};
use crate::screenshot::Image;
use crate::timeline::SECOND;
use crate::ui::canvas::{Align, Bitmap, Font, R};
use crate::ui::icons::Icon;
use crate::ui::widgets::{ButtonKind, Pointer, TEXT, Ui, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SPACE};
use crate::ui::window::{Kind, View, Window};

const WIDTH: f32 = 760.0;
const PICTURE: f32 = 428.0;
const BELOW: f32 = 124.0;
const PAD: f32 = 16.0;
const SHORTEST: i64 = SECOND / 5;

thread_local! {
    static SAVING: Cell<bool> = const { Cell::new(false) };
}

/// Whether closing the window would lose work.
pub fn is_saving() -> bool {
    SAVING.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    Start,
    End,
    Head,
}

/// The chosen part and the time shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    length: i64,
    start: i64,
    end: i64,
    head: i64,
}

impl Part {
    fn new(length: i64) -> Self {
        Self { length, start: 0, end: length, head: 0 }
    }

    fn drag(&mut self, what: Grab, to: i64) {
        let shortest = SHORTEST.min(self.length);
        self.head = match what {
            Grab::Start => {
                self.start = to.clamp(0, self.end - shortest);
                self.start
            }
            Grab::End => {
                self.end = to.clamp(self.start + shortest, self.length);
                self.end
            }
            Grab::Head => to.clamp(self.start, self.end),
        };
    }
}

/// What the mouse at `x` takes hold of. The ends lie outside the chosen part.
fn grab(x: f32, start: f32, end: f32) -> Grab {
    if x < start {
        Grab::Start
    } else if x >= end {
        Grab::End
    } else {
        Grab::Head
    }
}

struct Editor {
    path: PathBuf,
    preview: Preview,
    part: Option<Part>,
    info: Option<Info>,
    failed: bool,
    grab: Option<Grab>,
    /// Since when and from where it plays.
    playing: Option<(Instant, i64)>,
    asked: i64,
    picture: Option<Image>,
    bitmap: Option<Bitmap>,
    export: Option<Export>,
}

pub fn open(path: PathBuf, monitor: MonitorInfo) -> platform::Result<Window> {
    let m = monitor.rect;
    // Smaller on a small monitor, with room for the title.
    let scale = |v: f32| (v * monitor.scale).round();
    let w = scale(WIDTH).min(m.w as f32 * 0.95);
    let picture = scale(PICTURE).min(m.h as f32 * 0.85 - scale(BELOW));
    let h = picture + scale(BELOW);
    let place = Rect { x: m.x + (m.w - w as i32) / 2, y: m.y + (m.h - h as i32) / 2, w: w as i32, h: h as i32 };
    let preview = Preview::open(path.clone(), (w as u32, picture as u32)).map_err(failure)?;
    SAVING.set(false);
    let view = Editor {
        path,
        preview,
        part: None,
        info: None,
        failed: false,
        grab: None,
        playing: None,
        asked: 0,
        picture: None,
        bitmap: None,
        export: None,
    };
    let window = Window::create(Kind::Dialog, t("edit_title"), place, monitor.scale, Box::new(view))?;
    window.set_timer(15);
    Ok(window)
}

#[cfg(windows)]
fn failure(e: std::io::Error) -> platform::Error {
    e.into()
}

#[cfg(not(windows))]
fn failure(e: std::io::Error) -> platform::Error {
    e
}

fn time(v: i64) -> String {
    let tenths = v.max(0) * 10 / SECOND;
    format!("{}.{}", format_time(Duration::from_secs(tenths as u64 / 10)), tenths % 10)
}

impl Editor {
    fn tick(&mut self) {
        if self.info.is_none() && !self.failed {
            match self.preview.info() {
                Some(Ok(info)) => {
                    self.info = Some(info);
                    self.part = Some(Part::new(info.length));
                }
                Some(Err(())) => self.failed = true,
                None => {}
            }
        }
        if let Some(p) = self.preview.take() {
            self.picture = Some(p);
            self.bitmap = None;
        }
        if self.export.as_ref().is_some_and(Export::is_finished) {
            self.export = None;
            SAVING.set(false);
        }
        let (Some(info), Some(part)) = (self.info, &mut self.part) else { return };
        if let Some((since, from)) = self.playing {
            part.head = (from + since.elapsed().as_nanos() as i64 / 100).min(part.end);
            if part.head == part.end {
                self.playing = None;
            }
        }
        // The last moment has no picture of its own.
        let at = part.head.min(info.length - info.frame).max(0);
        if at != self.asked {
            self.asked = at;
            self.preview.ask(at);
        }
    }

    fn play(&mut self) {
        let Some(part) = &mut self.part else { return };
        if self.playing.take().is_none() {
            if part.head >= part.end {
                part.head = part.start;
            }
            self.playing = Some((Instant::now(), part.head));
        }
    }

    fn save(&mut self, format: Format) {
        let Some(part) = self.part.filter(|_| self.export.is_none()) else { return };
        self.playing = None;
        let to = free_path(self.path.parent().unwrap_or(Path::new("")), system::local_time(), if format == Format::Gif { "gif" } else { "mp4" });
        match Export::start(self.path.clone(), to, (part.start, part.end), format) {
            Ok(e) => {
                self.export = Some(e);
                SAVING.set(true);
            }
            Err(e) => log(&format!("video not saved: {e}")),
        }
    }

    fn track(&mut self, ui: &mut Ui, r: R) {
        let Some(part) = &mut self.part else { return };
        let end_width = ui.s(10.0);
        let inside = R { x: r.x + end_width, w: r.w - 2.0 * end_width, ..r };
        let to_x = |v: i64| inside.x + inside.w * (v as f64 / part.length.max(1) as f64) as f32;
        let (start, end, head) = (to_x(part.start), to_x(part.end), to_x(part.head));
        let mouse = ui.input.mouse;
        let over = r.inset(-ui.s(4.0)).contains(mouse);
        if self.export.is_none() {
            if over && ui.input.pressed {
                self.grab = Some(grab(mouse.0, start, end));
                self.playing = None;
            }
            if let Some(g) = self.grab {
                let v = f64::from((mouse.0 - inside.x) / inside.w) * part.length as f64;
                part.drag(g, v as i64);
            }
            if over || self.grab.is_some() {
                let what = self.grab.unwrap_or(grab(mouse.0, start, end));
                ui.pointer = if what == Grab::Head { Pointer::Hand } else { Pointer::SizeWE };
            }
        }
        if ui.input.released {
            self.grab = None;
        }
        if let Some(c) = ui.canvas {
            let p = ui.palette;
            c.fill_round(r, ui.s(4.0), p.surface);
            c.fill(R::new(start, r.y, end - start, r.h), p.hover, 1.0);
            let line = ui.s(2.0);
            c.fill(R::new(start, r.y, end - start, line), p.accent, 1.0);
            c.fill(R::new(start, r.bottom() - line, end - start, line), p.accent, 1.0);
            for x in [start - end_width, end] {
                c.fill_round(R::new(x, r.y, end_width, r.h), ui.s(3.0), p.accent);
                c.fill(R::new((x + (end_width - line) / 2.0).round(), r.y + r.h * 0.3, line, r.h * 0.4), p.on_accent, 1.0);
            }
            c.fill(R::new((head - line / 2.0).round(), r.y - ui.s(4.0), line, r.h + ui.s(8.0)), p.text, 1.0);
        }
    }
}

impl View for Editor {
    fn build(&mut self, ui: &mut Ui) {
        if ui.canvas.is_none() {
            self.tick();
        }
        let p = ui.palette;
        let pad = ui.s(PAD);
        let top = R { h: ui.area.h - ui.s(BELOW), ..ui.area };
        if let Some(c) = ui.canvas {
            c.fill(ui.area, p.background, 1.0);
            c.fill(top, 0x000000, 1.0);
            if let Some(i) = &self.picture {
                if self.bitmap.is_none() {
                    self.bitmap = c.bitmap(i.w, i.h, &i.bgra).ok();
                }
                if let Some(b) = &self.bitmap {
                    let (w, h) = (i.w as f32, i.h as f32);
                    c.image(b, R::new(top.x + ((top.w - w) / 2.0).round(), top.y + ((top.h - h) / 2.0).round(), w, h));
                }
            }
            if self.failed {
                c.text(top, t("edit_failed"), Font::Text, ui.s(TEXT), Align::Center, 0xFFFFFF);
            }
        }
        if ui.take_key(VK_ESCAPE, 0) {
            ui.close = true;
        }
        let Some(part) = self.part else { return };
        self.track(ui, R::new(pad, top.bottom() + ui.s(16.0), ui.area.w - 2.0 * pad, ui.s(36.0)));

        let h = ui.s(32.0);
        let y = ui.area.h - pad - h;
        if let Some(e) = &self.export {
            let percent = (e.progress.part() * 100.0) as u32;
            ui.text(R::new(pad, y, ui.area.w / 2.0, h), &tf("edit_saving", &[("percent", &percent.to_string())]), Font::Text, Align::Left, p.text);
            let label = t("cancel");
            let w = ui.button_width(false, label).max(ui.s(90.0));
            if ui.button(R::new(ui.area.w - pad - w, y, w, h), label, ButtonKind::Normal) {
                self.export = None;
                SAVING.set(false);
            }
            return;
        }
        let icon = if self.playing.is_some() { Icon::Pause } else { Icon::Play };
        if ui.icon_button(R::new(pad, y, h, h), Some((icon, p.text)), "", ButtonKind::Normal) || ui.take_key(VK_SPACE, 0) {
            self.play();
        }
        let times = format!("{}  /  {}", time(part.head - part.start), time(part.end - part.start));
        ui.text(R::new(pad + h + ui.s(12.0), y, ui.s(180.0), h), &times, Font::Text, Align::Left, p.text);

        let long = part.end - part.start > gif::LONGEST;
        let mut x = ui.area.w - pad;
        for (format, label, kind) in [
            (Format::Video, t("edit_video"), ButtonKind::Primary),
            (Format::Gif, t("edit_gif"), if long { ButtonKind::Disabled } else { ButtonKind::Normal }),
        ] {
            let w = ui.button_width(false, label).max(ui.s(90.0));
            x -= w;
            let r = R::new(x, y, w, h);
            if ui.button(r, label, kind) {
                self.save(format);
            }
            x -= ui.s(8.0);
        }
        if long {
            let from = pad + h + ui.s(200.0);
            ui.text(R::new(from, y, x - from, h), t("edit_gif_long"), Font::Text, Align::Right, p.muted);
        }
        if let (Some(info), Some(part)) = (self.info, &mut self.part) {
            for (key, step) in [(VK_LEFT, -info.frame), (VK_RIGHT, info.frame)] {
                if ui.take_key(key, 0) {
                    self.playing = None;
                    part.drag(Grab::Head, part.head + step);
                }
            }
        }
    }

    fn device_lost(&mut self) {
        self.bitmap = None;
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        SAVING.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_never_cross_and_show_their_picture() {
        let mut p = Part::new(10 * SECOND);
        p.drag(Grab::Start, 4 * SECOND);
        assert_eq!((p.start, p.head), (4 * SECOND, 4 * SECOND));
        p.drag(Grab::End, SECOND);
        assert_eq!((p.end, p.head), (4 * SECOND + SHORTEST, 4 * SECOND + SHORTEST));
        p.drag(Grab::End, 99 * SECOND);
        assert_eq!(p.end, 10 * SECOND);
        p.drag(Grab::Head, 0);
        assert_eq!(p.head, 4 * SECOND);
        let mut short = Part::new(SECOND / 10);
        short.drag(Grab::Start, SECOND);
        short.drag(Grab::End, 0);
        assert_eq!((short.start, short.end), (0, SECOND / 10));
    }

    #[test]
    fn mouse_takes_the_nearest_thing() {
        for (x, what) in [(5.0, Grab::Start), (95.0, Grab::Start), (101.0, Grab::Head), (199.0, Grab::Head), (200.0, Grab::End), (260.0, Grab::End)] {
            assert_eq!(grab(x, 100.0, 200.0), what, "{x}");
        }
    }

    #[test]
    fn time_has_tenths() {
        assert_eq!(time(0), "00:00.0");
        assert_eq!(time(61 * SECOND + SECOND / 2), "01:01.5");
    }
}

#[cfg(all(test, any(not(windows), feature = "software")))]
mod pictures {
    use super::*;
    use crate::render::window_picture;
    use crate::settings::ThemeChoice;

    #[test]
    fn trimming() {
        let length = 95 * SECOND;
        let mut part = Part::new(length);
        part.drag(Grab::Start, 12 * SECOND);
        part.drag(Grab::End, 80 * SECOND);
        part.drag(Grab::Head, 30 * SECOND);
        let bgra = (0..640 * 360u32).flat_map(|i| [(i % 640 / 4) as u8, (i / 640 / 2) as u8, 90, 255]).collect();
        let mut view = Editor {
            path: PathBuf::new(),
            preview: Preview::open(PathBuf::from("missing.mp4"), (1, 1)).unwrap(),
            part: Some(part),
            info: Some(Info { size: (640, 360), length, frame: SECOND / 30 }),
            failed: false,
            grab: None,
            playing: None,
            asked: 0,
            picture: Some(Image { w: 640, h: 360, bgra }),
            bitmap: None,
            export: None,
        };
        window_picture("editor", &mut view, (WIDTH as u32, (PICTURE + BELOW) as u32), 1.0, ThemeChoice::Dark);
    }
}
