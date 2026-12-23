//! Interface controls. The same `build` code runs once per input event, without
//! a canvas, and once per repaint, with one.

use windows::Win32::UI::Input::KeyboardAndMouse as kb;

use super::canvas::{Align, Canvas, Font, R, measure};
use super::theme::Palette;
use crate::hotkey::{is_usable, label_of};
use crate::i18n::t;
use crate::settings::Hotkey;

pub const VK_BACK: u32 = kb::VK_BACK.0 as u32;
pub const VK_TAB: u32 = kb::VK_TAB.0 as u32;
pub const VK_SPACE: u32 = kb::VK_SPACE.0 as u32;
pub const VK_RETURN: u32 = kb::VK_RETURN.0 as u32;
pub const VK_ESCAPE: u32 = kb::VK_ESCAPE.0 as u32;
pub const VK_UP: u32 = kb::VK_UP.0 as u32;
pub const VK_DOWN: u32 = kb::VK_DOWN.0 as u32;
pub const VK_LEFT: u32 = kb::VK_LEFT.0 as u32;
pub const VK_RIGHT: u32 = kb::VK_RIGHT.0 as u32;
pub const MOD_CONTROL: u32 = kb::MOD_CONTROL.0;
pub const MOD_SHIFT: u32 = kb::MOD_SHIFT.0;

/// Text size, row height and distances at 100 % scaling.
pub const TEXT: f32 = 13.0;
pub const ROW: f32 = 30.0;
pub const POPUP_GAP: f32 = 2.0;
const RADIUS: f32 = 4.0;

pub mod icons {
    pub const SAVE: char = '\u{E74E}';
    pub const COPY: char = '\u{E8C8}';
    pub const SETTINGS: char = '\u{E713}';
    pub const CLOSE: char = '\u{E711}';
    pub const PAUSE: char = '\u{E769}';
    pub const PLAY: char = '\u{E768}';
    pub const STOP: char = '\u{E71A}';
    pub const DELETE: char = '\u{E74D}';
    pub const DOWN: char = '\u{E70D}';
    pub const CHECK: char = '\u{E73E}';
    pub const UNDO: char = '\u{E7A7}';
    pub const RECORD: char = '\u{E7C8}';
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub vk: u32,
    pub modifiers: u32,
}

/// One input event.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub mouse: (f32, f32),
    /// The left button went down or up in this event.
    pub pressed: bool,
    pub released: bool,
    /// The left button is held.
    pub down: bool,
    pub right_pressed: bool,
    pub key: Option<Key>,
    /// A typed character, after the key that made it.
    pub typed: Option<char>,
    pub timer: bool,
}

struct Popup {
    id: u32,
    rect: R,
    /// Height of one item.
    row: f32,
    pressed: Option<usize>,
}

/// What the controls remember between events.
#[derive(Default)]
pub struct UiState {
    active: Option<u32>,
    focus: Option<u32>,
    /// Focus is only drawn once the keyboard was used.
    show_focus: bool,
    popup: Option<Popup>,
    picked: Option<(u32, usize)>,
    listening: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Normal,
    Primary,
    Danger,
    /// No frame until hovered, for toolbars.
    Flat,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    Cross,
    Move,
    SizeWE,
    SizeNS,
    SizeNWSE,
    SizeNESW,
}

pub struct Ui<'a> {
    state: &'a mut UiState,
    pub canvas: Option<&'a Canvas>,
    pub input: Input,
    pub palette: &'static Palette,
    pub scale: f32,
    /// The whole window.
    pub area: R,
    pub pointer: Pointer,
    /// Ask the window to close, or to follow the mouse.
    pub close: bool,
    pub drag_window: bool,
    /// Whether the mouse is over any control.
    pub over_control: bool,
    next_id: u32,
    order: Vec<u32>,
    list: Option<(R, Vec<String>, usize)>,
    list_mouse: (f32, f32),
}

const AWAY: (f32, f32) = (-1e6, -1e6);

impl UiState {
    /// The window lost the keyboard.
    pub fn stop_listening(&mut self) {
        self.listening = None;
    }
}

