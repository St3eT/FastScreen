//! The Settings window.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use crate::app::{Msg, post};
use crate::controls::options_panel;
use crate::geometry::{MonitorInfo, Rect};
use crate::hotkey;
use crate::i18n::{Lang, t, tf};
use crate::platform::{self, system};
use crate::recorder::microphones;
use crate::settings::{ImageFormat, Settings, ThemeChoice};
use crate::ui::canvas::{Align, Font, R};
use crate::ui::widgets::{ButtonKind, ROW, Ui, VK_ESCAPE, VK_RETURN};
use crate::tray::Command;
use crate::ui::window::{Kind, View, Window};
use crate::update::{self, Look, Shown};

const SIZE: (f32, f32) = (560.0, 400.0);

/// Values being edited. Nothing is used until OK.
pub struct Draft {
    pub settings: Settings,
    pub autostart: bool,
    /// Values when the window opened, to tell what was changed in it.
    pub opened_with: Settings,
    pub autostart_before: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Folder {
    Images,
    Videos,
}

struct SettingsView {
    draft: Rc<RefCell<Draft>>,
    original_hotkey: crate::settings::Hotkey,
    tab: usize,
    microphones: Vec<(String, String)>,
    hotkey_taken: bool,
    listening: bool,
    /// Kept up to date by the program.
    shown: Rc<RefCell<Shown>>,
}

pub fn open(settings: &Settings, autostart: bool, monitor: MonitorInfo, shown: Rc<RefCell<Shown>>) -> platform::Result<(Window, Rc<RefCell<Draft>>)> {
    let draft = Rc::new(RefCell::new(Draft { settings: settings.clone(), autostart, opened_with: settings.clone(), autostart_before: autostart }));
    let (w, h) = ((SIZE.0 * monitor.scale) as i32, (SIZE.1 * monitor.scale) as i32);
    let m = monitor.rect;
    let place = Rect { x: m.x + (m.w - w) / 2, y: m.y + (m.h - h) / 2, w, h };
    let view = SettingsView {
        draft: draft.clone(),
        original_hotkey: settings.hotkey,
        tab: 0,
        microphones: microphones(),
        hotkey_taken: false,
        listening: false,
        shown,
    };
    Ok((Window::create(Kind::Dialog, t("settings_title"), place, monitor.scale, Box::new(view))?, draft))
}

/// Label on the left, control on the right.
struct Rows {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    step: f32,
}

impl Rows {
    fn whole(&mut self) -> R {
        let r = R::new(self.x, self.y, self.w, self.h);
        self.y += self.step;
        r
    }

    fn pair(&mut self, ui: &Ui, label: &str) -> R {
        let r = self.whole();
        let split = (self.w * 0.36).round();
        ui.label(R { w: split - 6.0, ..r }, label);
        R { x: r.x + split, w: r.w - split, ..r }
    }
}

impl SettingsView {
    fn general(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let mut d = self.draft.borrow_mut();
        ui.checkbox(rows.whole(), t("menu_autostart"), &mut d.autostart);

        let mut names = vec![t("by_windows").to_owned()];
        names.extend(Lang::ALL.map(|l| l.native_name().to_owned()));
        let mut chosen = d.settings.language.as_deref().and_then(|c| Lang::ALL.iter().position(|l| l.code() == c)).map_or(0, |i| i + 1);
        if ui.dropdown(rows.pair(ui, t("menu_language")), &names, &mut chosen) {
            d.settings.language = (chosen > 0).then(|| Lang::ALL[chosen - 1].code().to_owned());
        }

        let themes = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];
        let mut chosen = d.settings.theme as usize;
        let names = [t("by_windows"), t("theme_light"), t("theme_dark")].map(str::to_owned);
        ui.dropdown(rows.pair(ui, t("menu_theme")), &names, &mut chosen);
        d.settings.theme = themes[chosen];

