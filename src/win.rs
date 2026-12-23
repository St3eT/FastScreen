//! Small Windows helpers shared by the rest of the program.

use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::core::{BOOL, GUID};

use crate::geometry::Rect;
use crate::naming::LocalTime;
use crate::timeline::SECOND;

/// Current time in 100 ns units, on the clock audio devices stamp packets with.
pub fn now() -> i64 {
    let (mut count, mut frequency) = (0, 1);
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (i128::from(count) * i128::from(SECOND) / i128::from(frequency)) as i64
}

pub fn local_time() -> LocalTime {
    let t = unsafe { GetLocalTime() };
    LocalTime { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute, second: t.wSecond }
}

pub fn set_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorInfo {
    pub handle: isize,
    pub rect: Rect,
    /// 1.0 at 100 % scaling.
    pub scale: f32,
}

/// All monitors, the primary one first.
pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn add(h: HMONITOR, _: HDC, r: *mut RECT, list: LPARAM) -> BOOL {
        let (list, r) = unsafe { (&mut *(list.0 as *mut Vec<MonitorInfo>), *r) };
        let (mut dx, mut dy) = (96, 96);
        let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        let rect = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        list.push(MonitorInfo { handle: h.0 as isize, rect, scale: dx as f32 / 96.0 });
        true.into()
    }
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize));
    }
    list.sort_by_key(|m| (m.rect.x, m.rect.y) != (0, 0));
    list
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.map(PathBuf::from)
    }
}

pub fn default_image_dir() -> PathBuf {
    known_folder(&FOLDERID_Pictures).unwrap_or_default().join("FastScreen")
}

pub fn default_video_dir() -> PathBuf {
    known_folder(&FOLDERID_Videos).unwrap_or_default().join("FastScreen")
}

pub fn settings_file() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData).unwrap_or_default().join("FastScreen").join("settings.toml")
}

pub fn log_file() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData).unwrap_or_default().join("FastScreen").join("fastscreen.log")
}

/// Gives memory that is not needed while idle back to Windows.
pub fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Language of the Windows interface, such as `cs-CZ`.
pub fn ui_locale() -> String {
    unsafe {
        let mut name = [0u16; 85];
        let n = LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0);
        String::from_utf16_lossy(&name[..(n - 1).max(0) as usize])
    }
}
