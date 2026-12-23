//! Shows what [`crate::render`] draws. Only with the feature `software`.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;

pub use crate::render::{Bitmap, Canvas, measure, paint_over, warm_up};

pub(super) fn for_window(hwnd: HWND, width: u32, height: u32) -> super::Result<Canvas> {
    let present = move |bgra: &[u8], w: u32, h: u32| {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        unsafe {
            let dc = GetDC(Some(hwnd));
            SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, bgra.as_ptr().cast(), &info, DIB_RGB_COLORS);
            ReleaseDC(Some(hwnd), dc);
        }
        Ok(())
    };
    Ok(Canvas::new(width, height, Box::new(present)))
}
