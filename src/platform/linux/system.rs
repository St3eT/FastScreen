//! Monitors, folders, pictures of the screen and settings of the system.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Once, OnceLock};

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, InputFocus};
use x11rb::rust_connection::RustConnection;

use super::shell::send;
use super::{Error, Result, home, portal};
use crate::geometry::{MonitorInfo, Rect};
use crate::log::log;
use crate::platform::Event;
use crate::screenshot::{Frozen, Image, decode};

pub use super::unix::common::{local_time, now, trim_memory, wait_for_process, window_picture, windows};

struct Screen {
    x: RustConnection,
    root: u32,
    scale: f32,
}

fn screen() -> Result<&'static Screen> {
    static SCREEN: OnceLock<Option<Screen>> = OnceLock::new();
    let open = || {
        let (x, number) = x11rb::connect(None).ok()?;
        let root = x.setup().roots.get(number)?.root;
        let dpi = x11rb::resource_manager::new_from_default(&x).ok().and_then(|d| d.get_value::<f32>("Xft.dpi", "").ok().flatten());
        Some(Screen { x, root, scale: (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0) })
    };
    SCREEN.get_or_init(open).as_ref().ok_or_else(|| Error::other("no X11 display"))
}

pub fn set_dpi_awareness() {}

pub fn monitors() -> Vec<MonitorInfo> {
    let list = || {
        let s = screen().ok()?;
        let all = s.x.randr_get_monitors(s.root, true).ok()?.reply().ok()?;
        let info = |(i, m): (usize, &x11rb::protocol::randr::MonitorInfo)| MonitorInfo {
            handle: i as isize,
            rect: Rect { x: m.x.into(), y: m.y.into(), w: m.width.into(), h: m.height.into() },
            scale: s.scale,
        };
        Some(all.monitors.iter().enumerate().map(info).collect())
    };
    list().unwrap_or_default()
}

/// The monitor with the mouse.
pub fn active_monitor() -> MonitorInfo {
    let mouse = || {
        let s = screen().ok()?;
        let p = s.x.query_pointer(s.root).ok()?.reply().ok()?;
        Some((i32::from(p.root_x), i32::from(p.root_y)))
    };
    let (all, mouse) = (monitors(), mouse());
    let found = all.iter().find(|m| mouse.is_some_and(|p| m.rect.contains(p)));
    found.or(all.first()).copied().unwrap_or(MonitorInfo { handle: 0, rect: Rect { x: 0, y: 0, w: 1280, h: 720 }, scale: 1.0 })
}

/// Gives the keyboard to a window that no window manager looks after.
pub(super) fn focus(window: u32) {
    if let Ok(s) = screen() {
        let _ = s.x.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME);
        let _ = s.x.flush();
    }
}

fn user_folder(kind: &str, fallback: &str) -> PathBuf {
    let found = Command::new("xdg-user-dir").arg(kind).output().ok().filter(|o| o.status.success());
    let found = found.map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    found.filter(|p| p.is_absolute() && *p != home()).unwrap_or_else(|| home().join(fallback)).join("FastScreen")
}

pub fn default_image_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| user_folder("PICTURES", "Pictures")).clone()
}

pub fn default_video_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| user_folder("VIDEOS", "Videos")).clone()
}

fn folder(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| home().join(fallback), PathBuf::from).join("fastscreen")
}

pub fn settings_file() -> PathBuf {
    folder("XDG_CONFIG_HOME", ".config").join("settings.toml")
}

pub fn log_file() -> PathBuf {
    folder("XDG_STATE_HOME", ".local/state").join("fastscreen.log")
}

/// Such as `cs_CZ.UTF-8`.
pub fn ui_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty())).unwrap_or_default()
}

