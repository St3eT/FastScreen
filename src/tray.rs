//! What the menu of the icon near the clock offers.

use crate::hotkey::label_of;
use crate::i18n::{Lang, t, tf};
use crate::platform::clip;
use crate::platform::install::is_installed;
use crate::settings::{Settings, ThemeChoice};

pub use crate::platform::tray::{apply_menu_theme, notify, popup, remove, show};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select,
    SelectAgain,
    OpenImages,
    OpenVideos,
    EditVideo,
    Settings,
    Language(Option<Lang>),
    Theme(ThemeChoice),
    Autostart,
    Update,
    Uninstall,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item { text: String, checked: bool, command: Command },
    Submenu(&'static str, Vec<Entry>),
    Line,
}

fn item(text: impl Into<String>, command: Command) -> Entry {
    checked(text, false, command)
}

fn checked(text: impl Into<String>, checked: bool, command: Command) -> Entry {
    Entry::Item { text: text.into(), checked, command }
}

/// A shortcut follows its text after a tab. `update` is the version waiting to be installed.
pub fn menu(settings: &Settings, autostart: bool, update: Option<&str>) -> Vec<Entry> {
    let language = settings.language.as_deref();
    let mut languages = vec![checked(t("by_windows"), language.is_none(), Command::Language(None))];
    languages.extend(Lang::ALL.map(|l| checked(l.native_name(), language == Some(l.code()), Command::Language(Some(l)))));
    let themes = [(ThemeChoice::System, t("by_windows")), (ThemeChoice::Light, t("theme_light")), (ThemeChoice::Dark, t("theme_dark"))];
    let mut menu = vec![
        item(format!("{}\t{}", t("menu_select"), label_of(settings.hotkey)), Command::Select),
        item(format!("{}\t2× {}", t("menu_again"), label_of(settings.hotkey)), Command::SelectAgain),
        Entry::Line,
        item(t("menu_images"), Command::OpenImages),
        item(t("menu_videos"), Command::OpenVideos),
        Entry::Line,
        item(t("menu_settings"), Command::Settings),
        Entry::Submenu(t("menu_language"), languages),
        Entry::Submenu(t("menu_theme"), themes.map(|(choice, name)| checked(name, settings.theme == choice, Command::Theme(choice))).into()),
        checked(t("menu_autostart"), autostart, Command::Autostart),
        Entry::Line,
    ];
    if clip::AVAILABLE {
        menu.insert(5, item(t("menu_edit"), Command::EditVideo));
    }
    if let Some(version) = update {
        menu.push(item(tf("menu_update", &[("version", version)]), Command::Update));
    }
    if is_installed() {
        menu.push(item(t("menu_uninstall"), Command::Uninstall));
    }
    menu.push(item(t("menu_quit"), Command::Quit));
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(menu: &[Entry]) -> Vec<Command> {
        menu.iter()
            .flat_map(|e| match e {
                Entry::Item { command, .. } => vec![*command],
                Entry::Submenu(_, inner) => commands(inner),
                Entry::Line => vec![],
            })
            .collect()
    }

    #[test]
    fn update_is_offered_only_when_one_waits() {
        let s = Settings::default();
        assert!(!commands(&menu(&s, false, None)).contains(&Command::Update));
        let all = commands(&menu(&s, false, Some("2.0.0")));
        assert!(all.contains(&Command::Update));
        assert_eq!((all.first(), all.last()), (Some(&Command::Select), Some(&Command::Quit)));
        assert_eq!(all.iter().filter(|c| matches!(c, Command::Language(_))).count(), Lang::ALL.len() + 1);
    }
}
