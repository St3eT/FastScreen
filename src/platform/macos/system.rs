//! Monitors, folders, pictures of the screen and settings of the system.
//!
//! macOS places windows in points, of which a sharp monitor has fewer than
//! pixels. The program counts in pixels, so every monitor starts at its point
//! times the largest scale. That way monitors never overlap.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use objc2_app_kit::{NSScreenSaverWindowLevel, NSStatusWindowLevel, NSView, NSWindowCollectionBehavior};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGGetActiveDisplayList, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSLocale, NSUserDefaults, ns_string};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

use super::{Error, Result, home};
use crate::geometry::{MonitorInfo, Rect};
use crate::i18n::t;
use crate::screenshot::{Frozen, decode};
use crate::ui::window::Kind;

pub use super::unix::common::{local_time, now, trim_memory, wait_for_process, window_picture, windows};

struct Display {
    id: u32,
    /// In points.
    bounds: CGRect,
    scale: f64,
}

fn displays() -> Vec<Display> {
    let (mut ids, mut count) = ([0u32; 16], 0);
    unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    let read = |id: &u32| {
        let bounds = CGDisplayBounds(*id);
        let mode = CGDisplayCopyDisplayMode(*id);
        let pixels = CGDisplayMode::pixel_width(mode.as_deref()) as f64;
        Display { id: *id, bounds, scale: if pixels > 0.0 { pixels / bounds.size.width } else { 1.0 } }
    };
    ids[..count as usize].iter().map(read).collect()
}

fn info(d: &Display, largest: f64) -> MonitorInfo {
    let CGRect { origin, size } = d.bounds;
    MonitorInfo {
        handle: d.id as isize,
        rect: Rect {
            x: (origin.x * largest).round() as i32,
            y: (origin.y * largest).round() as i32,
            w: (size.width * d.scale).round() as i32,
            h: (size.height * d.scale).round() as i32,
        },
        scale: d.scale as f32,
    }
}

fn all() -> Vec<(Display, MonitorInfo)> {
    let displays = displays();
    let largest = displays.iter().map(|d| d.scale).fold(1.0, f64::max);
    displays.into_iter().map(|d| (info(&d, largest), d)).map(|(i, d)| (d, i)).collect()
}

pub fn set_dpi_awareness() {}

pub fn monitors() -> Vec<MonitorInfo> {
    all().into_iter().map(|(_, i)| i).collect()
}

/// The monitor with the mouse.
pub fn active_monitor() -> MonitorInfo {
    let mouse = CGEvent::location(CGEvent::new(None).as_deref());
    let inside = |r: &CGRect| mouse.x >= r.origin.x && mouse.x < r.origin.x + r.size.width && mouse.y >= r.origin.y && mouse.y < r.origin.y + r.size.height;
    let all = all();
    let found = all.iter().find(|(d, _)| inside(&d.bounds)).or(all.first());
    found.map_or(MonitorInfo { handle: 0, rect: Rect { x: 0, y: 0, w: 1280, h: 720 }, scale: 1.0 }, |(_, i)| *i)
}

/// Where a window goes, in points.
pub(super) fn place(r: Rect) -> (LogicalPosition<f64>, LogicalSize<f64>) {
    let all = all();
    let found = all.iter().find(|(_, i)| i.rect.contains((r.x + r.w / 2, r.y + r.h / 2))).or(all.first());
    let (start, monitor, scale) = found.map_or((CGPoint { x: 0.0, y: 0.0 }, Rect::default(), 1.0), |(d, i)| (d.bounds.origin, i.rect, d.scale));
    let position = LogicalPosition::new(start.x + f64::from(r.x - monitor.x) / scale, start.y + f64::from(r.y - monitor.y) / scale);
    (position, LogicalSize::new(f64::from(r.w) / scale, f64::from(r.h) / scale))
}

/// The part of the monitor for ScreenCaptureKit, in points from its corner.
pub(super) fn part(monitor: isize, region: Rect) -> Option<CGRect> {
    let (d, i) = all().into_iter().find(|(_, i)| i.handle == monitor)?;
    let points = |v: i32| f64::from(v) / d.scale;
    let mut r = CGRect::default();
    r.origin.x = points(region.x - i.rect.x);
    r.origin.y = points(region.y - i.rect.y);
    r.size.width = points(region.w);
    r.size.height = points(region.h);
    Some(r)
}

/// Lifts the window over the menu bar and other programs, on every desktop.
pub(super) fn raise(window: &Window, kind: Kind) {
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let Some(window) = view.window() else { return };
    if kind != Kind::Dialog {
        window.setLevel(if kind == Kind::Overlay { NSScreenSaverWindowLevel } else { NSStatusWindowLevel });
        window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
        window.setHasShadow(false);
    }
}

pub fn default_image_dir() -> PathBuf {
    home().join("Pictures/FastScreen")
}

pub fn default_video_dir() -> PathBuf {
    home().join("Movies/FastScreen")
}

pub fn settings_file() -> PathBuf {
    home().join("Library/Application Support/FastScreen/settings.toml")
}

pub fn log_file() -> PathBuf {
    home().join("Library/Logs/FastScreen.log")
}

/// Such as `cs-CZ`.
pub fn ui_locale() -> String {
    NSLocale::preferredLanguages().firstObject().map(|l| l.to_string()).unwrap_or_default()
}

pub fn is_dark() -> bool {
    NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle")).is_some_and(|s| s.to_string() == "Dark")
}

/// Takes a picture of the monitor with the mouse. The first time, macOS asks
/// for permission; it holds only after the program starts again.
pub fn grab() -> Result<Frozen> {
    if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
        return Err(Error::other(t("capture_failed_text_macos")));
    }
    let monitor = active_monitor();
    let number = displays().iter().position(|d| d.id as isize == monitor.handle).unwrap_or(0) + 1;
    let file = std::env::temp_dir().join(format!("fastscreen-{}.png", std::process::id()));
    let status = Command::new("/usr/sbin/screencapture").args(["-x", "-t", "png", &format!("-D{number}")]).arg(&file).status()?;
    let png = fs::read(&file);
    let _ = fs::remove_file(&file);
    if !status.success() {
        return Err(Error::other(t("capture_failed_text_macos")));
    }
    let image = decode(&png?)?;
    let Rect { x, y, w, h } = monitor.rect;
    if (image.w as i32, image.h as i32) != (w, h) {
        return Err(Error::other(format!("the picture is {} × {}, not {w} × {h}", image.w, image.h)));
    }
    Ok(Frozen { origin: (x, y), w, h, bgra: image.bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_of_different_sharpness_do_not_overlap() {
        let mut left = Display { id: 1, bounds: CGRect::default(), scale: 2.0 };
        left.bounds.size.width = 1440.0;
        left.bounds.size.height = 900.0;
        let mut right = Display { id: 2, bounds: CGRect::default(), scale: 1.0 };
        right.bounds.origin.x = 1440.0;
        right.bounds.size.width = 1920.0;
        right.bounds.size.height = 1080.0;
        let (a, b) = (info(&left, 2.0).rect, info(&right, 2.0).rect);
        assert_eq!((a.right(), b.x, b.w), (2880, 2880, 1920));
    }
}
