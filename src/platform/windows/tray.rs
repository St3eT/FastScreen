//! The icon near the clock, showing its menu and notifications.

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, Result, w};

use super::shell::main_window;
use super::window::load_icon;
use crate::tray::{Command, Entry};
use crate::ui::theme;

/// Sent to the main window for clicks on the icon.
pub(super) const WM_TRAY: u32 = WM_APP + 1;

fn data() -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: main_window(), uID: 1, ..Default::default() }
}

fn copy(text: &str, to: &mut [u16]) {
    let last = to.len() - 1;
    to.fill(0);
    for (to, c) in to[..last].iter_mut().zip(text.encode_utf16()) {
        *to = c;
    }
}

/// Adds the icon or updates it. Red while recording.
pub fn show(recording: bool) {
    let mut d = data();
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    d.hIcon = load_icon(if recording { 2 } else { 1 }, size);
    copy("FastScreen", &mut d.szTip);
    unsafe {
        if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
}

pub fn remove() {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data());
    }
}

pub fn notify(title: &str, body: &str) {
    let mut d = data();
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_NONE | NIIF_RESPECT_QUIET_TIME;
    copy(title, &mut d.szInfoTitle);
    copy(body, &mut d.szInfo);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Makes system menus follow our theme. Windows has no official way for this;
/// where these functions are missing, the menu stays light.
pub fn apply_menu_theme() {
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let ordinal = |n: usize| GetProcAddress(lib, PCSTR(n as *const u8));
        let (Some(set_mode), Some(flush)) = (ordinal(135), ordinal(136)) else { return };
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        const FORCE_DARK: i32 = 2;
        const FORCE_LIGHT: i32 = 3;
        set_mode(if theme::current_is_dark() { FORCE_DARK } else { FORCE_LIGHT });
        flush();
    }
}

/// Menus inside a menu are destroyed with it.
unsafe fn build(entries: &[Entry], commands: &mut Vec<Command>) -> Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for e in entries {
            let _ = match e {
                Entry::Item { text, checked, command } => {
                    commands.push(*command);
                    let flags = MF_STRING | if *checked { MF_CHECKED } else { MF_UNCHECKED };
                    AppendMenuW(menu, flags, commands.len(), &HSTRING::from(text))
                }
                Entry::Submenu(text, inner) => build(inner, commands).and_then(|m| AppendMenuW(menu, MF_POPUP, m.0 as usize, &HSTRING::from(*text))),
                Entry::Line => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        Ok(menu)
    }
}

/// Shows the menu at the mouse and waits for the choice.
pub fn popup(entries: &[Entry]) -> Option<Command> {
    let window = main_window();
    let mut commands = Vec::new();
    unsafe {
        let menu = build(entries, &mut commands).ok()?;
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu would not close on a click elsewhere.
        let _ = SetForegroundWindow(window);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        (id.0 as usize).checked_sub(1).and_then(|i| commands.get(i).copied())
    }
}
