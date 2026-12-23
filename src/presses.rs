//! Clicks and shortcuts painted into a video. Decides what is shown and how;
//! [`crate::platform::presses`] looks at the mouse and the keyboard.
//!
//! What somebody types must never get into a video, it could be a password.

use crate::settings::Hotkey;
use crate::timeline::SECOND;
use crate::ui::widgets::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

/// How long a circle fades after the button is released.
const FADE: i64 = SECOND * 2 / 5;
/// How long a shortcut stays after its key is released.
const STAY: i64 = SECOND * 3 / 2;

/// Which keys are held, by their Windows numbers.
pub type Held = [bool; 256];

/// The modifiers in `held`, or `None` when characters are being typed with them.
fn modifiers(held: &Held) -> Option<u32> {
    let any = |keys: &[usize]| keys.iter().any(|k| held[*k]);
    let names = [(MOD_CONTROL, &[0x11, 0xA2, 0xA3][..]), (MOD_ALT, &[0x12, 0xA4, 0xA5]), (MOD_SHIFT, &[0x10, 0xA0, 0xA1]), (MOD_WIN, &[0x5B, 0x5C])];
    let all: u32 = names.into_iter().filter(|(_, keys)| any(keys)).map(|(m, _)| m).sum();
    // Windows takes Ctrl with Alt as AltGr, which types characters such as @.
    (all & (MOD_CONTROL | MOD_ALT) != MOD_CONTROL | MOD_ALT).then_some(all)
}

/// Finds shortcuts among pressed keys.
pub struct Keys {
    before: Held,
    current: Option<Hotkey>,
}

impl Default for Keys {
    fn default() -> Self {
        // Whatever is held at the beginning is not a new press.
        Keys { before: [true; 256], current: None }
    }
}

impl Keys {
    /// The shortcut being held. Its key went down when the modifiers were
    /// already held, so a letter typed just before Ctrl does not count.
    pub fn look(&mut self, held: &Held) -> Option<Hotkey> {
        if self.current.is_some_and(|c| !held[c.vk as usize]) {
            self.current = None;
        }
        if let (Some(before), Some(now)) = (modifiers(&self.before), modifiers(held)) {
            let shortcut = |vk: u32| {
                // Alt with the numeric keypad types a character by its number.
                // Without NumLock the keypad sends arrows and their neighbours.
                let digit = matches!(vk, 0x60..=0x69 | 0x21..=0x28 | 0x2D | 0x2E | 0x0C) && before & now & !MOD_SHIFT == MOD_ALT;
                let h = Hotkey { modifiers: before & now, vk };
                (!digit && crate::hotkey::is_usable(h)).then_some(h)
            };
            let new = (8..=0xDF).filter(|vk| held[*vk as usize] && !self.before[*vk as usize]).find_map(shortcut);
            self.current = new.or(self.current);
        }
        self.before = *held;
        self.current
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Other,
}

struct Click {
    at: (f32, f32),
    button: Button,
    released: Option<i64>,
}

struct Shown {
    hotkey: Hotkey,
    times: u32,
    released: Option<i64>,
}

/// A circle to paint. `faded` goes from 0 while the button is held to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub at: (f32, f32),
    pub button: Button,
    pub faded: f32,
}

/// What is shown in the video just now.
#[derive(Default)]
pub struct Presses {
    clicks: Vec<Click>,
    shown: Option<Shown>,
    was: (Option<Button>, Option<Hotkey>),
}

impl Presses {
    pub fn look(&mut self, now: i64, mouse: (f32, f32), button: Option<Button>, shortcut: Option<Hotkey>) {
        if self.was.0 != button {
            self.clicks.iter_mut().filter(|c| c.released.is_none()).for_each(|c| c.released = Some(now));
            self.clicks.extend(button.map(|button| Click { at: mouse, button, released: None }));
        }
        self.clicks.iter_mut().filter(|c| c.released.is_none()).for_each(|c| c.at = mouse);
        self.clicks.retain(|c| c.released.is_none_or(|t| now - t < FADE));

        self.shown.take_if(|s| s.released.is_some_and(|t| now - t >= STAY));
        if self.was.1 != shortcut {
            if let Some(s) = &mut self.shown {
                s.released.get_or_insert(now);
            }
            if let Some(hotkey) = shortcut {
                let times = self.shown.as_ref().filter(|s| s.hotkey == hotkey).map_or(1, |s| s.times + 1);
                self.shown = Some(Shown { hotkey, times, released: None });
            }
        }
        self.was = (button, shortcut);
    }

    /// Forgets everything, for example while the recording is paused.
    pub fn clear(&mut self) {
        *self = Presses::default();
    }

    /// The button seen by the last look.
    pub fn button(&self) -> Option<Button> {
        self.was.0
    }

    pub fn is_empty(&self) -> bool {
        self.clicks.is_empty() && self.shown.is_none()
    }

    pub fn circles(&self, now: i64) -> impl Iterator<Item = Circle> {
        self.clicks.iter().map(move |c| {
            let faded = c.released.map_or(0.0, |t| ((now - t) as f32 / FADE as f32).clamp(0.0, 1.0));
            Circle { at: c.at, button: c.button, faded }
        })
    }

