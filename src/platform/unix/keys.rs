//! Keys under the numbers Windows gives them, which the settings store.

use global_hotkey::hotkey::{Code, Modifiers};
use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use crate::settings::Hotkey;
use crate::ui::widgets::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

const NAMED: [(NamedKey, Code, u32, &str); 34] = [
    (NamedKey::Backspace, Code::Backspace, 0x08, "Backspace"),
    (NamedKey::Tab, Code::Tab, 0x09, "Tab"),
    (NamedKey::Enter, Code::Enter, 0x0D, "Enter"),
    (NamedKey::Shift, Code::ShiftLeft, 0x10, "Shift"),
    (NamedKey::Control, Code::ControlLeft, 0x11, "Ctrl"),
    (NamedKey::Alt, Code::AltLeft, 0x12, "Alt"),
    (NamedKey::Super, Code::MetaLeft, 0x5B, "Win"),
    (NamedKey::Pause, Code::Pause, 0x13, "Pause"),
    (NamedKey::Escape, Code::Escape, 0x1B, "Esc"),
    (NamedKey::Space, Code::Space, 0x20, "Space"),
    (NamedKey::PageUp, Code::PageUp, 0x21, "Page Up"),
    (NamedKey::PageDown, Code::PageDown, 0x22, "Page Down"),
    (NamedKey::End, Code::End, 0x23, "End"),
    (NamedKey::Home, Code::Home, 0x24, "Home"),
    (NamedKey::ArrowLeft, Code::ArrowLeft, 0x25, "Left"),
    (NamedKey::ArrowUp, Code::ArrowUp, 0x26, "Up"),
    (NamedKey::ArrowRight, Code::ArrowRight, 0x27, "Right"),
    (NamedKey::ArrowDown, Code::ArrowDown, 0x28, "Down"),
    (NamedKey::PrintScreen, Code::PrintScreen, 0x2C, "PrtSc"),
    (NamedKey::Insert, Code::Insert, 0x2D, "Insert"),
    (NamedKey::Delete, Code::Delete, 0x2E, "Delete"),
    (NamedKey::ScrollLock, Code::ScrollLock, 0x91, "Scroll Lock"),
    (NamedKey::F1, Code::F1, 0x70, "F1"),
    (NamedKey::F2, Code::F2, 0x71, "F2"),
    (NamedKey::F3, Code::F3, 0x72, "F3"),
    (NamedKey::F4, Code::F4, 0x73, "F4"),
    (NamedKey::F5, Code::F5, 0x74, "F5"),
    (NamedKey::F6, Code::F6, 0x75, "F6"),
    (NamedKey::F7, Code::F7, 0x76, "F7"),
    (NamedKey::F8, Code::F8, 0x77, "F8"),
    (NamedKey::F9, Code::F9, 0x78, "F9"),
    (NamedKey::F10, Code::F10, 0x79, "F10"),
    (NamedKey::F11, Code::F11, 0x7A, "F11"),
    (NamedKey::F12, Code::F12, 0x7B, "F12"),
];

const DIGITS: [(KeyCode, Code); 10] = [
    (KeyCode::Digit0, Code::Digit0),
    (KeyCode::Digit1, Code::Digit1),
    (KeyCode::Digit2, Code::Digit2),
    (KeyCode::Digit3, Code::Digit3),
    (KeyCode::Digit4, Code::Digit4),
    (KeyCode::Digit5, Code::Digit5),
    (KeyCode::Digit6, Code::Digit6),
    (KeyCode::Digit7, Code::Digit7),
    (KeyCode::Digit8, Code::Digit8),
    (KeyCode::Digit9, Code::Digit9),
];

const LETTERS: [Code; 26] = [
    Code::KeyA,
    Code::KeyB,
    Code::KeyC,
    Code::KeyD,
    Code::KeyE,
    Code::KeyF,
    Code::KeyG,
    Code::KeyH,
    Code::KeyI,
    Code::KeyJ,
    Code::KeyK,
    Code::KeyL,
    Code::KeyM,
    Code::KeyN,
    Code::KeyO,
    Code::KeyP,
    Code::KeyQ,
    Code::KeyR,
    Code::KeyS,
    Code::KeyT,
    Code::KeyU,
    Code::KeyV,
    Code::KeyW,
    Code::KeyX,
    Code::KeyY,
    Code::KeyZ,
];

