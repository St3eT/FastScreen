//! What Linux and Mac have in common.

pub mod autostart;
pub mod camera;
pub mod clip;
pub mod clipboard;
pub mod common;
pub mod frame;
pub mod hotkey;
pub mod install;
pub mod keys;
pub mod net;
pub mod ocr;
pub mod presses;
pub mod shell;
pub mod tray;
pub mod window;

pub mod canvas {
    pub use crate::render::{Bitmap, Canvas, measure, paint_over, warm_up};
}

pub type Error = std::io::Error;
pub type Result<T> = std::io::Result<T>;

pub fn reason(e: &Error) -> String {
    e.to_string()
}

pub fn home() -> std::path::PathBuf {
    std::env::home_dir().unwrap_or_default()
}