/// The answer of the system can take long, so it is waited for elsewhere.
/// Light until it comes.
pub fn is_dark() -> bool {
    static DARK: AtomicBool = AtomicBool::new(false);
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        std::thread::spawn(|| {
            let result = portal::watch_theme(|dark| {
                if DARK.swap(dark, Ordering::Relaxed) != dark {
                    send(Event::SettingsChanged);
                }
            });
            if let Err(e) = result {
                log(&format!("theme of the system: {e}"));
            }
        });
    });
    DARK.load(Ordering::Relaxed)
}

/// Takes a picture of all monitors, on Wayland only of the one with the mouse.
pub fn grab() -> Result<Frozen> {
    if portal::is_wayland() { grab_wayland() } else { grab_x11() }
}

fn grab_x11() -> Result<Frozen> {
    let s = screen()?;
    let g = s.x.get_geometry(s.root).map_err(Error::other)?.reply().map_err(Error::other)?;
    let picture = s.x.get_image(ImageFormat::Z_PIXMAP, s.root, 0, 0, g.width, g.height, !0).map_err(Error::other)?.reply().map_err(Error::other)?;
    let (w, h) = (i32::from(g.width), i32::from(g.height));
    let mut bgra = picture.data;
    if bgra.len() != (w * h * 4) as usize {
        return Err(Error::other("the screen does not have 32 bits per pixel"));
    }
    bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    Ok(Frozen { origin: (0, 0), w, h, bgra })
}

/// The portal always takes the whole desktop, in real pixels. Windows are
/// placed in the pixels of X11, which can be larger.
fn grab_wayland() -> Result<Frozen> {
    let image = decode(&portal::screenshot().map_err(|e| Error::other(e.to_string()))?)?;
    let desktop = monitors().iter().map(|m| m.rect).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
    });
    let desktop = desktop.ok_or_else(|| Error::other("no monitor"))?;
    let m = active_monitor().rect;
    Ok(cut(&image, desktop, m))
}

/// The part of `image`, showing `desktop`, that lies in `part`. Averages pixels
/// when the picture has more of them.
fn cut(image: &Image, desktop: Rect, part: Rect) -> Frozen {
    let step = (f64::from(image.w) / f64::from(desktop.w), f64::from(image.h) / f64::from(desktop.h));
    let range = |at: i32, step: f64, size: u32| {
        let from = ((f64::from(at) * step) as u32).min(size - 1);
        from..((f64::from(at + 1) * step) as u32).clamp(from + 1, size)
    };
    let mut bgra = Vec::with_capacity((part.w * part.h * 4) as usize);
    for y in part.y - desktop.y..part.bottom() - desktop.y {
        let rows = range(y, step.1, image.h);
        for x in part.x - desktop.x..part.right() - desktop.x {
            let columns = range(x, step.0, image.w);
            let mut sum = [0u32; 3];
            for row in rows.clone() {
                for column in columns.clone() {
                    let at = ((row * image.w + column) * 4) as usize;
                    (0..3).for_each(|c| sum[c] += u32::from(image.bgra[at + c]));
                }
            }
            let count = rows.len() as u32 * columns.len() as u32;
            bgra.extend(sum.map(|c| (c / count) as u8));
            bgra.push(255);
        }
    }
    Frozen { origin: (part.x, part.y), w: part.w, h: part.h, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_with_more_pixels_is_cut_and_averaged() {
        // Two monitors of 2 × 1, the picture has twice the pixels.
        let row: Vec<u8> = [10u8, 20, 30, 40, 50, 70, 80, 80].iter().flat_map(|v| [*v, *v, *v, 255]).collect();
        let image = Image { w: 8, h: 2, bgra: [row.clone(), row].concat() };
        let desktop = Rect { x: -2, y: 0, w: 4, h: 1 };
        let f = cut(&image, desktop, Rect { x: 0, y: 0, w: 2, h: 1 });
        assert_eq!((f.origin, f.w, f.h), ((0, 0), 2, 1));
        assert_eq!(f.bgra, [60, 60, 60, 255, 80, 80, 80, 255]);
    }
}
