//! Everything that depends on the operating system. Each system has a folder
//! with the same modules and functions; the rest of the program uses only these.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

/// Why the text in a picture could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextError {
    /// The system has no language it could read.
    NoLanguage,
    Other(String),
}

/// What the system tells the program. Delivered on the main thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Somebody called `shell::wake`.
    Wake,
    Timer(Timer),
    Hotkey,
    /// A second copy of the program was started.
    SecondInstance,
    TrayClick,
    TrayMenu,
    /// The system lost the icon, for example after Explorer restarted.
    TrayLost,
    NotificationClicked,
    /// Asked to end from outside.
    Quit,
    /// Theme or another system setting.
    SettingsChanged,
    MonitorsChanged,
    /// The user signs out or shuts the computer down.
    SessionEnding,
}

/// Repeat until stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    /// Frees memory a moment after the work is done.
    Trim = 1,
    /// Looks for a new version.
    Update,
    /// Tells about an update found during a selection or a recording.
    Announce,
}
