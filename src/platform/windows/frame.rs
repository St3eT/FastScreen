//! The frame around the recorded area.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use super::window::hide_from_capture;
use crate::geometry::Rect;

/// Red frame on the screen until dropped. Clicks pass through it.
pub struct Frame(HWND);

impl Frame {
    /// A line of the given thickness along the inside of `r`.
    pub fn show(r: Rect, line: i32) -> Result<Frame> {
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(frame_procedure),
                hInstance: module,
                lpszClassName: w!("FastScreenFrame"),
                hbrBackground: CreateSolidBrush(COLORREF(0x003A_30E5)),
                ..Default::default()
            };
            RegisterClassW(&class);
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(ex, w!("FastScreenFrame"), w!(""), WS_POPUP, r.x, r.y, r.w, r.h, None, None, Some(module), None)?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            hide_from_capture(hwnd);
            let shape = CreateRectRgn(0, 0, r.w, r.h);
            let hole = CreateRectRgn(line, line, r.w - line, r.h - line);
            CombineRgn(Some(shape), Some(shape), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
            SetWindowRgn(hwnd, Some(shape), true);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(Frame(hwnd))
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn frame_procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
