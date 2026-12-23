//! Light and dark colours.

use std::sync::atomic::{AtomicU8, Ordering};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::w;

use crate::settings::ThemeChoice;

/// Colours as 0xRRGGBB.
#[derive(Debug, PartialEq, Eq)]
pub struct Palette {
    pub background: u32,
    /// Fields and buttons.
    pub surface: u32,
    pub hover: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub border: u32,
    pub danger: u32,
}

static LIGHT: Palette = Palette {
    background: 0xF7F7F8,
    surface: 0xFFFFFF,
    hover: 0xE9EAED,
    text: 0x1B1C1F,
    muted: 0x5F636B,
    accent: 0x1F62D0,
    on_accent: 0xFFFFFF,
    border: 0xCDD0D6,
    danger: 0xC4262E,
};

static DARK: Palette = Palette {
    background: 0x202124,
    surface: 0x2D2F33,
    hover: 0x3A3D42,
    text: 0xF1F2F4,
    muted: 0xA9ADB5,
    accent: 0x8AB4F8,
    on_accent: 0x10213D,
    border: 0x4A4D54,
    danger: 0xFF8A80,
};

static CHOICE: AtomicU8 = AtomicU8::new(ThemeChoice::System as u8);

/// Sets the theme for every window of the program.
pub fn set(choice: ThemeChoice) {
    CHOICE.store(choice as u8, Ordering::Relaxed);
}

fn chosen() -> ThemeChoice {
    match CHOICE.load(Ordering::Relaxed) {
        c if c == ThemeChoice::Light as u8 => ThemeChoice::Light,
        c if c == ThemeChoice::Dark as u8 => ThemeChoice::Dark,
        _ => ThemeChoice::System,
    }
}

pub fn current() -> &'static Palette {
    palette(chosen())
}

pub fn current_is_dark() -> bool {
    is_dark(chosen())
}

pub fn palette(choice: ThemeChoice) -> &'static Palette {
    if is_dark(choice) { &DARK } else { &LIGHT }
}

pub fn is_dark(choice: ThemeChoice) -> bool {
    match choice {
        ThemeChoice::Light => false,
        ThemeChoice::Dark => true,
        ThemeChoice::System => {
            let (mut value, mut size) = (1u32, 4u32);
            let status = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    None,
                    Some((&raw mut value).cast()),
                    Some(&mut size),
                )
            };
            status == ERROR_SUCCESS && value == 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: u32) -> f64 {
        let part = |shift: u32| {
            let v = f64::from(c >> shift & 0xFF) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for choice in [ThemeChoice::Light, ThemeChoice::Dark] {
            let p = palette(choice);
            for (name, text, under) in [
                ("text on background", p.text, p.background),
                ("text on surface", p.text, p.surface),
                ("text on hover", p.text, p.hover),
                ("muted on background", p.muted, p.background),
                ("text on accent", p.on_accent, p.accent),
                ("danger on background", p.danger, p.background),
            ] {
                assert!(contrast(text, under) >= 4.5, "{choice:?} {name}: {:.2}", contrast(text, under));
            }
        }
        assert!(is_dark(ThemeChoice::Dark) && !is_dark(ThemeChoice::Light));
    }
}