pub fn number(event: &KeyEvent) -> Option<u32> {
    // The upper row types other characters on many keyboards, such as the Czech one.
    if let PhysicalKey::Code(code) = event.physical_key
        && let Some(i) = DIGITS.iter().position(|d| d.0 == code)
    {
        return Some(0x30 + i as u32);
    }
    match event.key_without_modifiers() {
        Key::Named(key) => NAMED.iter().find(|n| n.0 == key).map(|n| n.2),
        Key::Character(c) => c.chars().next().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_uppercase().into()),
        _ => None,
    }
}

/// On Mac, Command does in the program what Ctrl does elsewhere, except when
/// the user is `choosing` a shortcut.
pub fn modifiers(m: ModifiersState, choosing: bool) -> u32 {
    let command = if cfg!(target_os = "macos") && !choosing { MOD_CONTROL } else { MOD_WIN };
    [(m.alt_key(), MOD_ALT), (m.control_key(), MOD_CONTROL), (m.shift_key(), MOD_SHIFT), (m.super_key(), command)]
        .iter()
        .filter(|(held, _)| *held)
        .fold(0, |all, (_, flag)| all | flag)
}

pub fn name(vk: u32) -> String {
    NAMED.iter().find(|n| n.2 == vk).map_or_else(|| format!("0x{vk:02X}"), |n| n.3.to_owned())
}

pub fn global(h: Hotkey) -> Option<global_hotkey::hotkey::HotKey> {
    let code = match h.vk {
        0x30..=0x39 => DIGITS[h.vk as usize - 0x30].1,
        0x41..=0x5A => LETTERS[h.vk as usize - 0x41],
        vk => NAMED.iter().find(|n| n.2 == vk)?.1,
    };
    let mut m = Modifiers::empty();
    for (flag, modifier) in [(MOD_ALT, Modifiers::ALT), (MOD_CONTROL, Modifiers::CONTROL), (MOD_SHIFT, Modifiers::SHIFT), (MOD_WIN, Modifiers::META)] {
        if h.modifiers & flag != 0 {
            m |= modifier;
        }
    }
    Some(global_hotkey::hotkey::HotKey::new(Some(m), code))
}

/// The shortcut registered with the system.
pub struct Registered {
    manager: Option<global_hotkey::GlobalHotKeyManager>,
    current: Option<global_hotkey::hotkey::HotKey>,
}

impl Registered {
    pub fn connect() -> Registered {
        global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(|e: global_hotkey::GlobalHotKeyEvent| {
            if e.state == global_hotkey::HotKeyState::Pressed {
                super::shell::send(crate::platform::Event::Hotkey);
            }
        }));
        Registered { manager: global_hotkey::GlobalHotKeyManager::new().ok(), current: None }
    }

    pub fn register(&mut self, h: Hotkey) -> bool {
        self.unregister();
        self.current = global(h).filter(|h| self.manager.as_ref().is_some_and(|m| m.register(*h).is_ok()));
        self.current.is_some()
    }

    pub fn unregister(&mut self) {
        if let (Some(m), Some(h)) = (&self.manager, self.current.take()) {
            let _ = m.unregister(h);
        }
    }

    pub fn is_free(&self, h: Hotkey) -> bool {
        let (Some(m), Some(h)) = (&self.manager, global(h)) else { return false };
        let free = m.register(h).is_ok();
        if free {
            let _ = m.unregister(h);
        }
        free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_that_can_be_chosen_can_be_registered() {
        for vk in (0x30..=0x39).chain(0x41..=0x5A).chain(0x70..=0x7B).chain([0x2C, 0x13]) {
            assert!(global(Hotkey { modifiers: MOD_CONTROL | MOD_WIN, vk }).is_some(), "{vk:x}");
        }
        assert_eq!(name(0x2D), "Insert");
    }
}
