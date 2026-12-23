//! The system-wide shortcut.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::settings::Hotkey;

const ID: i32 = 1;
const PRINT_SCREEN: u32 = 0x2C;

#[derive(Debug)]
pub struct HotkeyTaken;

/// Replaces the previous shortcut. `window` receives `WM_HOTKEY`.
pub fn register(window: HWND, h: Hotkey) -> Result<(), HotkeyTaken> {
    unregister(window);
    let modifiers = HOT_KEY_MODIFIERS(h.modifiers) | MOD_NOREPEAT;
    unsafe { RegisterHotKey(Some(window), ID, modifiers, h.vk) }.map_err(|_| HotkeyTaken)
}

pub fn unregister(window: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(window), ID);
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

/// Whether the shortcut would not get in the way of ordinary typing.
pub fn is_usable(h: Hotkey) -> bool {
    let modifier_key = matches!(h.vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
    let function_key = matches!(h.vk, 0x70..=0x87 | PRINT_SCREEN | 0x13 | 0x91);
    !modifier_key && h.vk != 0 && (function_key || h.modifiers & !MOD_SHIFT.0 != 0)
}

pub fn label_of(h: Hotkey) -> String {
    let mut parts: Vec<String> = [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")]
        .into_iter()
        .filter(|(m, _)| h.modifiers & m.0 != 0)
        .map(|(_, name)| name.to_owned())
        .collect();
    parts.push(match h.vk {
        PRINT_SCREEN => "PrtSc".into(),
        0x70..=0x87 => format!("F{}", h.vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => char::from(h.vk as u8).to_string(),
        _ => key_name(h.vk),
    });
    parts.join("+")
}

fn key_name(vk: u32) -> String {
    unsafe {
        let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX);
        let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) || scan & 0xE000 != 0;
        let mut name = [0u16; 64];
        let n = GetKeyNameTextW(((scan & 0xFF) << 16 | u32::from(extended) << 24) as i32, &mut name);
        if n > 0 { String::from_utf16_lossy(&name[..n as usize]) } else { format!("0x{vk:02X}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_like_on_a_keyboard() {
        for (modifiers, vk, label) in [(0, 0x2C, "PrtSc"), (6, 0x53, "Ctrl+Shift+S"), (1, 0x70, "Alt+F1"), (8, 0x31, "Win+1")] {
            assert_eq!(label_of(Hotkey { modifiers, vk }), label);
        }
    }

    #[test]
    fn bare_letters_are_refused() {
        assert!(is_usable(Hotkey { modifiers: 0, vk: 0x2C }));
        assert!(is_usable(Hotkey { modifiers: 0, vk: 0x78 }));
        assert!(!is_usable(Hotkey { modifiers: 0, vk: 0x53 }));
        assert!(!is_usable(Hotkey { modifiers: 4, vk: 0x53 })); // Shift+S is just a capital letter
        assert!(is_usable(Hotkey { modifiers: 2, vk: 0x53 }));
        assert!(!is_usable(Hotkey { modifiers: 2, vk: 0x11 }));
    }
}
