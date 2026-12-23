//! Systems without an implementation. Keeps the shared code free of Windows:
//! it has to compile with this module too. The program ends with an error.

pub type Error = std::io::Error;
pub type Result<T> = std::io::Result<T>;

pub fn reason(e: &Error) -> String {
    e.to_string()
}

fn unsupported() -> Error {
    Error::new(std::io::ErrorKind::Unsupported, "FastScreen does not support this system yet")
}

pub mod audio {
    use std::sync::Mutex;

    use crate::mixer::Mixer;
    use crate::recorder::{AudioSource, Session};

    pub fn microphones() -> Vec<(String, String)> {
        Vec::new()
    }

    pub fn capture(_: &Session, _: &Mutex<Mixer>, _slot: usize, _: AudioSource, _id: Option<String>) {}
}

pub mod autostart {
    use super::{Result, unsupported};

    pub fn is_enabled() -> bool {
        false
    }

    pub fn set(_on: bool) -> Result<()> {
        Err(unsupported())
    }

    pub fn repair_path() -> Result<()> {
        Ok(())
    }
}

pub mod canvas {
    use super::{Result, unsupported};
    use crate::ui::canvas::{Align, Font, R};

    /// Never exists.
    pub enum Bitmap {}
    /// Never exists.
    pub enum Canvas {}

    pub fn measure(_text: &str, _: Font, _size: f32, _width: Option<f32>) -> (f32, f32) {
        (0.0, 0.0)
    }

    pub fn warm_up() {}

    pub fn paint_over(_width: u32, _height: u32, _bgra: &mut [u8], _draw: impl FnOnce(&Canvas)) -> Result<()> {
        Err(unsupported())
    }

    impl Canvas {
        pub fn fill(&self, _: R, _rgb: u32, _alpha: f32) {
            match *self {}
        }

        pub fn fill_round(&self, _: R, _radius: f32, _rgb: u32) {
            match *self {}
        }

        pub fn stroke_round(&self, _: R, _radius: f32, _width: f32, _rgb: u32) {
            match *self {}
        }

        pub fn shift(&self, _x: f32, _y: f32) {
            match *self {}
        }

        pub fn clip(&self, _: R) {
            match *self {}
        }

        pub fn unclip(&self) {
            match *self {}
        }

        pub fn polygon(&self, _points: &[(f32, f32)], _rgb: u32) {
            match *self {}
        }

        pub fn text(&self, _: R, _text: &str, _: Font, _size: f32, _: Align, _rgb: u32) {
            match *self {}
        }

        pub fn paragraph(&self, _: R, _text: &str, _size: f32, _rgb: u32) {
            match *self {}
        }

        pub fn icon(&self, _: R, _glyph: char, _size: f32, _rgb: u32) {
            match *self {}
        }

        pub fn bitmap(&self, _width: u32, _height: u32, _bgra: &[u8]) -> Result<Bitmap> {
            match *self {}
        }

        pub fn image(&self, _: &Bitmap, _: R) {
            match *self {}
        }
    }
}

pub mod clipboard {
    use std::path::Path;

    use crate::screenshot::Image;

    #[derive(Debug)]
    pub struct ClipboardBusy;

    pub fn copy_image(_: &Image) -> Result<(), ClipboardBusy> {
        Err(ClipboardBusy)
    }

    pub fn copy_file(_: &Path) -> Result<(), ClipboardBusy> {
        Err(ClipboardBusy)
    }
}

pub mod encoder {
    use std::path::Path;

    use super::unsupported;
    use super::video::{Picture, Source};
    use crate::recorder::{Res, VideoConfig};

    /// Never exists.
    pub enum Encoder {}

    pub fn load() {}

    impl Encoder {
        pub fn create(_: &Path, _: &VideoConfig, _: &Source) -> Res<Encoder> {
            Err(unsupported().into())
        }

        pub fn write_frame(&self, _: &Picture, _at: i64) -> Res<()> {
            match *self {}
        }

        pub fn write_sound(&self, _pcm: &[i16], _at: i64) -> Res<()> {
            match *self {}
        }

        pub fn finish(self) -> Res<()> {
            match self {}
        }
    }
}

pub mod frame {
    use super::{Result, unsupported};
    use crate::geometry::Rect;

    /// Never exists.
    pub enum Frame {}

    impl Frame {
        pub fn show(_: Rect, _line: i32) -> Result<Frame> {
            Err(unsupported())
        }
    }
}

pub mod hotkey {
    use crate::hotkey::HotkeyTaken;
    use crate::settings::Hotkey;

    pub fn register(_: Hotkey) -> Result<(), HotkeyTaken> {
        Err(HotkeyTaken)
    }

    pub fn unregister() {}

    pub fn is_free(_: Hotkey) -> bool {
        false
    }

    pub fn key_name(vk: u32) -> String {
        format!("0x{vk:02X}")
    }
}

