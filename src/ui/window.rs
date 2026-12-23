//! What windows have in common on every system.

use super::widgets::Ui;

pub use crate::platform::window::{Window, refresh_all};

/// Content of a window. `build` handles input and draws, see [`Ui`].
pub trait View {
    fn build(&mut self, ui: &mut Ui);

    /// The user closed the window.
    fn closed(&mut self) {}

    /// Anything created on the canvas is gone.
    fn device_lost(&mut self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Covers the desktop and takes the keyboard.
    Overlay,
    /// Stays on top without taking the keyboard.
    Floating,
    /// Like the last one, but part of pictures and videos.
    Recorded,
    /// Ordinary window with a title.
    Dialog,
}

/// Development builds can take pictures of the program, next to a running one.
pub fn taking_pictures() -> bool {
    cfg!(debug_assertions) && std::env::var_os("FASTSCREEN_VISIBLE").is_some()
}
