//! Clock, monitors, folders and other facts about the system.

use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, GUID, Result, w};

use crate::geometry::{MIN_VIDEO, MonitorInfo, Rect, WindowInfo};
use crate::naming::LocalTime;
use crate::screenshot::{Frozen, Image};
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
    let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| unsafe { GetSystemMetrics(m) });
    let bgra = pixels((w, h), |memory, screen| unsafe { BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT) })?;
    Ok(Frozen { origin: (x, y), w, h, bgra })
}

/// What `draw` puts into a picture. It gets the picture and the screen.
fn pixels((w, h): (i32, i32), draw: impl FnOnce(HDC, HDC) -> Result<()>) -> Result<Vec<u8>> {
    unsafe {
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
            let done = draw(memory, screen);
            let _ = GdiFlush();
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize).to_vec();
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
            done.map(|()| bgra)
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

/// Windows of other programs that can be recorded, the top one first.
pub fn windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn add(hwnd: HWND, found: LPARAM) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut Vec<WindowInfo>) };
        found.extend(window_info(hwnd));
        true.into()
    }
    let mut found = Vec::new();
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut found as isize)) };
    found
}

fn window_info(hwnd: HWND) -> Option<WindowInfo> {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || style & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT).0 != 0 || hwnd == GetShellWindow() {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        // Windows of sleeping apps are "cloaked": there, but not to be seen.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if process == GetCurrentProcessId() || cloaked != 0 {
            return None;
        }
        // Without the shadow, which the ordinary rectangle includes.
        let mut r = RECT::default();
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).ok()?;
        let rect = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        (rect.w >= MIN_VIDEO && rect.h >= MIN_VIDEO).then_some(WindowInfo { handle: hwnd.0 as isize, rect })
    }
}

/// What a window shows, without anything in front of it. `place` is where it is on the screen.
/// `None` when the window does not answer or does not let itself be seen.
pub fn window_picture(window: isize, place: Rect) -> Option<Image> {
    let (done, picture) = std::sync::mpsc::channel();
    // A window that is stuck would hold the program as well.
    std::thread::spawn(move || {
        let _ = done.send(print(HWND(window as *mut _), place));
    });
    picture.recv_timeout(std::time::Duration::from_millis(500)).ok()?
}

fn print(hwnd: HWND, place: Rect) -> Option<Image> {
    unsafe {
        let mut outer = RECT::default();
        GetWindowRect(hwnd, &mut outer).ok()?;
        let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
        let (x, y) = (place.x - outer.left, place.y - outer.top);
        // Moved meanwhile, or enlarged by Windows, which this would not show.
        let (mut dpi, mut other) = (0, 0);
        GetDpiForMonitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut other).ok()?;
        if x < 0 || y < 0 || x + place.w > w || y + place.h > h || GetDpiForWindow(hwnd) != dpi || IsHungAppWindow(hwnd).as_bool() {
            return None;
        }
        let all = pixels((w, h), |dc, _| PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).ok()).ok()?;
        let image = Frozen { origin: (0, 0), w, h, bgra: all }.crop(Rect { x, y, ..place });
        // Protected windows come out black.
        image.bgra.chunks(4).any(|p| p[..3] != [0; 3]).then_some(image)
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
