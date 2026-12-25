//! User settings, stored as TOML. One bad value never discards the others.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::geometry::Rect;

/// A setting stored as one of a few words.
macro_rules! word_enum {
    ($name:ident { $first:ident = $fw:literal $(, $rest:ident = $rw:literal)* }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name { #[default] $first $(, $rest)* }
        impl $name {
            fn word(self) -> &'static str {
                match self { Self::$first => $fw $(, Self::$rest => $rw)* }
            }
            fn parse(s: &str) -> Self {
                match s { $($rw => Self::$rest,)* _ => Self::$first }
            }
        }
    };
}

word_enum!(Quality { Small = "small", High = "high" });
word_enum!(ImageFormat { Png = "png", Jpeg = "jpeg" });
word_enum!(ThemeChoice { System = "system", Light = "light", Dark = "dark" });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordOptions {
    pub quality: Quality,
    pub fps: u32,
    pub system_audio: bool,
    /// Device id, `None` when the microphone is off.
    pub microphone: Option<String>,
    /// Device id, `None` when the camera is off.
    pub camera: Option<String>,
    pub cursor: bool,
    /// Paint clicks and shortcuts into the video. Chosen for one recording and
    /// never saved, so that it is not left on by mistake.
    pub presses: bool,
    /// Seconds, 0 or 3.
    pub countdown: u32,
    /// Open the editor when the recording is finished.
    pub edit: bool,
}

