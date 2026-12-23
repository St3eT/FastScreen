//! Windows 10 and 11.

pub mod audio;
pub mod autostart;
pub mod canvas;
pub mod clipboard;
mod cursor;
pub mod encoder;
pub mod frame;
pub mod hotkey;
pub mod install;
pub mod net;
pub mod shell;
pub mod system;
pub mod tray;
pub mod video;
pub mod window;

pub use ::windows::core::{Error, Result};

/// The system's description of what went wrong.
pub fn reason(e: &Error) -> String {
    e.message()
}