    pub fn label(&self) -> Option<String> {
        let s = self.shown.as_ref()?;
        let name = crate::hotkey::label_of(s.hotkey);
        Some(if s.times > 1 { format!("{name}  ×{}", s.times) } else { name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: usize = 0xA2;
    const ALT: usize = 0xA4;
    const ALT_GR: usize = 0xA5;
    const SHIFT: usize = 0xA0;
    const C: usize = 0x43;

    /// Shortcuts found while exactly these keys are held, one step after another.
    fn found(steps: &[&[usize]]) -> Vec<Option<(u32, u32)>> {
        let mut keys = Keys::default();
        keys.look(&[false; 256]);
        let look = |step: &&[usize]| {
            let mut held = [false; 256];
            step.iter().for_each(|k| held[*k] = true);
            keys.look(&held).map(|h| (h.modifiers, h.vk))
        };
        steps.iter().map(look).collect()
    }

    #[test]
    fn shortcuts_are_found_until_their_key_is_released() {
        let copy = Some((MOD_CONTROL, 0x43));
        assert_eq!(found(&[&[CTRL], &[CTRL, C], &[C], &[], &[]]), [None, copy, copy, None, None]);
        assert_eq!(found(&[&[CTRL, SHIFT], &[CTRL, SHIFT, C]])[1], Some((MOD_CONTROL | MOD_SHIFT, 0x43)));
        assert_eq!(found(&[&[0x74]]), [Some((0, 0x74))]); // F5
        assert_eq!(found(&[&[CTRL], &[CTRL, C], &[CTRL, C, 0x4B]])[2], Some((MOD_CONTROL, 0x4B)));
    }

    #[test]
    fn typing_is_never_shown() {
        let typing: [&[&[usize]]; 10] = [
            &[&[C], &[]],
            &[&[SHIFT], &[SHIFT, C], &[C]],
            // The last letter of a word is still held when Ctrl comes.
            &[&[C], &[C, CTRL], &[CTRL]],
            // Both seen at once, so which was first is not known.
            &[&[CTRL, C], &[CTRL, C]],
            // AltGr+V is @ on a Czech keyboard, in whatever order they are released.
            &[&[CTRL], &[CTRL, ALT_GR], &[CTRL, ALT_GR, 0x56], &[CTRL, 0x56], &[0x56]],
            &[&[CTRL, ALT_GR], &[CTRL, ALT_GR, 0x56], &[ALT_GR, 0x56], &[0x56]],
            // Windows takes Ctrl+Alt as AltGr, whichever of them it is.
            &[&[CTRL, ALT], &[CTRL, ALT, 0x56], &[ALT, 0x56]],
            &[&[0xA3, ALT_GR], &[0xA3, ALT_GR, 0x56]],
            // The numeric keypad without NumLock sends arrows.
            &[&[ALT], &[ALT, 0x27], &[ALT], &[ALT, 0x25]],
            // Alt+64 is @ everywhere.
            &[&[ALT], &[ALT, 0x66], &[ALT], &[ALT, 0x64]],
        ];
        for steps in typing {
            assert!(found(steps).iter().all(Option::is_none), "{steps:x?} gave {:x?}", found(steps));
        }
    }

    #[test]
    fn keys_held_from_the_beginning_do_not_count() {
        let mut held = [false; 256];
        held[CTRL] = true;
        held[C] = true;
        let mut keys = Keys::default();
        assert_eq!((keys.look(&held), keys.look(&held)), (None, None));
    }

    #[test]
    fn circle_follows_the_mouse_and_then_fades() {
        let mut p = Presses::default();
        p.look(0, (1.0, 1.0), Some(Button::Left), None);
        p.look(10, (5.0, 5.0), Some(Button::Left), None);
        assert_eq!(p.circles(10).collect::<Vec<_>>(), [Circle { at: (5.0, 5.0), button: Button::Left, faded: 0.0 }]);
        p.look(20, (9.0, 9.0), None, None);
        let c = p.circles(20 + FADE / 2).next().unwrap();
        assert_eq!((c.at, c.faded), ((5.0, 5.0), 0.5));
        p.look(20 + FADE, (9.0, 9.0), None, None);
        assert!(p.is_empty());
    }

    #[test]
    fn repeated_shortcut_is_counted_and_disappears() {
        let undo = Some(Hotkey { modifiers: MOD_CONTROL, vk: 0x5A });
        let mut p = Presses::default();
        let mut look = |t, h| {
            p.look(t, (0.0, 0.0), None, h);
            p.label()
        };
        assert_eq!(look(0, undo).as_deref(), Some("Ctrl+Z"));
        look(10, None);
        assert_eq!(look(20, undo).as_deref(), Some("Ctrl+Z  ×2"));
        look(30, None);
        assert!(look(29 + STAY, None).is_some());
        assert_eq!(look(30 + STAY, None), None);
        assert_eq!(look(40 + STAY, undo).as_deref(), Some("Ctrl+Z"));
    }
}
