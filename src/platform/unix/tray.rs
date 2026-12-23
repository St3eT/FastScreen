//! The icon near the clock and its menu.

use std::cell::RefCell;
use std::sync::Arc;

use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::shell::{Signal, send};
use crate::log::log;
use crate::platform::Event;
use crate::screenshot::decode;
use crate::tray::{Command, Entry};

pub use crate::platform::notify::notify;

const NORMAL: &[u8] = include_bytes!("../../../assets/tray.png");
const RECORDING: &[u8] = include_bytes!("../../../assets/tray-recording.png");

#[derive(Default)]
struct Tray {
    icon: Option<TrayIcon>,
    /// The system accepts the icon only once events are being delivered.
    ready: bool,
    recording: bool,
    entries: Vec<Entry>,
    commands: Vec<Command>,
}

thread_local! {
    static TRAY: RefCell<Tray> = RefCell::default();
}

fn picture(recording: bool) -> Option<Icon> {
    let image = decode(if recording { RECORDING } else { NORMAL }).ok()?;
    let mut rgba = image.bgra;
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    Icon::from_rgba(rgba, image.w, image.h).ok()
}

/// Called when the event loop starts.
pub fn start() {
    MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| {
        if let Ok(number) = e.id.0.parse() {
            send(Signal::Menu(number));
        }
    })));
    TrayIconEvent::set_event_handler(Some(|e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            send(Event::TrayClick);
        }
    }));
    let recording = TRAY.with_borrow_mut(|t| {
        t.ready = true;
        t.recording
    });
    show(recording);
}

/// Adds the icon or updates it. Red while recording.
pub fn show(recording: bool) {
    TRAY.with_borrow_mut(|t| {
        t.recording = recording;
        if !t.ready {
            return;
        }
        if let Some(icon) = &t.icon {
            let _ = icon.set_icon(picture(recording));
            return;
        }
        let mut b = TrayIconBuilder::new().with_tooltip("FastScreen").with_title(if cfg!(target_os = "linux") { "FastScreen" } else { "" });
        b = b.with_menu_on_left_click(false).with_menu(Box::new(build(&t.entries, &mut Vec::new())));
        if let Some(p) = picture(recording) {
            b = b.with_icon(p);
        }
        match b.build() {
            Ok(icon) => t.icon = Some(icon),
            Err(e) => log(&format!("icon near the clock: {e}")),
        }
    });
}

pub fn remove() {
    drop(TRAY.with_borrow_mut(|t| t.icon.take()));
}

/// Menus follow the system.
pub fn apply_menu_theme() {}

fn items(entries: &[Entry], commands: &mut Vec<Command>) -> Vec<Box<dyn IsMenuItem>> {
    let mut all: Vec<Box<dyn IsMenuItem>> = Vec::new();
    for e in entries {
        all.push(match e {
            Entry::Item { text, checked, command } => {
                let (id, text) = (commands.len().to_string(), text.replace('\t', "   "));
                commands.push(*command);
                if *checked { Box::new(CheckMenuItem::with_id(id, text, true, true, None)) } else { Box::new(MenuItem::with_id(id, text, true, None)) }
            }
            Entry::Submenu(text, inner) => {
                let menu = Submenu::new(text, true);
                for i in items(inner, commands) {
                    let _ = menu.append(&*i);
                }
                Box::new(menu)
            }
            Entry::Line => Box::new(PredefinedMenuItem::separator()),
        });
    }
    all
}

fn build(entries: &[Entry], commands: &mut Vec<Command>) -> Menu {
    let menu = Menu::new();
    for i in items(entries, commands) {
        let _ = menu.append(&*i);
    }
    menu
}

/// Here the system opens the menu by itself, so it only learns what is in it
/// now. The choice comes later, see [`command`].
pub fn popup(entries: &[Entry]) -> Option<Command> {
    TRAY.with_borrow_mut(|t| {
        if t.entries != entries {
            t.entries = entries.to_vec();
            t.commands.clear();
            let menu = build(entries, &mut t.commands);
            if let Some(icon) = &t.icon {
                icon.set_menu(Some(Box::new(menu)));
            }
        }
    });
    None
}

/// What the item with this number does.
pub fn command(number: usize) -> Option<Command> {
    TRAY.with_borrow(|t| t.commands.get(number).copied())
}
