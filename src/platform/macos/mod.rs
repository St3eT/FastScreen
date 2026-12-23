//! Mac. The screen, sound and video go through Apple's ScreenCaptureKit and
//! AVFoundation.

#[path = "../unix/mod.rs"]
mod unix;

pub mod audio;
mod capture;
pub mod encoder;
pub mod notify;
pub mod system;
pub mod video;

pub use unix::*;
