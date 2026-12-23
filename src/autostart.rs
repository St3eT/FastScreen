//! Starting with Windows, for the current user only.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::install::is_portable;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Task Manager keeps what the user switched off.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("FastScreen");

fn run_command(exe: &Path, portable: bool) -> String {
    let portable = if portable { " --portable" } else { "" };
    format!("\"{}\" --background{portable}", exe.display())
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
    let text = HSTRING::from(run_command(&exe, is_portable()));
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

/// Follows the program when its file was moved. Never switches it on.
pub fn repair_path() -> Result<()> {
    let expected = std::env::current_exe().map(|e| run_command(&e, is_portable())).unwrap_or_default();
    match command() {
        Some(c) if c != expected => write_command(),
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
    fn task_manager_can_switch_it_off() {
        assert!(approved(None));
        assert!(approved(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!approved(Some(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
    }
}
