#![windows_subsystem = "windows"]

use fastscreen::app::{self, News};
use fastscreen::{install, log::log, ui::window::taking_pictures, update, win};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let updated = args.iter().position(|a| a == update::ARGUMENT);
    let background = updated.is_some() || args.iter().any(|a| a == "--background");
    let news = if updated.is_some() {
        Some(News::Updated)
    } else {
        args.iter().any(|a| a == install::INSTALLED).then_some(News::Installed)
    };
    std::panic::set_hook(Box::new(|p| log(&format!("crash: {p}"))));
    win::set_dpi_awareness();
    if args.iter().any(|a| a == install::UNINSTALL) {
        install::uninstall();
        return;
    }
    if updated.is_none() && !install::is_portable() && install::hand_over(background) {
        return;
    }
    update::clean_up(updated.and_then(|i| args.get(i + 1)?.parse().ok()));
    unsafe {
        // Held until the program ends.
        let _only = CreateMutexW(None, false, w!(r"Local\FastScreenInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS && !taking_pictures() {
            if !background && let Ok(first) = FindWindowW(app::MAIN_CLASS, None) {
                let mut process = 0;
                GetWindowThreadProcessId(first, Some(&mut process));
                let _ = AllowSetForegroundWindow(process);
                let _ = PostMessageW(Some(first), app::WM_SECOND, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if let Err(e) = app::run(background, news) {
            log(&format!("start failed: {e}"));
        }
    }
}