impl<'a> Ui<'a> {
    pub fn new(state: &'a mut UiState, canvas: Option<&'a Canvas>, mut input: Input, palette: &'static Palette, scale: f32, area: R) -> Self {
        let list_mouse = input.mouse;
        let mut over = false;
        // An open list sits on top of everything and takes the mouse first.
        if let Some(p) = &mut state.popup {
            let inside = p.rect.contains(input.mouse);
            let row = inside.then(|| ((input.mouse.1 - p.rect.y) / p.row) as usize);
            let (pressed, released) = (input.pressed, input.released);
            input.pressed = false;
            input.released = false;
            over = inside;
            if inside {
                input.mouse = AWAY;
            }
            if pressed && inside {
                p.pressed = row;
            } else if pressed {
                state.popup = None;
            } else if released && let Some(row) = row.filter(|r| p.pressed == Some(*r)) {
                state.picked = Some((p.id, row));
                state.popup = None;
            }
        }
        let pointer = if over { Pointer::Hand } else { Pointer::Arrow };
        Self {
            state,
            canvas,
            input,
            palette,
            scale,
            area,
            pointer,
            close: false,
            drag_window: false,
            over_control: over,
            next_id: 0,
            order: Vec::new(),
            list: None,
            list_mouse,
        }
    }

