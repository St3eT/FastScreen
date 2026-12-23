//! Puts pictures and files on the clipboard.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use windows::core::w;

use crate::screenshot::{Image, encode};
use crate::settings::ImageFormat;

/// Another program holds the clipboard.
#[derive(Debug)]
pub struct ClipboardBusy;

/// As a bitmap and as PNG, so every program finds a format it knows.
pub fn copy_image(image: &Image) -> Result<(), ClipboardBusy> {
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    let mut formats = vec![(u32::from(CF_DIBV5.0), dib(image))];
    if let Ok(bytes) = encode(image, ImageFormat::Png, 100) {
        formats.push((png, bytes));
    }
    put(&formats)
}

/// Like Ctrl+C on the file in Explorer.
pub fn copy_file(path: &Path) -> Result<(), ClipboardBusy> {
    put(&[(u32::from(CF_HDROP.0), file_list(path))])
}

pub fn copy_text(text: &str) -> Result<(), ClipboardBusy> {
    let bytes = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(&[(u32::from(CF_UNICODETEXT.0), bytes)])
}

fn put(formats: &[(u32, Vec<u8>)]) -> Result<(), ClipboardBusy> {
    unsafe {
        let mut tries = 0;
        while OpenClipboard(None).is_err() {
            tries += 1;
            if tries == 10 {
                return Err(ClipboardBusy);
            }
            sleep(Duration::from_millis(50));
        }
        let done = EmptyClipboard().and_then(|()| formats.iter().try_for_each(|(format, bytes)| give(*format, bytes)));
        let _ = CloseClipboard();
        done.map_err(|_| ClipboardBusy)
    }
}

/// Hands one format over to Windows, which then owns the memory.
unsafe fn give(format: u32, bytes: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let p = GlobalLock(memory);
        if p.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        let _ = GlobalUnlock(memory);
        SetClipboardData(format, Some(HANDLE(memory.0))).map(|_| ()).inspect_err(|_| {
            let _ = GlobalFree(Some(memory));
        })
    }
}

/// `DROPFILES` header followed by the zero-terminated list of names.
fn file_list(path: &Path) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [20u32, 0, 0, 0, 1] {
        b.extend(v.to_le_bytes());
    }
    for c in path.as_os_str().encode_wide().chain([0, 0]) {
        b.extend(c.to_le_bytes());
    }
    b
}

/// `BITMAPV5HEADER` followed by the rows from the bottom up.
fn dib(image: &Image) -> Vec<u8> {
    let mut b = Vec::with_capacity(124 + image.bgra.len());
    b.extend(124u32.to_le_bytes());
    b.extend(image.w.to_le_bytes());
    b.extend(image.h.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // planes
    b.extend(32u16.to_le_bytes());
    b.extend(3u32.to_le_bytes()); // BI_BITFIELDS
    b.extend((image.bgra.len() as u32).to_le_bytes());
    b.extend([0; 16]); // resolution and palette
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        b.extend(mask.to_le_bytes());
    }
    b.extend(0x7352_4742u32.to_le_bytes()); // LCS_sRGB
    b.resize(108, 0);
    b.extend(4u32.to_le_bytes()); // LCS_GM_IMAGES
    b.resize(124, 0);
    for row in image.bgra.chunks_exact(image.w as usize * 4).rev() {
        b.extend_from_slice(row);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    /// Leaves the clipboard content alone: another window keeps it open throughout.
    #[test]
    fn busy_clipboard_is_reported() {
        let (ready, opened) = channel();
        let (done, finish) = channel::<()>();
        let holder = std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            let ok = (0..50).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                OpenClipboard(Some(h)).is_ok()
            });
            ready.send(ok).unwrap();
            let _ = finish.recv();
            let _ = CloseClipboard();
        });
        assert!(opened.recv().unwrap());
        assert!(copy_file(std::path::Path::new(r"C:\a.mp4")).is_err());
        done.send(()).unwrap();
        holder.join().unwrap();
    }

    #[test]
    fn file_list_has_the_layout_windows_expects() {
        let b = file_list(std::path::Path::new(r"C:\ž.mp4"));
        assert_eq!(b[..4], 20u32.to_le_bytes()); // where the names start
        assert_eq!(b[16..20], 1u32.to_le_bytes()); // UTF-16
        let names: Vec<u16> = b[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&names).unwrap(), "C:\\ž.mp4\0\0");
    }

    #[test]
    fn dib_is_bottom_up() {
        let i = Image { w: 1, h: 2, bgra: vec![1, 2, 3, 255, 4, 5, 6, 255] };
        let b = dib(&i);
        assert_eq!(b.len(), 124 + 8);
        assert_eq!(b[124..], [4, 5, 6, 255, 1, 2, 3, 255]);
    }
}
