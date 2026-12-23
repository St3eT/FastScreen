//! These systems have their own ways of installing programs.

use super::Result;

pub fn is_installed() -> bool {
    false
}

pub fn hand_over(_background: bool) -> bool {
    false
}

pub fn register() {}

pub fn start_uninstall() -> Result<()> {
    Ok(())
}

pub fn uninstall() {}
