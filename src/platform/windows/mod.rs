//! Windows 10 and 11.

pub mod audio;
pub mod autostart;
pub mod camera;
pub mod clip;
pub mod clipboard;
mod cursor;
#[cfg_attr(feature = "software", allow(dead_code))]
pub mod direct2d;
pub mod encoder;
pub mod frame;
mod hdr;
pub mod hotkey;
pub mod install;
pub mod net;
pub mod ocr;
pub mod presses;
pub mod shell;
#[cfg(feature = "software")]
pub mod software;
pub mod system;
pub mod tray;
pub mod video;
pub mod window;

#[cfg(not(feature = "software"))]
pub use self::direct2d as canvas;
#[cfg(feature = "software")]
pub use self::software as canvas;
pub use ::windows::core::{Error, Result};

/// The system's description of what went wrong.
pub fn reason(e: &Error) -> String {
    e.message()
}
