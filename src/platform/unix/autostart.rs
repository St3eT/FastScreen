//! Starting when the user signs in: a file with the command to run.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Result, home};
use crate::args;

#[cfg(target_os = "linux")]
fn file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from).join("autostart/fastscreen.desktop")
}

#[cfg(target_os = "macos")]
fn file() -> PathBuf {
    home().join("Library/LaunchAgents/io.github.st3et.fastscreen.plist")
}

#[cfg(target_os = "linux")]
fn content(exe: &Path) -> String {
    let exe = exe.display().to_string();
    let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', '\\', c] } else { vec![c] }).collect();
    format!("[Desktop Entry]\nType=Application\nName=FastScreen\nExec=\"{quoted}\" {}\n", args::BACKGROUND)
}

#[cfg(target_os = "macos")]
fn content(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>io.github.st3et.fastscreen</string>\n<key>ProgramArguments</key><array><string>{exe}</string><string>{}</string></array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n",
        args::BACKGROUND
    )
}

pub fn is_enabled() -> bool {
    file().exists()
}

pub fn set(on: bool) -> Result<()> {
    let file = file();
    if !on {
        return if file.exists() { fs::remove_file(file) } else { Ok(()) };
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, content(&std::env::current_exe()?))
}

/// Points an existing entry to where the program is now.
pub fn repair_path() -> Result<()> {
    if cfg!(debug_assertions) || !is_enabled() || fs::read_to_string(file())? == content(&std::env::current_exe()?) {
        return Ok(());
    }
    set(true)
}
