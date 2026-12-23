//! Clock, monitors, folders and other facts about the system.

use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, GUID, Result, w};

use crate::geometry::{MonitorInfo, Rect};
use crate::naming::LocalTime;
use crate::screenshot::Frozen;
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

/// The monitor with the mouse.
pub fn active_monitor() -> MonitorInfo {
    let mut at = POINT::default();
    let handle = unsafe {
        let _ = GetCursorPos(&mut at);
        MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY).0 as isize
    };
    let all = monitors();
    all.iter().find(|m| m.handle == handle).or(all.first()).copied().unwrap_or(MonitorInfo { handle, rect: Rect { x: 0, y: 0, w: 1280, h: 720 }, scale: 1.0 })
}

pub(super) fn known_folder(id: &GUID) -> Option<PathBuf> {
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

/// Whether programs should be dark.
pub fn is_dark() -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && value == 0
}

/// Takes a picture of all monitors.
pub fn grab() -> Result<Frozen> {
    unsafe {
        let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            let old = SelectObject(memory, bitmap.into());
            let done = BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
            let _ = GdiFlush();
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize).to_vec();
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
            done.map(|()| Frozen { origin: (x, y), w, h, bgra })
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

/// Waits for another program to end.
pub fn wait_for_process(id: u32, milliseconds: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) {
            WaitForSingleObject(process, milliseconds);
            let _ = CloseHandle(process);
        }
    }
}
