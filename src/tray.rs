//! The icon near the clock, its menu and notifications.

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

use crate::hotkey::label_of;
use crate::i18n::{Lang, t, tf};
use crate::install::is_installed;
use crate::settings::{Settings, ThemeChoice};
use crate::ui::theme;
use crate::ui::window::load_icon;

/// Sent to the main window for clicks on the icon.
pub const WM_TRAY: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select,
    OpenImages,
    OpenVideos,
    Settings,
    Language(Option<Lang>),
    Theme(ThemeChoice),
    Autostart,
    Update,
    Uninstall,
    Quit,
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn copy(text: &str, to: &mut [u16]) {
    let last = to.len() - 1;
    to.fill(0);
    for (to, c) in to[..last].iter_mut().zip(text.encode_utf16()) {
        *to = c;
    }
}

/// Adds the icon or updates it. Red while recording.
pub fn show(window: HWND, recording: bool) {
    let mut d = data(window);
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

pub fn remove(window: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(window));
    }
}

pub fn notify(window: HWND, title: &str, body: &str) {
    let mut d = data(window);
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

struct Menu {
    handle: HMENU,
}

impl Menu {
    fn new() -> Option<Menu> {
        unsafe { CreatePopupMenu() }.ok().map(|handle| Menu { handle })
    }

    fn item(&self, commands: &mut Vec<Command>, text: &str, checked: bool, command: Command) {
        commands.push(command);
        let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
        unsafe {
            let _ = AppendMenuW(self.handle, flags, commands.len(), &HSTRING::from(text));
        }
    }

    fn submenu(&self, text: &str, menu: Menu) {
        unsafe {
            let _ = AppendMenuW(self.handle, MF_POPUP, menu.handle.0 as usize, &HSTRING::from(text));
        }
    }

    fn line(&self) {
        unsafe {
            let _ = AppendMenuW(self.handle, MF_SEPARATOR, 0, PCWSTR::null());
        }
    }
}

/// Shows the menu at the mouse and waits for the choice.
pub fn menu(window: HWND, settings: &Settings, autostart: bool, update: Option<&str>) -> Option<Command> {
    let (m, languages, themes) = (Menu::new()?, Menu::new()?, Menu::new()?);
    let mut c = Vec::new();
    m.item(&mut c, &format!("{}\t{}", t("menu_select"), label_of(settings.hotkey)), false, Command::Select);
    m.line();
    m.item(&mut c, t("menu_images"), false, Command::OpenImages);
    m.item(&mut c, t("menu_videos"), false, Command::OpenVideos);
    m.line();
    m.item(&mut c, t("menu_settings"), false, Command::Settings);
    let language = settings.language.as_deref();
    languages.item(&mut c, t("by_windows"), language.is_none(), Command::Language(None));
    for l in Lang::ALL {
        languages.item(&mut c, l.native_name(), language == Some(l.code()), Command::Language(Some(l)));
    }
    m.submenu(t("menu_language"), languages);
    for (choice, name) in [(ThemeChoice::System, t("by_windows")), (ThemeChoice::Light, t("theme_light")), (ThemeChoice::Dark, t("theme_dark"))] {
        themes.item(&mut c, name, settings.theme == choice, Command::Theme(choice));
    }
    m.submenu(t("menu_theme"), themes);
    m.item(&mut c, t("menu_autostart"), autostart, Command::Autostart);
    m.line();
    if let Some(version) = update {
        m.item(&mut c, &tf("menu_update", &[("version", version)]), false, Command::Update);
    }
    if is_installed() {
        m.item(&mut c, t("menu_uninstall"), false, Command::Uninstall);
    }
    m.item(&mut c, t("menu_quit"), false, Command::Quit);
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu would not close on a click elsewhere.
        let _ = SetForegroundWindow(window);
        let id = TrackPopupMenu(m.handle, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m.handle);
        (id.0 as usize).checked_sub(1).and_then(|i| c.get(i).copied())
    }
}