    /// `v` at the window's scaling.
    pub fn s(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    /// Takes the pressed key if it is `vk`.
    pub fn take_key(&mut self, vk: u32, modifiers: u32) -> bool {
        let hit = self.input.key.is_some_and(|k| k.vk == vk && k.modifiers == modifiers);
        if hit {
            self.input.key = None;
        }
        hit
    }

    /// Whether a shortcut field waits for its keys.
    pub fn is_listening(&self) -> bool {
        self.state.listening.is_some()
    }

    /// Draws the open list and moves the focus. Call last.
    pub fn end(&mut self) {
        if let Some(k) = self.input.key.filter(|k| k.vk == VK_TAB) {
            let n = self.order.len();
            let at = self.order.iter().position(|id| Some(*id) == self.state.focus);
            if n > 0 {
                let next = match (at, k.modifiers & MOD_SHIFT != 0) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.state.focus = Some(self.order[next]);
                self.state.show_focus = true;
                self.state.popup = None;
            }
        }
        if self.input.released {
            self.state.active = None;
        }
        // The field is not shown any more.
        if self.state.listening.is_some_and(|id| !self.order.contains(&id)) {
            self.state.listening = None;
        }
        if let (Some(c), Some((rect, items, chosen))) = (self.canvas, self.list.take()) {
            let p = self.palette;
            c.fill_round(rect, self.s(RADIUS), p.surface);
            let row = ROW * self.scale;
            for (i, item) in items.iter().enumerate() {
                let r = R::new(rect.x, rect.y + i as f32 * row, rect.w, row);
                if r.contains(self.list_mouse) {
                    c.fill_round(r.inset(self.s(2.0)), self.s(RADIUS), p.hover);
                }
                let text = R { x: r.x + self.s(10.0), w: r.w - self.s(20.0), ..r };
                let font = if i == chosen { Font::Bold } else { Font::Text };
                c.text(text, item, font, self.s(TEXT), Align::Left, p.text);
            }
            c.stroke_round(rect, self.s(RADIUS), self.s(1.0), p.border);
        }
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Click and focus handling shared by all controls. Returns (hovered, clicked, focused).
    fn control(&mut self, id: u32, r: R) -> (bool, bool, bool) {
        self.order.push(id);
        let hover = r.contains(self.input.mouse);
        if hover {
            self.over_control = true;
            self.pointer = Pointer::Hand;
        }
        if hover && self.input.pressed {
            self.state.active = Some(id);
            self.state.focus = Some(id);
            self.state.show_focus = false;
        }
        let focused = self.state.focus == Some(id);
        let mut clicked = hover && self.input.released && self.state.active == Some(id);
        // Enter belongs to the window unless the keyboard brought the focus here.
        let enter = self.state.show_focus;
        if focused && self.state.listening.is_none() && (self.take_key(VK_SPACE, 0) || enter && self.take_key(VK_RETURN, 0)) {
            clicked = true;
        }
        (hover, clicked, focused && self.state.show_focus)
    }

    fn focus_ring(&self, r: R) {
        if let Some(c) = self.canvas {
            c.stroke_round(r.inset(-self.s(2.0)), self.s(RADIUS + 2.0), self.s(2.0), self.palette.accent);
        }
    }

    pub fn label(&self, r: R, text: &str) {
        self.text(r, text, Font::Text, Align::Left, self.palette.text);
    }

    pub fn text(&self, r: R, text: &str, font: Font, align: Align, color: u32) {
        if let Some(c) = self.canvas {
            c.text(r, text, font, self.s(TEXT), align, color);
        }
    }

    pub fn button(&mut self, r: R, label: &str, kind: ButtonKind) -> bool {
        self.icon_button(r, None, label, kind)
    }

    /// Width a button needs for its icon and text.
    pub fn button_width(&self, icon: bool, label: &str) -> f32 {
        let text = if label.is_empty() { 0.0 } else { measure(label, Font::Text, self.s(TEXT), None).0 };
        let gap = if icon && !label.is_empty() { self.s(8.0) } else { 0.0 };
        text + gap + if icon { self.s(16.0) } else { 0.0 } + self.s(20.0)
    }

    pub fn icon_button(&mut self, r: R, icon: Option<(char, u32)>, label: &str, kind: ButtonKind) -> bool {
        let id = self.id();
        let disabled = kind == ButtonKind::Disabled;
        let (hover, clicked, focused) = if disabled { (false, false, false) } else { self.control(id, r) };
        if disabled && r.contains(self.input.mouse) {
            self.over_control = true;
        }
        if let Some(c) = self.canvas {
            let p = self.palette;
            let (fill, text) = match kind {
                ButtonKind::Primary => (Some(p.accent), p.on_accent),
                ButtonKind::Danger => (Some(if hover { p.hover } else { p.surface }), p.danger),
                ButtonKind::Normal => (Some(if hover { p.hover } else { p.surface }), p.text),
                ButtonKind::Flat => (hover.then_some(p.hover), p.text),
                ButtonKind::Disabled => (None, p.muted),
            };
            if let Some(fill) = fill {
                c.fill_round(r, self.s(RADIUS), fill);
            }
            if matches!(kind, ButtonKind::Normal | ButtonKind::Danger) {
                c.stroke_round(r, self.s(RADIUS), self.s(1.0), p.border);
            }
            match icon {
                Some((glyph, tint)) => {
                    let tint = if disabled { p.muted } else { tint };
                    let content = self.button_width(true, label) - self.s(20.0);
                    let x = r.x + (r.w - content) / 2.0;
                    c.icon(R { x, w: self.s(16.0), ..r }, glyph, self.s(15.0), tint);
                    let x = x + self.s(24.0);
                    c.text(R { x, w: (r.right() - x).max(0.0), ..r }, label, Font::Text, self.s(TEXT), Align::Left, text);
                }
                None => c.text(r, label, Font::Text, self.s(TEXT), Align::Center, text),
            }
        }
        if focused {
            self.focus_ring(r);
        }
        clicked
    }

    pub fn checkbox(&mut self, r: R, label: &str, on: &mut bool) -> bool {
        let id = self.id();
        let (hover, clicked, focused) = self.control(id, r);
        if clicked {
            *on = !*on;
        }
        let side = self.s(18.0);
        let square = R::new(r.x, r.y + ((r.h - side) / 2.0).round(), side, side);
        if let Some(c) = self.canvas {
            let p = self.palette;
            if *on {
                c.fill_round(square, self.s(RADIUS), p.accent);
                c.icon(square, icons::CHECK, self.s(12.0), p.on_accent);
            } else {
                c.fill_round(square, self.s(RADIUS), if hover { p.hover } else { p.surface });
                c.stroke_round(square, self.s(RADIUS), self.s(1.0), p.muted);
            }
            let x = square.right() + self.s(8.0);
            c.text(R { x, w: r.right() - x, ..r }, label, Font::Text, self.s(TEXT), Align::Left, p.text);
        }
        if focused {
            self.focus_ring(square);
        }
        clicked
    }

    pub fn dropdown(&mut self, r: R, items: &[String], chosen: &mut usize) -> bool {
        let id = self.id();
        let before = *chosen;
        if let Some((_, row)) = self.state.picked.filter(|(from, _)| *from == id) {
            self.state.picked = None;
            *chosen = row.min(items.len().saturating_sub(1));
        }
        let (hover, clicked, focused) = self.control(id, r);
        if clicked {
            let row = ROW * self.scale;
            let height = row * items.len() as f32;
            let below = r.bottom() + self.s(POPUP_GAP);
            let y = if below + height <= self.area.bottom() { below } else { (self.area.bottom() - height).max(self.area.y) };
            self.state.popup = Some(Popup { id, rect: R::new(r.x, y, r.w, height), row, pressed: None });
        }
        if self.state.focus == Some(id) {
            if self.take_key(VK_DOWN, 0) {
                *chosen = (*chosen + 1).min(items.len().saturating_sub(1));
            }
            if self.take_key(VK_UP, 0) {
                *chosen = chosen.saturating_sub(1);
            }
        }
        if let Some(p) = self.state.popup.as_ref().filter(|p| p.id == id) {
            self.list = Some((p.rect, items.to_vec(), *chosen));
        }
        self.field(r, items.get(*chosen).map_or("", String::as_str), hover, focused, Some(icons::DOWN));
        *chosen != before
    }

    /// Read-only value in a frame.
    pub fn value_box(&self, r: R, text: &str) {
        self.field(r, text, false, false, None);
    }

    fn field(&self, r: R, text: &str, hover: bool, focused: bool, icon: Option<char>) {
        if let Some(c) = self.canvas {
            let p = self.palette;
            c.fill_round(r, self.s(RADIUS), if hover { p.hover } else { p.surface });
            c.stroke_round(r, self.s(RADIUS), self.s(1.0), p.border);
            let side = if icon.is_some() { self.s(26.0) } else { self.s(8.0) };
            c.text(R { x: r.x + self.s(10.0), w: r.w - self.s(10.0) - side, ..r }, text, Font::Text, self.s(TEXT), Align::Left, p.text);
            if let Some(icon) = icon {
                c.icon(R { x: r.right() - side, w: side, ..r }, icon, self.s(10.0), p.muted);
            }
        }
        if focused {
            self.focus_ring(r);
        }
    }

    pub fn slider(&mut self, r: R, value: &mut i32, min: i32, max: i32, enabled: bool) -> bool {
        let id = self.id();
        let before = *value;
        let mut focused = false;
        if enabled {
            focused = self.control(id, r).2;
            if self.state.active == Some(id) && self.input.down {
                let part = ((self.input.mouse.0 - r.x) / r.w).clamp(0.0, 1.0);
                *value = (min as f32 + part * (max - min) as f32).round_ties_even() as i32;
            }
            if self.state.focus == Some(id) {
                if self.take_key(VK_RIGHT, 0) || self.take_key(VK_UP, 0) {
                    *value = (*value + 1).min(max);
                }
                if self.take_key(VK_LEFT, 0) || self.take_key(VK_DOWN, 0) {
                    *value = (*value - 1).max(min);
                }
            }
        }
        if let Some(c) = self.canvas {
            let p = self.palette;
            let tint = if enabled { p.accent } else { p.border };
            let h = self.s(4.0);
            let track = R::new(r.x, r.y + ((r.h - h) / 2.0).round(), r.w, h);
            let at = r.w * (*value - min) as f32 / (max - min) as f32;
            c.fill_round(track, h / 2.0, p.border);
            c.fill_round(R { w: at, ..track }, h / 2.0, tint);
            let knob = self.s(16.0);
            c.fill_round(R::new(r.x + at - knob / 2.0, r.y + (r.h - knob) / 2.0, knob, knob), knob / 2.0, tint);
        }
        if focused {
            self.focus_ring(r);
        }
        *value != before
    }

    pub fn tabs(&mut self, r: R, labels: &[&str], chosen: &mut usize) {
        let mut x = r.x;
        for (i, label) in labels.iter().enumerate() {
            let font = if i == *chosen { Font::Bold } else { Font::Text };
            // Room for the bold text, so tabs do not move when chosen.
            let w = measure(label, Font::Bold, self.s(TEXT), None).0 + self.s(24.0);
            let tab = R { x, w, ..r };
            let id = self.id();
            let (hover, clicked, focused) = self.control(id, tab);
            if clicked {
                *chosen = i;
                self.state.popup = None;
            }
            if let Some(c) = self.canvas {
                let p = self.palette;
                if hover {
                    c.fill_round(tab.inset(self.s(3.0)), self.s(RADIUS), p.hover);
                }
                c.text(tab, label, font, self.s(TEXT), Align::Center, if i == *chosen { p.text } else { p.muted });
                if i == *chosen {
                    c.fill(R::new(tab.x + self.s(10.0), tab.bottom() - self.s(2.0), tab.w - self.s(20.0), self.s(2.0)), p.accent, 1.0);
                }
            }
            if focused {
                self.focus_ring(tab.inset(self.s(3.0)));
            }
            x += w;
        }
    }

    /// Shows a shortcut; after a click it waits for a new one. Escape keeps the old.
    pub fn hotkey_field(&mut self, r: R, hotkey: &mut Hotkey) -> bool {
        let id = self.id();
        let (hover, clicked, focused) = self.control(id, r);
        let mut changed = false;
        if self.state.listening == Some(id) {
            if self.input.pressed && !hover {
                self.state.listening = None;
            } else if let Some(k) = self.input.key.take() {
                let new = Hotkey { modifiers: k.modifiers, vk: k.vk };
                if k.vk == VK_ESCAPE {
                    self.state.listening = None;
                } else if is_usable(new) {
                    *hotkey = new;
                    changed = true;
                    self.state.listening = None;
                }
            }
        } else if clicked {
            self.state.listening = Some(id);
        }
        let listening = self.state.listening == Some(id);
        let text = if listening { t("hotkey_press").to_owned() } else { label_of(*hotkey) };
        self.field(r, &text, hover, focused || listening, None);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ThemeChoice;
    use crate::ui::theme::palette;

    const AREA: R = R { x: 0.0, y: 0.0, w: 400.0, h: 300.0 };
    const BOX: R = R { x: 10.0, y: 10.0, w: 100.0, h: 30.0 };

    /// Runs one input pass.
    fn pass<T>(state: &mut UiState, input: Input, f: impl FnOnce(&mut Ui) -> T) -> T {
        let mut ui = Ui::new(state, None, input, palette(ThemeChoice::Light), 1.0, AREA);
        let r = f(&mut ui);
        ui.end();
        r
    }

    fn press(x: f32, y: f32) -> Input {
        Input { mouse: (x, y), pressed: true, down: true, ..Default::default() }
    }

    fn release(x: f32, y: f32) -> Input {
        Input { mouse: (x, y), released: true, ..Default::default() }
    }

    fn key(vk: u32, modifiers: u32) -> Input {
        Input { key: Some(Key { vk, modifiers }), mouse: (-1.0, -1.0), ..Default::default() }
    }

    #[test]
    fn button_needs_press_and_release_on_itself() {
        let mut s = UiState::default();
        let b = |ui: &mut Ui| ui.button(BOX, "x", ButtonKind::Normal);
        assert!(!pass(&mut s, press(20.0, 20.0), b));
        assert!(pass(&mut s, release(20.0, 20.0), b));
        assert!(!pass(&mut s, press(20.0, 20.0), b));
        assert!(!pass(&mut s, release(300.0, 20.0), b));
        assert!(!pass(&mut s, press(300.0, 20.0), b));
        assert!(!pass(&mut s, release(20.0, 20.0), b));
    }

    #[test]
    fn disabled_button_does_nothing() {
        let mut s = UiState::default();
        let b = |ui: &mut Ui| ui.button(BOX, "x", ButtonKind::Disabled);
        pass(&mut s, press(20.0, 20.0), b);
        assert!(!pass(&mut s, release(20.0, 20.0), b));
    }

    #[test]
    fn tab_moves_focus_and_space_activates() {
        let mut s = UiState::default();
        let mut on = [false, false];
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| {
                ui.checkbox(BOX, "a", &mut on[0]);
                ui.checkbox(R { y: 50.0, ..BOX }, "b", &mut on[1]);
            });
            on
        };
        run(key(VK_TAB, 0));
        run(key(VK_TAB, 0));
        assert_eq!(run(key(VK_SPACE, 0)), [false, true]);
        run(key(VK_TAB, MOD_SHIFT));
        assert_eq!(run(key(VK_SPACE, 0)), [true, true]);
    }

    #[test]
    fn dropdown_picks_an_item_and_shields_what_is_under_it() {
        let mut s = UiState::default();
        let items = ["one".to_owned(), "two".to_owned(), "three".to_owned()];
        let mut chosen = 0;
        let mut clicked_under = false;
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| {
                ui.dropdown(BOX, &items, &mut chosen);
                clicked_under |= ui.button(R { y: 42.0, h: 200.0, ..BOX }, "under", ButtonKind::Normal);
            });
            (chosen, clicked_under)
        };
        run(press(20.0, 20.0));
        run(release(20.0, 20.0));
        // The list starts right below the field; the second row is one row down.
        let y = BOX.bottom() + POPUP_GAP + ROW * 1.5;
        run(press(20.0, y));
        assert_eq!(run(release(20.0, y)), (1, false));
        // Closed again: the same place now belongs to the button.
        run(press(20.0, y));
        assert_eq!(run(release(20.0, y)), (1, true));
    }

    #[test]
    fn dropdown_follows_arrow_keys_and_stops_at_the_ends() {
        let mut s = UiState::default();
        let items = ["one".to_owned(), "two".to_owned()];
        let mut chosen = 0;
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| ui.dropdown(BOX, &items, &mut chosen));
            chosen
        };
        run(key(VK_TAB, 0));
        assert_eq!(run(key(VK_DOWN, 0)), 1);
        assert_eq!(run(key(VK_DOWN, 0)), 1);
        assert_eq!(run(key(VK_UP, 0)), 0);
    }

    #[test]
    fn slider_drags_past_its_ends_safely() {
        let mut s = UiState::default();
        let mut v = 90;
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| ui.slider(BOX, &mut v, 1, 100, true));
            v
        };
        assert_eq!(run(press(60.0, 25.0)), 50);
        assert_eq!(run(Input { mouse: (900.0, 0.0), down: true, ..Default::default() }), 100);
        assert_eq!(run(Input { mouse: (-900.0, 0.0), down: true, ..Default::default() }), 1);
        run(release(-900.0, 0.0));
        assert_eq!(run(Input { mouse: (60.0, 25.0), ..Default::default() }), 1);
    }

    #[test]
    fn hotkey_field_takes_a_combination() {
        let mut s = UiState::default();
        let mut hk = Hotkey { modifiers: 0, vk: 0x2C };
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| ui.hotkey_field(BOX, &mut hk));
            hk
        };
        run(press(20.0, 20.0));
        run(release(20.0, 20.0));
        // Modifiers alone and a bare letter are not a hotkey.
        assert_eq!(run(key(0x11, MOD_CONTROL)).vk, 0x2C);
        assert_eq!(run(key(0x53, 0)).vk, 0x2C);
        assert_eq!(run(key(0x53, MOD_CONTROL | MOD_SHIFT)), Hotkey { modifiers: 6, vk: 0x53 });
        // Not listening any more.
        assert_eq!(run(key(0x44, MOD_CONTROL)), Hotkey { modifiers: 6, vk: 0x53 });
    }

    #[test]
    fn dropdown_picks_the_drawn_row_when_the_view_sets_its_own_scale() {
        let mut s = UiState::default();
        let items = ["one".to_owned(), "two".to_owned(), "three".to_owned()];
        let mut chosen = 0;
        let mut run = |input: Input| {
            pass(&mut s, input, |ui| {
                ui.scale = 1.5;
                ui.dropdown(BOX, &items, &mut chosen);
            });
            chosen
        };
        run(press(20.0, 20.0));
        run(release(20.0, 20.0));
        let y = BOX.bottom() + POPUP_GAP * 1.5 + ROW * 1.5 * 1.5;
        run(press(20.0, y));
        assert_eq!(run(release(20.0, y)), 1);
    }

    #[test]
    fn enter_is_left_to_the_window_after_a_mouse_click() {
        let mut s = UiState::default();
        let mut on = false;
        let mut run = |input: Input| {
            let enter = pass(&mut s, input, |ui| {
                ui.checkbox(BOX, "a", &mut on);
                ui.take_key(VK_RETURN, 0)
            });
            (on, enter)
        };
        run(press(20.0, 20.0));
        assert_eq!(run(release(20.0, 20.0)), (true, false));
        assert_eq!(run(key(VK_RETURN, 0)), (true, true));
    }

    #[test]
    fn hidden_hotkey_field_stops_listening() {
        let mut s = UiState::default();
        let mut hk = Hotkey { modifiers: 0, vk: 0x2C };
        pass(&mut s, press(20.0, 20.0), |ui| ui.hotkey_field(BOX, &mut hk));
        pass(&mut s, release(20.0, 20.0), |ui| ui.hotkey_field(BOX, &mut hk));
        assert!(s.listening.is_some());
        pass(&mut s, Input::default(), |_| ());
        assert!(s.listening.is_none());
    }
}
