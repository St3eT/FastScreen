//! Starting with Windows, for the current user only.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use super::install::is_installed;
use crate::args;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Task Manager keeps what the user switched off.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("FastScreen");

fn run_command(exe: &Path, portable: bool) -> String {
    let portable = if portable { format!(" {}", args::PORTABLE) } else { String::new() };
    format!("\"{}\" {}{portable}", exe.display(), args::BACKGROUND)
}

fn approved(value: Option<&[u8]>) -> bool {
    value.and_then(|b| b.first()).is_none_or(|first| first & 1 == 0)
}

fn read(key: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    unsafe {
        let mut size = 0;
        RegGetValueW(HKEY_CURRENT_USER, key, NAME, kind, None, None, Some(&mut size)).ok().ok()?;
        let mut data = vec![0u8; size as usize];
        RegGetValueW(HKEY_CURRENT_USER, key, NAME, kind, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

fn command() -> Option<String> {
    let wide: Vec<u16> = read(RUN, RRF_RT_REG_SZ)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_owned())
}

pub fn is_enabled() -> bool {
    command().is_some() && approved(read(APPROVED, RRF_RT_REG_BINARY).as_deref())
}

fn write_command() -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
    let text = HSTRING::from(run_command(&exe, args::has(args::PORTABLE)));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(text.as_ptr().cast()), (text.len() as u32 + 1) * 2).ok() }
}

fn delete(key: PCWSTR) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) } {
        WIN32_ERROR(0) | ERROR_FILE_NOT_FOUND => Ok(()),
        e => e.ok(),
    }
}

pub fn set(on: bool) -> Result<()> {
    if on {
        write_command()?;
        // Also undoes "Disabled" in Task Manager.
        delete(APPROVED)
    } else {
        delete(RUN)?;
        delete(APPROVED)
    }
}

fn needs_repair(current: &str, ours: &str, installed: bool, exists: bool) -> bool {
    current != ours && (installed || !exists)
}

/// The quoted path at the start of a command.
fn program_of(command: &str) -> &Path {
    Path::new(command.strip_prefix('"').and_then(|c| c.split('"').next()).unwrap_or(command))
}

/// Follows the program when its file was moved or installed. Never switches it
/// on, and a copy started from elsewhere does not take over a working entry.
pub fn repair_path() -> Result<()> {
    let expected = std::env::current_exe().map(|e| run_command(&e, args::has(args::PORTABLE))).unwrap_or_default();
    match command() {
        Some(c) if needs_repair(&c, &expected, is_installed(), program_of(&c).exists()) => write_command(),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_survives_spaces_in_the_path() {
        assert_eq!(run_command(Path::new(r"C:\Moje složka\fastscreen.exe"), false), r#""C:\Moje složka\fastscreen.exe" --background"#);
        assert!(run_command(Path::new("a.exe"), true).ends_with("--background --portable"));
    }

    #[test]
    fn only_the_lasting_program_takes_the_entry_over() {
        let (ours, other) = (r#""C:\a.exe" --background"#, r#""C:\b.exe" --background"#);
        assert!(!needs_repair(ours, ours, true, true));
        assert!(needs_repair(other, ours, true, true), "installed program");
        assert!(!needs_repair(other, ours, false, true), "a copy started from elsewhere");
        assert!(needs_repair(other, ours, false, false), "the program was moved");
        assert_eq!(program_of(other), Path::new(r"C:\b.exe"));
        assert_eq!(program_of(r"C:\b.exe --background"), Path::new(r"C:\b.exe --background"));
    }

    #[test]
    fn task_manager_can_switch_it_off() {
        assert!(approved(None));
        assert!(approved(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!approved(Some(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
    }
}
