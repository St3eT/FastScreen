//! Registers the shortcut with the system.

use std::cell::RefCell;

use super::keys::{self, Registered};
use crate::hotkey::HotkeyTaken;
use crate::settings::Hotkey;

thread_local! {
    static REGISTERED: RefCell<Registered> = RefCell::new(Registered::connect());
}

/// On Wayland programs cannot take keys. There the user gives the shortcut to
/// the program in the settings of the system, so nothing is ever taken.
pub(super) fn by_system() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn register(h: Hotkey) -> Result<(), HotkeyTaken> {
    if by_system() || REGISTERED.with_borrow_mut(|r| r.register(h)) { Ok(()) } else { Err(HotkeyTaken) }
}

pub fn unregister() {
    REGISTERED.with_borrow_mut(Registered::unregister);
}

pub fn is_free(h: Hotkey) -> bool {
    by_system() || REGISTERED.with_borrow(|r| r.is_free(h))
}

pub fn key_name(vk: u32) -> String {
    keys::name(vk)
}