        let images = d.settings.image_dir.clone().unwrap_or_else(system::default_image_dir);
        folder_row(ui, rows, t("image_dir"), &images, Folder::Images);
        let videos = d.settings.video_dir.clone().unwrap_or_else(system::default_video_dir);
        folder_row(ui, rows, t("video_dir"), &videos, Folder::Videos);
    }

    fn updates(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let r = rows.pair(ui, t("version"));
        ui.label(r, env!("CARGO_PKG_VERSION"));
        let r = rows.pair(ui, t("last_check"));
        let when = self.shown.borrow().checked.as_deref().and_then(|c| update::readable(c, t("date")));
        ui.label(r, when.as_deref().unwrap_or(t("never")));
        ui.checkbox(rows.whole(), t("updates_on"), &mut self.draft.borrow_mut().settings.updates);

        let look = self.shown.borrow().look.clone();
        let r = rows.whole();
        let w = ui.button_width(false, t("check_now"));
        let kind = if look == Look::Running { ButtonKind::Disabled } else { ButtonKind::Normal };
        if ui.button(R { w, ..r }, t("check_now"), kind) {
            post(Msg::CheckUpdateNow);
        }
        let (text, color) = match &look {
            Look::NotYet => (String::new(), ui.palette.text),
            Look::Running => (t("checking").to_owned(), ui.palette.muted),
            Look::Newest => (t("newest").to_owned(), ui.palette.text),
            Look::Found(version) => (tf("update_title", &[("version", version)]), ui.palette.accent),
            Look::Failed => (t("check_failed").to_owned(), ui.palette.danger),
        };
        let gap = ui.s(12.0);
        ui.text(R { x: r.x + w + gap, w: r.w - w - gap, ..r }, &text, Font::Text, Align::Left, color);
        if let Look::Found(version) = &look {
            let label = tf("menu_update", &[("version", version)]);
            let w = ui.button_width(false, &label);
            if ui.button(R { w, ..rows.whole() }, &label, ButtonKind::Primary) {
                post(Msg::Command(Command::Update));
            }
        }
    }

    fn hotkeys(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let mut d = self.draft.borrow_mut();
        if ui.hotkey_field(rows.pair(ui, t("hotkey")), &mut d.settings.hotkey) {
            self.hotkey_taken = d.settings.hotkey != self.original_hotkey && !hotkey::is_free(d.settings.hotkey);
        }
        if self.hotkey_taken {
            ui.text(rows.whole(), t("hotkey_taken"), Font::Text, Align::Left, ui.palette.danger);
        }
    }

    fn formats(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let mut d = self.draft.borrow_mut();
        let mut chosen = d.settings.image_format as usize;
        ui.dropdown(rows.pair(ui, t("image_format")), &["PNG".to_owned(), "JPEG".to_owned()], &mut chosen);
        d.settings.image_format = [ImageFormat::Png, ImageFormat::Jpeg][chosen];

        let jpeg = chosen == 1;
        let r = rows.pair(ui, t("jpeg_quality"));
        let number = ui.s(44.0);
        let mut q = i32::from(d.settings.jpeg_quality);
        let inset = ui.s(8.0);
        ui.slider(R { x: r.x + inset, w: r.w - number - 2.0 * inset, ..r }, &mut q, 1, 100, jpeg);
        d.settings.jpeg_quality = q as u8;
        let color = if jpeg { ui.palette.text } else { ui.palette.muted };
        ui.text(R { x: r.right() - number, w: number, ..r }, &q.to_string(), Font::Text, Align::Right, color);
    }
}

fn folder_row(ui: &mut Ui, rows: &mut Rows, label: &str, path: &Path, which: Folder) {
    let r = rows.pair(ui, label);
    let w = ui.button_width(false, t("browse"));
    ui.value_box(R { w: r.w - w - ui.s(8.0), ..r }, &path.to_string_lossy());
    if ui.button(R { x: r.right() - w, w, ..r }, t("browse"), ButtonKind::Normal) {
        post(Msg::Browse(which));
    }
}

