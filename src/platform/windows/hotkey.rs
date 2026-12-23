//! Registers the system-wide shortcut.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::shell::main_window;
use crate::hotkey::HotkeyTaken;
use crate::settings::Hotkey;

const ID: i32 = 1;

/// Replaces the previous shortcut.
pub fn register(h: Hotkey) -> Result<(), HotkeyTaken> {
    unregister();
    let modifiers = HOT_KEY_MODIFIERS(h.modifiers) | MOD_NOREPEAT;
    unsafe { RegisterHotKey(Some(main_window()), ID, modifiers, h.vk) }.map_err(|_| HotkeyTaken)
}

pub fn unregister() {
    unsafe {
        let _ = UnregisterHotKey(Some(main_window()), ID);
    }
}

/// Whether no program, this one included, uses the shortcut right now.
pub fn is_free(h: Hotkey) -> bool {
    const PROBE: i32 = 2;
    unsafe {
        let free = RegisterHotKey(None, PROBE, HOT_KEY_MODIFIERS(h.modifiers), h.vk).is_ok();
        if free {
            let _ = UnregisterHotKey(None, PROBE);
        }
        free
    }
}

/// Name of a key as printed on the keyboard.
pub fn key_name(vk: u32) -> String {
    unsafe {
        let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX);
        let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) || scan & 0xE000 != 0;
        let mut name = [0u16; 64];
        let n = GetKeyNameTextW(((scan & 0xFF) << 16 | u32::from(extended) << 24) as i32, &mut name);
        if n > 0 { String::from_utf16_lossy(&name[..n as usize]) } else { format!("0x{vk:02X}") }
    }
}