impl Default for RecordOptions {
    fn default() -> Self {
        Self { quality: Quality::Small, fps: 30, system_audio: true, microphone: None, camera: None, cursor: true, presses: false, countdown: 0, edit: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// `MOD_ALT` 1, `MOD_CONTROL` 2, `MOD_SHIFT` 4, `MOD_WIN` 8.
    pub modifiers: u32,
    pub vk: u32,
}

impl Default for Hotkey {
    fn default() -> Self {
        // Cmd+Shift+2, because Macs have no PrtSc, else PrtSc.
        if cfg!(target_os = "macos") { Self { modifiers: 12, vk: 0x32 } } else { Self { modifiers: 0, vk: 0x2C } }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `None` follows Windows.
    pub language: Option<String>,
    pub theme: ThemeChoice,
    pub hotkey: Hotkey,
    pub image_format: ImageFormat,
    pub jpeg_quality: u8,
    /// `None` means Pictures\FastScreen and Videos\FastScreen.
    pub image_dir: Option<PathBuf>,
    pub video_dir: Option<PathBuf>,
    pub record: RecordOptions,
    /// Which of the drawing colours was used last.
    pub draw_color: usize,
    pub draw_size: usize,
    /// Text repeated over every picture.
    pub watermark: bool,
    pub watermark_text: String,
    /// The area used last, in screen pixels.
    pub last_area: Option<Rect>,
    /// Look for new versions on GitHub and download them.
    pub updates: bool,
    /// When GitHub was last asked with success, see [`crate::update::stamp`].
    pub update_checked: Option<String>,
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: ThemeChoice::System,
            hotkey: Hotkey::default(),
            image_format: ImageFormat::Png,
            jpeg_quality: 90,
            image_dir: None,
            video_dir: None,
            record: RecordOptions::default(),
            draw_color: 0,
            draw_size: 0,
            watermark: false,
            watermark_text: String::new(),
            last_area: None,
            updates: true,
            update_checked: None,
            first_run_done: false,
        }
    }
}

impl Settings {
    /// These settings with only the values that differ between `before` and `after`.
    pub fn with_changes(&self, before: &Settings, after: &Settings) -> Settings {
        let mut s = self.clone();
        macro_rules! apply {
            ($($($field:ident).+),* $(,)?) => {
                $(if before.$($field).+ != after.$($field).+ {
                    s.$($field).+ = after.$($field).+.clone();
                })*
            };
        }
        apply!(
            language, theme, hotkey, image_format, jpeg_quality, image_dir, video_dir, draw_color, draw_size, watermark, watermark_text, updates, first_run_done,
            record.quality, record.fps, record.system_audio, record.microphone, record.camera, record.cursor, record.countdown, record.edit,
        );
        s
    }
}

fn text(t: &Table, key: &str) -> Option<String> {
    t.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn int(t: &Table, key: &str) -> Option<i64> {
    t.get(key).and_then(Value::as_integer)
}

fn flag(t: &Table, key: &str, default: bool) -> bool {
    t.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn area(t: &Table) -> Option<Rect> {
    let numbers = t.get("last_area")?.as_array()?.iter().map(|v| i32::try_from(v.as_integer()?).ok());
    let [x, y, w, h] = numbers.collect::<Option<Vec<_>>>()?.try_into().ok()?;
    // Far outside of any desktop, so that nothing can overflow later.
    let sane = [x, y].iter().all(|v| v.abs() < 1 << 20) && [w, h].iter().all(|v| (1..1 << 20).contains(v));
    sane.then_some(Rect { x, y, w, h })
}

pub fn load(path: &Path) -> Settings {
    let Ok(bytes) = fs::read(path) else { return Settings::default() };
    let Some(t) = String::from_utf8(bytes).ok().and_then(|s| s.parse::<Table>().ok()) else {
        let _ = fs::rename(path, path.with_extension("toml.bad"));
        return Settings::default();
    };
    let d = Settings::default();
    let empty = Table::new();
    let rec = t.get("record").and_then(Value::as_table).unwrap_or(&empty);
    let hotkey = match (int(&t, "hotkey_modifiers"), int(&t, "hotkey_key")) {
        (Some(m @ 0..=15), Some(k @ 1..=254)) => Hotkey { modifiers: m as u32, vk: k as u32 },
        _ => d.hotkey,
    };
    Settings {
        language: text(&t, "language"),
        theme: ThemeChoice::parse(&text(&t, "theme").unwrap_or_default()),
        hotkey,
        image_format: ImageFormat::parse(&text(&t, "image_format").unwrap_or_default()),
        jpeg_quality: int(&t, "jpeg_quality").map_or(d.jpeg_quality, |q| q.clamp(1, 100) as u8),
        image_dir: text(&t, "image_dir").map(Into::into),
        video_dir: text(&t, "video_dir").map(Into::into),
        record: RecordOptions {
            quality: Quality::parse(&text(rec, "quality").unwrap_or_default()),
            fps: if int(rec, "fps") == Some(60) { 60 } else { 30 },
            system_audio: flag(rec, "system_audio", d.record.system_audio),
            microphone: text(rec, "microphone"),
            camera: text(rec, "camera"),
            cursor: flag(rec, "cursor", d.record.cursor),
            presses: false,
            countdown: if int(rec, "countdown") == Some(3) { 3 } else { 0 },
            edit: flag(rec, "edit", d.record.edit),
        },
        draw_color: int(&t, "draw_color").filter(|c| (0..6).contains(c)).unwrap_or(0) as usize,
        draw_size: int(&t, "draw_size").filter(|c| (0..3).contains(c)).unwrap_or(0) as usize,
        watermark: flag(&t, "watermark", false),
        watermark_text: text(&t, "watermark_text").unwrap_or_default(),
        last_area: area(&t),
        updates: flag(&t, "updates", d.updates),
        update_checked: text(&t, "update_checked"),
        first_run_done: flag(&t, "first_run_done", false),
    }
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    let mut t = Table::new();
    let mut put = |k: &str, v: Value| {
        t.insert(k.into(), v);
    };
    let dir = |p: &PathBuf| Value::from(p.to_string_lossy().into_owned());
    if let Some(l) = &s.language {
        put("language", l.clone().into());
    }
    put("theme", s.theme.word().into());
    put("hotkey_modifiers", i64::from(s.hotkey.modifiers).into());
    put("hotkey_key", i64::from(s.hotkey.vk).into());
    put("image_format", s.image_format.word().into());
    put("jpeg_quality", i64::from(s.jpeg_quality).into());
    if let Some(p) = &s.image_dir {
        put("image_dir", dir(p));
    }
    if let Some(p) = &s.video_dir {
        put("video_dir", dir(p));
    }
    put("draw_color", (s.draw_color as i64).into());
    put("draw_size", (s.draw_size as i64).into());
    put("watermark", s.watermark.into());
    put("watermark_text", s.watermark_text.clone().into());
    if let Some(r) = s.last_area {
        put("last_area", [r.x, r.y, r.w, r.h].map(|n| Value::from(i64::from(n))).to_vec().into());
    }
    put("updates", s.updates.into());
    if let Some(c) = &s.update_checked {
        put("update_checked", c.clone().into());
    }
    put("first_run_done", s.first_run_done.into());

    let mut rec = Table::new();
    rec.insert("quality".into(), s.record.quality.word().into());
    rec.insert("fps".into(), i64::from(s.record.fps).into());
    rec.insert("system_audio".into(), s.record.system_audio.into());
    if let Some(m) = &s.record.microphone {
        rec.insert("microphone".into(), m.clone().into());
    }
    if let Some(c) = &s.record.camera {
        rec.insert("camera".into(), c.clone().into());
    }
    rec.insert("cursor".into(), s.record.cursor.into());
    rec.insert("countdown".into(), i64::from(s.record.countdown).into());
    rec.insert("edit".into(), s.record.edit.into());
    put("record", rec.into());

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, t.to_string())?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str, text: Option<&str>) -> Self {
            let d = std::env::temp_dir().join(format!("fastscreen-{name}-{}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            if let Some(t) = text {
                fs::write(d.join("settings.toml"), t).unwrap();
            }
            Self(d)
        }
        fn file(&self) -> PathBuf {
            self.0.join("settings.toml")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_file_gives_the_documented_defaults() {
        let s = load(&Temp::new("missing", None).file());
        assert_eq!(s.hotkey, Hotkey::default());
        assert_eq!((s.image_format, s.jpeg_quality, s.theme), (ImageFormat::Png, 90, ThemeChoice::System));
        assert_eq!(s.record, RecordOptions { quality: Quality::Small, fps: 30, system_audio: true, microphone: None, camera: None, cursor: true, presses: false, countdown: 0, edit: false });
        assert!(s.language.is_none() && s.image_dir.is_none() && s.video_dir.is_none() && !s.first_run_done && s.updates && !s.watermark);
    }

    #[test]
    fn nonsense_values_are_repaired_and_the_rest_survives() {
        let t = Temp::new("nonsense", Some("theme = \"dark\"\njpeg_quality = 500\ndraw_color = 9\ndraw_size = 3\nimage_format = 7\n[record]\nfps = 7\ncountdown = 9\ncursor = false\nquality = \"high\"\n"));
        let s = load(&t.file());
        assert_eq!((s.theme, s.jpeg_quality, s.image_format), (ThemeChoice::Dark, 100, ImageFormat::Png));
        assert_eq!((s.draw_color, s.draw_size), (0, 0));
        assert_eq!((s.record.fps, s.record.countdown, s.record.cursor, s.record.quality), (30, 0, false, Quality::High));
        let t = Temp::new("zero", Some("jpeg_quality = 0"));
        assert_eq!(load(&t.file()).jpeg_quality, 1);
    }

    #[test]
    fn nonsense_area_is_ignored() {
        for (i, text) in ["7", "[1, 2, 3]", "[1, 2, 3, 0]", "[1, 2, 3, \"4\"]", "[2147483647, 0, 9, 9]", "[0, 0, 99999999999, 5]"].into_iter().enumerate() {
            let t = Temp::new(&format!("area{i}"), Some(&format!("jpeg_quality = 60\nlast_area = {text}\n")));
            let s = load(&t.file());
            assert_eq!((s.last_area, s.jpeg_quality), (None, 60), "{text}");
        }
    }

    #[test]
    fn only_what_changed_in_the_window_is_applied() {
        let before = Settings::default();
        // Meanwhile changed elsewhere.
        let mut current = before.clone();
        current.language = Some("de".into());
        current.record.fps = 60;
        current.draw_color = 3;
        current.watermark = true;
        // Changed in the window.
        let mut after = before.clone();
        after.jpeg_quality = 50;
        after.record.cursor = false;
        let s = current.with_changes(&before, &after);
        assert_eq!((s.language.as_deref(), s.record.fps, s.draw_color), (Some("de"), 60, 3));
        assert_eq!((s.jpeg_quality, s.record.cursor, s.watermark), (50, false, true));
    }

    #[test]
    fn unreadable_file_is_set_aside() {
        let t = Temp::new("broken", Some("theme = = ="));
        assert_eq!(load(&t.file()), Settings::default());
        assert!(!t.file().exists());
        assert_eq!(fs::read_to_string(t.0.join("settings.toml.bad")).unwrap(), "theme = = =");
    }

    #[test]
    fn showing_clicks_and_shortcuts_is_never_remembered() {
        let t = Temp::new("presses", Some("[record]\npresses = true\n"));
        assert!(!load(&t.file()).record.presses);
        let mut s = Settings::default();
        s.record.presses = true;
        save(&t.file(), &s).unwrap();
        assert!(!load(&t.file()).record.presses);
        assert!(!fs::read_to_string(t.file()).unwrap().contains("presses"));
    }

    #[test]
    fn saved_settings_load_back() {
        let t = Temp::new("roundtrip", None);
        let s = Settings {
            language: Some("de".into()),
            theme: ThemeChoice::Light,
            hotkey: Hotkey { modifiers: 6, vk: 0x53 },
            image_format: ImageFormat::Jpeg,
            jpeg_quality: 42,
            image_dir: Some(r"C:\Moje složka".into()),
            video_dir: Some(r"D:\v".into()),
            record: RecordOptions { quality: Quality::High, fps: 60, system_audio: false, microphone: Some("{0.0.1}".into()), camera: Some(r"\\?\usb#1".into()), cursor: false, presses: false, countdown: 3, edit: true },
            draw_color: 4,
            draw_size: 2,
            watermark: true,
            watermark_text: "Pro: Žofie \"Ž\"".into(),
            last_area: Some(Rect { x: -1920, y: 5, w: 640, h: 480 }),
            updates: false,
            update_checked: Some("2026-12-23 15:04".into()),
            first_run_done: true,
        };
        let nested = t.0.join("new").join("settings.toml");
        save(&nested, &s).unwrap();
        save(&nested, &s).unwrap(); // overwriting works too
        assert_eq!(load(&nested), s);
        assert_eq!(fs::read_dir(t.0.join("new")).unwrap().count(), 1);
    }
}