pub mod install {
    use super::{Result, unsupported};

    pub fn is_installed() -> bool {
        false
    }

    pub fn hand_over(_background: bool) -> bool {
        false
    }

    pub fn register() {}

    pub fn start_uninstall() -> Result<()> {
        Err(unsupported())
    }

    pub fn uninstall() {}
}

pub mod net {
    use super::{Result, unsupported};
    use crate::update::Asset;

    pub const ASSET: &str = "";

    pub fn release(_json: &str) -> Option<(String, Vec<Asset>)> {
        None
    }

    pub fn sha256(_data: &[u8]) -> String {
        String::new()
    }

    pub fn get(_url: &str) -> Result<Vec<u8>> {
        Err(unsupported())
    }
}

pub mod shell {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    use super::window::Window;
    use super::{Result, unsupported};
    use crate::platform::{Event, Timer};

    pub struct Hold;

    pub fn claim(_background: bool) -> bool {
        true
    }

    pub fn open(_handler: fn(Event)) -> Result<()> {
        Err(unsupported())
    }

    pub fn run() {}

    pub fn quit() {}

    pub fn wake() {}

    pub fn set_timer(_: Timer, _milliseconds: u32) {}

    pub fn stop_timer(_: Timer) {}

    pub fn hold_session(_reason: &str) -> Hold {
        Hold
    }

    pub fn pick_folder(_owner: Window, _current: &Path) -> Option<PathBuf> {
        None
    }

    pub fn open_target(_: impl AsRef<OsStr>) {}

    pub fn reveal(_file: &Path) {}
}

pub mod system {
    use std::path::PathBuf;

    use super::{Result, unsupported};
    use crate::geometry::{MonitorInfo, Rect};
    use crate::naming::LocalTime;
    use crate::screenshot::Frozen;

    pub fn now() -> i64 {
        0
    }

    pub fn local_time() -> LocalTime {
        LocalTime { year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0 }
    }

    pub fn set_dpi_awareness() {}

    pub fn monitors() -> Vec<MonitorInfo> {
        Vec::new()
    }

    pub fn active_monitor() -> MonitorInfo {
        MonitorInfo { handle: 0, rect: Rect { x: 0, y: 0, w: 1280, h: 720 }, scale: 1.0 }
    }

    pub fn default_image_dir() -> PathBuf {
        std::env::temp_dir()
    }

    pub fn default_video_dir() -> PathBuf {
        std::env::temp_dir()
    }

    pub fn settings_file() -> PathBuf {
        std::env::temp_dir().join("fastscreen-settings.toml")
    }

    pub fn log_file() -> PathBuf {
        std::env::temp_dir().join("fastscreen.log")
    }

    pub fn trim_memory() {}

    pub fn ui_locale() -> String {
        "en".to_owned()
    }

    pub fn is_dark() -> bool {
        false
    }

    pub fn grab() -> Result<Frozen> {
        Err(unsupported())
    }

    pub fn wait_for_process(_id: u32, _milliseconds: u32) {}
}

pub mod tray {
    use crate::tray::{Command, Entry};

    pub fn show(_recording: bool) {}

    pub fn remove() {}

    pub fn notify(_title: &str, _body: &str) {}

    pub fn apply_menu_theme() {}

    pub fn popup(_: &[Entry]) -> Option<Command> {
        None
    }
}

pub mod video {
    use super::unsupported;
    use crate::geometry::Rect;
    use crate::recorder::Res;

    /// Never exists.
    pub enum Source {}
    /// Never exists.
    pub enum Picture {}

    impl Source {
        pub fn start(_monitor: isize, _region: Rect, _size: (u32, u32), _cursor: bool) -> Res<Source> {
            Err(unsupported().into())
        }

        pub fn check(&self) -> Res<()> {
            match *self {}
        }

        pub fn with_frame(&self, _: impl FnOnce(&Picture) -> Res<()>) -> Res<()> {
            match *self {}
        }
    }

    // The shared code ends the capture by dropping it.
    impl Drop for Source {
        fn drop(&mut self) {}
    }
}

pub mod window {
    use super::{Result, unsupported};
    use crate::geometry::Rect;
    use crate::ui::window::{Kind, View};

    /// Never exists.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Window {}

    pub fn refresh_all() {}

    impl Window {
        pub fn create(_: Kind, _title: &str, _: Rect, _scale: f32, _: Box<dyn View>) -> Result<Window> {
            Err(unsupported())
        }

        pub fn destroy(self) {
            match self {}
        }

        pub fn exists(self) -> bool {
            match self {}
        }

        pub fn invalidate(self) {
            match self {}
        }

        pub fn to_front(self) {
            match self {}
        }

        pub fn keep_on_top(self) {
            match self {}
        }

        pub fn set_timer(self, _milliseconds: u32) {
            match self {}
        }

        pub fn place(self, _: Rect) {
            match self {}
        }
    }
}
