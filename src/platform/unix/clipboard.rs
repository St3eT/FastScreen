//! Puts pictures and files on the clipboard.

use std::cell::RefCell;
use std::path::Path;

use arboard::{Clipboard, ImageData};

use crate::log::log;
use crate::screenshot::Image;

#[derive(Debug)]
pub struct ClipboardBusy;

/// Kept, because on Linux the program itself hands the content out.
fn with(f: impl FnOnce(&mut Clipboard) -> Result<(), arboard::Error>) -> Result<(), ClipboardBusy> {
    thread_local! {
        static CLIPBOARD: RefCell<Option<Clipboard>> = const { RefCell::new(None) };
    }
    CLIPBOARD.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Clipboard::new().inspect_err(|e| log(&format!("clipboard: {e}"))).ok();
        }
        f(slot.as_mut().ok_or(ClipboardBusy)?).map_err(|e| {
            log(&format!("clipboard: {e}"));
            ClipboardBusy
        })
    })
}

pub fn copy_image(image: &Image) -> Result<(), ClipboardBusy> {
    let mut bytes = image.bgra.clone();
    bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    with(|c| c.set_image(ImageData { width: image.w as usize, height: image.h as usize, bytes: bytes.into() }))
}

/// Like copying the file in a file manager.
pub fn copy_file(path: &Path) -> Result<(), ClipboardBusy> {
    with(|c| c.set().file_list(&[path]))
}

pub fn copy_text(text: &str) -> Result<(), ClipboardBusy> {
    with(|c| c.set_text(text))
}
