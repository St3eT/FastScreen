//! The hidden main window, through which Windows and other threads reach the
//! program, and what the program asks Explorer to do.

use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use super::tray::WM_TRAY;
use super::window::Window;
use crate::platform::{Event, Timer};
use crate::ui::window::taking_pictures;

pub(super) const MAIN_CLASS: PCWSTR = w!("FastScreenMain");
/// A second copy of the program was started.
const WM_SECOND: u32 = WM_APP + 2;
const WM_QUEUE: u32 = WM_APP + 3;

static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static HANDLER: Cell<Option<fn(Event)>> = const { Cell::new(None) };
}

pub(super) fn main_window() -> HWND {
    HWND(MAIN.load(Ordering::SeqCst) as *mut _)
}

/// Whether this is the only copy of the program. If not, the first one is told,
/// unless this one was started in the background.
pub fn claim(background: bool) -> bool {
    unsafe {
        // Held until the program ends.
        let _only = CreateMutexW(None, false, w!(r"Local\FastScreenInstance"));
        if GetLastError() != ERROR_ALREADY_EXISTS || taking_pictures() {
            return true;
        }
        if !background && let Ok(first) = FindWindowW(MAIN_CLASS, None) {
            let mut process = 0;
            GetWindowThreadProcessId(first, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(first), WM_SECOND, WPARAM(0), LPARAM(0));
        }
        false
    }
}

/// Connects this thread, the main one, to the system. Events go to `handler`.
pub fn open(handler: fn(Event)) -> Result<()> {
    HANDLER.set(Some(handler));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: MAIN_CLASS, ..Default::default() };
        RegisterClassW(&class);
        // Hidden but not message-only, so it hears about theme and display changes.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("FastScreen"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
        MAIN.store(window.0 as isize, Ordering::SeqCst);
    }
    Ok(())
}

/// Delivers events until [`quit`].
pub fn run() {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn quit() {
    unsafe { PostQuitMessage(0) };
}

/// Sends [`Event::Wake`], from any thread.
pub fn wake() {
    unsafe {
        let _ = PostMessageW(Some(main_window()), WM_QUEUE, WPARAM(0), LPARAM(0));
    }
}

pub fn set_timer(timer: Timer, milliseconds: u32) {
    unsafe { SetTimer(Some(main_window()), timer as usize, milliseconds, None) };
}

pub fn stop_timer(timer: Timer) {
    unsafe {
        let _ = KillTimer(Some(main_window()), timer as usize);
    }
}

/// Holds back the end of the session while it exists.
pub struct Hold(());

pub fn hold_session(reason: &str) -> Hold {
    unsafe {
        let _ = ShutdownBlockReasonCreate(main_window(), &HSTRING::from(reason));
    }
    Hold(())
}

impl Drop for Hold {
    fn drop(&mut self) {
        unsafe {
            let _ = ShutdownBlockReasonDestroy(main_window());
        }
    }
}

/// Stays open for long; events are delivered meanwhile.
pub fn pick_folder(owner: Window, current: &Path) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(current), None) {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(owner.0)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

/// Opens a folder or a web page.
pub fn open_target(target: impl AsRef<OsStr>) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target.as_ref()), None, None, SW_SHOWNORMAL) };
}

/// Opens the folder in Explorer with the file selected.
pub fn reveal(file: &Path) {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(file));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    thread_local! {
        static TASKBAR_CREATED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    }
    let event = match msg {
        WM_QUEUE => Event::Wake,
        WM_TIMER => match [Timer::Trim, Timer::Update, Timer::Announce].into_iter().find(|t| *t as usize == wp.0) {
            Some(t) => Event::Timer(t),
            None => return LRESULT(0),
        },
        WM_HOTKEY => Event::Hotkey,
        WM_SECOND => Event::SecondInstance,
        WM_TRAY => match lp.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => Event::TrayClick,
            WM_RBUTTONUP => Event::TrayMenu,
            NIN_BALLOONUSERCLICK => Event::NotificationClicked,
            _ => return LRESULT(0),
        },
        // For example from `taskkill`.
        WM_CLOSE => Event::Quit,
        WM_SETTINGCHANGE => Event::SettingsChanged,
        WM_DISPLAYCHANGE => Event::MonitorsChanged,
        WM_QUERYENDSESSION => Event::SessionEnding,
        m if m == TASKBAR_CREATED.with(|m| *m) => Event::TrayLost,
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    };
    if let Some(handler) = HANDLER.get() {
        handler(event);
    }
    LRESULT((event == Event::SessionEnding).into())
}