impl View for SettingsView {
    fn build(&mut self, ui: &mut Ui) {
        let pad = ui.s(20.0);
        if let Some(c) = ui.canvas {
            c.fill(ui.area, ui.palette.background, 1.0);
            c.fill(R::new(0.0, ui.s(43.0), ui.area.w, ui.s(1.0)), ui.palette.border, 1.0);
        }
        let labels = [t("tab_general"), t("tab_hotkeys"), t("tab_formats"), t("tab_video"), t("tab_updates")];
        ui.tabs(R::new(ui.s(10.0), ui.s(4.0), ui.area.w, ui.s(40.0)), &labels, &mut self.tab);

        let mut rows = Rows { x: pad, y: ui.s(62.0), w: ui.area.w - 2.0 * pad, h: ui.s(ROW), step: ui.s(ROW + 10.0) };
        match self.tab {
            0 => self.general(ui, &mut rows),
            1 => self.hotkeys(ui, &mut rows),
            2 => self.formats(ui, &mut rows),
            4 => self.updates(ui, &mut rows),
            _ => {
                let r = R::new(rows.x, rows.y, rows.w, 0.0);
                options_panel(ui, r, &mut self.draft.borrow_mut().settings.record, &self.microphones, None);
            }
        }

        // The global shortcut would swallow the keys the field waits for.
        let listening = self.tab == 1 && ui.is_listening();
        if listening != self.listening {
            self.listening = listening;
            post(Msg::HotkeyListening(listening));
        }

        let h = ui.s(32.0);
        let y = ui.area.h - pad - h;
        let cancel = ui.button_width(false, t("cancel")).max(ui.s(100.0));
        let ok = ui.button_width(false, t("ok")).max(ui.s(100.0));
        let x = ui.area.w - pad - cancel;
        let kind = if self.hotkey_taken { ButtonKind::Disabled } else { ButtonKind::Primary };
        let accept = ui.button(R::new(x - ui.s(8.0) - ok, y, ok, h), t("ok"), kind);
        let dismiss = ui.button(R::new(x, y, cancel, h), t("cancel"), ButtonKind::Normal);
        if accept || (!self.hotkey_taken && ui.take_key(VK_RETURN, 0)) {
            post(Msg::SettingsAccepted);
            ui.close = true;
        } else if dismiss || ui.take_key(VK_ESCAPE, 0) {
            ui.close = true;
        }
    }

    fn closed(&mut self) {
        post(Msg::SettingsClosed);
    }
}

#[cfg(all(test, any(not(windows), feature = "software")))]
mod pictures {
    use super::*;
    use crate::render::window_picture;
    use crate::settings::ThemeChoice;

    #[test]
    fn settings() {
        let s = Settings::default();
        let draft = Draft { settings: s.clone(), autostart: true, opened_with: s.clone(), autostart_before: true };
        let mut view = SettingsView {
            draft: Rc::new(RefCell::new(draft)),
            original_hotkey: s.hotkey,
            tab: 0,
            microphones: Vec::new(),
            hotkey_taken: false,
            listening: false,
            shown: Rc::new(RefCell::new(Shown { look: Look::Found("9.9.9".into()), checked: Some("2026-12-23 15:04".into()) })),
        };
        window_picture("settings-dark", &mut view, (560, 400), 1.0, ThemeChoice::Dark);
        view.tab = 3;
        window_picture("settings-video-light", &mut view, (560, 400), 1.5, ThemeChoice::Light);
        view.tab = 4;
        window_picture("settings-updates", &mut view, (560, 400), 1.0, ThemeChoice::Dark);
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::canvas::{Font, measure};

    #[test]
    fn tabs_fit_into_the_window_in_every_language() {
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/locales")).unwrap() {
            let path = entry.unwrap().path();
            let texts: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
            let width = |key: &str| measure(texts[key].as_str().unwrap(), Font::Bold, crate::ui::widgets::TEXT, None).0 + 24.0;
            let all: f32 = ["tab_general", "tab_hotkeys", "tab_formats", "tab_video", "tab_updates"].map(width).iter().sum();
            assert!(all <= super::SIZE.0 - 20.0, "{}: {all}", path.display());
        }
    }
}
