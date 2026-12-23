#![windows_subsystem = "windows"]

use fastscreen::{app, log::log, ui::window::taking_pictures, update, win};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let updated = args.iter().position(|a| a == update::ARGUMENT);
    let background = updated.is_some() || args.iter().any(|a| a == "--background");
    std::panic::set_hook(Box::new(|p| log(&format!("crash: {p}"))));
    win::set_dpi_awareness();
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
        if let Err(e) = app::run(background, updated.is_some()) {
            log(&format!("start failed: {e}"));
        }
    }
}
