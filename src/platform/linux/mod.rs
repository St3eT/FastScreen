//! Linux. Windows, keys and pictures go through X11, which Wayland desktops
//! provide as well. What Wayland does not allow is asked from the system portal.

#[path = "../unix/mod.rs"]
mod unix;

pub mod audio;
pub mod encoder;
pub mod notify;
pub mod portal;
pub mod system;
pub mod video;

pub use unix::*;
