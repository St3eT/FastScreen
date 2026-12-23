//! Moves the program from where it was downloaded to a lasting place, and
//! removes it again.

use std::ffi::c_void;
use std::fs;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

use crate::log::log;
use crate::{app, autostart, update, win};

/// Runs the program from where it is.
pub const PORTABLE: &str = "--portable";
/// Given to the installed program when it starts for the first time.
pub const INSTALLED: &str = "--installed";
pub const UNINSTALL: &str = "--uninstall";
/// Entry in the Windows list of installed programs.
const ENTRY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\FastScreen");

struct Places {
    exe: PathBuf,
    link: PathBuf,
}

pub fn is_portable() -> bool {
    std::env::args().any(|a| a == PORTABLE)
}

/// Development builds stay where they are, unless a test gives them a folder.
fn test_folder() -> Option<PathBuf> {
    std::env::var_os("FASTSCREEN_INSTALL_DIR").map(PathBuf::from)
}

fn places() -> Option<Places> {
    let (programs, start) = if cfg!(debug_assertions) {
        let d = test_folder()?;
        (d.join("Programs"), d.join("Start"))
    } else {
        (win::known_folder(&FOLDERID_LocalAppData)?.join("Programs"), win::known_folder(&FOLDERID_Programs)?)
    };
    Some(Places { exe: programs.join("FastScreen").join("FastScreen.exe"), link: start.join("FastScreen.lnk") })
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn runs_from(p: &Places) -> bool {
    std::env::current_exe().is_ok_and(|e| same(&e, &p.exe))
}

pub fn is_installed() -> bool {
    places().is_some_and(|p| runs_from(&p))
}

fn file_version(file: &Path) -> Option<[u32; 3]> {
    let name = HSTRING::from(file);
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut at, mut length): (*mut c_void, u32) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\"), &mut at, &mut length).as_bool() || length < size_of::<VS_FIXEDFILEINFO>() as u32 {
            return None;
        }
        let v = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some([v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xFFFF, v.dwFileVersionLS >> 16])
    }
}

fn should_copy(ours: [u32; 3], installed: Option<[u32; 3]>) -> bool {
    installed.is_none_or(|i| ours > i)
}

/// Writes the program to `target`, also over a running one.
fn place(program: &[u8], target: &Path) -> Result<()> {
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    update::store(target, program, &update::sha256(program))?;
    if target.exists() { update::swap(target) } else { fs::rename(update::beside(target, "new"), target) }
}

fn shortcut(link: &Path, exe: &Path) -> Result<()> {
    if let Some(dir) = link.parent() {
        fs::create_dir_all(dir)?;
    }
    unsafe {
        let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        s.SetPath(&HSTRING::from(exe))?;
        s.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)?;
    }
    Ok(())
}

/// Ends the running program, which finishes its recording first.
fn close_running() -> Result<()> {
    unsafe {
        let mut window = None;
        while let Ok(next) = FindWindowExW(None, window, app::MAIN_CLASS, None) {
            window = Some(next);
            let mut id = 0;
            GetWindowThreadProcessId(next, Some(&mut id));
            let process = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, id)?;
            // A test must not end the program somebody uses.
            let ours = !cfg!(debug_assertions) || {
                let mut name = [0u16; 1024];
                let mut length = name.len() as u32;
                let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length).is_ok();
                known && test_folder().is_some_and(|d| Path::new(&String::from_utf16_lossy(&name[..length as usize])).starts_with(d))
            };
            let mut ended = true;
            if ours {
                PostMessageW(Some(next), WM_CLOSE, WPARAM(0), LPARAM(0))?;
                ended = WaitForSingleObject(process, 30_000) == WAIT_OBJECT_0;
                window = None;
            }
            let _ = CloseHandle(process);
            if !ended {
                return Err(Error::other("the running program did not end"));
            }
        }
    }
    Ok(())
}

/// Installs the program if needed and starts the installed one. `false` when
/// this copy should run itself.
pub fn hand_over(background: bool) -> bool {
    let Some(p) = places().filter(|p| !runs_from(p)) else { return false };
    let go = || -> Result<()> {
        let mut command = Command::new(&p.exe);
        let ours = update::version(env!("CARGO_PKG_VERSION")).unwrap_or_default();
        if should_copy(ours, file_version(&p.exe)) {
            let program = fs::read(std::env::current_exe()?)?;
            close_running()?;
            place(&program, &p.exe)?;
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            // The program works without it.
            if let Err(e) = shortcut(&p.link, &p.exe) {
                log(&format!("shortcut: {e}"));
            }
            command.arg(INSTALLED);
        }
        if background {
            command.arg("--background");
        }
        // Not the folder of the download, which would stay in use.
        if let Some(dir) = p.exe.parent() {
            command.current_dir(dir);
        }
        command.spawn().map(|_| ())
    };
    go().inspect_err(|e| log(&format!("not installed: {e}"))).is_ok()
}

/// Lists the installed program in Windows settings, with its current version.
pub fn register() {
    let Some(p) = places().filter(runs_from) else { return };
    let exe = p.exe.display();
    let folder = p.exe.parent().unwrap_or(&p.exe).display().to_string();
    let set = |name: PCWSTR, text: &str| {
        let text = HSTRING::from(text);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_SZ.0, Some(text.as_ptr().cast()), (text.len() as u32 + 1) * 2).ok() }
    };
    static ONE: u32 = 1;
    let flag = |name: PCWSTR| unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_DWORD.0, Some((&raw const ONE).cast()), 4).ok() };
    let done = set(w!("DisplayName"), "FastScreen")
        .and_then(|()| set(w!("DisplayVersion"), env!("CARGO_PKG_VERSION")))
        .and_then(|()| set(w!("Publisher"), "St3eT"))
        .and_then(|()| set(w!("DisplayIcon"), &exe.to_string()))
        .and_then(|()| set(w!("InstallLocation"), &folder))
        .and_then(|()| set(w!("UninstallString"), &format!("\"{exe}\" {UNINSTALL}")))
        .and_then(|()| flag(w!("NoModify")))
        .and_then(|()| flag(w!("NoRepair")));
    if let Err(e) = done {
        log(&format!("list of programs: {e}"));
    }
}

/// Uninstalls from the running program, as Windows would.
pub fn start_uninstall() -> Result<()> {
    Command::new(std::env::current_exe()?).arg(UNINSTALL).spawn().map(|_| ())
}

/// Moves the program to a temporary folder, which Windows clears on its own.
fn move_away(exe: &Path) -> Result<()> {
    let name = format!("FastScreen-removed-{}.exe", std::process::id());
    fs::rename(exe, std::env::temp_dir().join(&name)).or_else(|_| {
        // The usual one may be on another drive, where a file cannot be renamed to.
        let near = win::known_folder(&FOLDERID_LocalAppData).ok_or_else(|| Error::other("no local folder"))?.join("Temp");
        fs::create_dir_all(&near)?;
        fs::rename(exe, near.join(&name))
    })
}

/// Removes the program. Settings, screenshots and videos stay.
pub fn uninstall() {
    let Some(p) = places().filter(runs_from) else { return };
    // A folder in use could not be removed.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    if let Err(e) = close_running() {
        log(&format!("not uninstalled: {e}"));
        return;
    }
    // A running program can be moved but not deleted. First, so that a failure
    // leaves everything working.
    if let Err(e) = move_away(&p.exe) {
        log(&format!("program not removed: {e}"));
        return;
    }
    if let Err(e) = autostart::set(false) {
        log(&format!("autostart: {e}"));
    }
    let _ = fs::remove_file(&p.link);
    for rest in ["new", "old", "part"] {
        let _ = fs::remove_file(update::beside(&p.exe, rest));
    }
    if let Some(dir) = p.exe.parent() {
        let _ = fs::remove_dir(dir);
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, ENTRY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("fastscreen-install-{name}-{}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn program_is_copied_to_a_new_folder_and_over_an_older_one() {
        let t = Temp::new("place");
        let target = t.0.join("Programs").join("FastScreen").join("FastScreen.exe");
        place(b"first", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        place(b"second", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
    }

    #[test]
    fn an_installed_version_is_replaced_only_by_a_newer_one() {
        assert!(should_copy([1, 1, 0], None));
        assert!(should_copy([1, 1, 0], Some([1, 0, 9])));
        assert!(!should_copy([1, 1, 0], Some([1, 1, 0])));
        assert!(!should_copy([1, 1, 0], Some([1, 2, 0])));
    }

    #[test]
    fn version_is_read_from_a_program() {
        assert!(file_version(Path::new(r"C:\Windows\System32\kernel32.dll")).is_some_and(|v| v[0] >= 6));
        assert_eq!(file_version(Path::new(r"C:\Windows\win.ini")), None);
        assert_eq!(file_version(Path::new(r"C:\nothing.exe")), None);
    }

    #[test]
    fn shortcut_is_created() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let t = Temp::new("link");
        let link = t.0.join("Start").join("FastScreen.lnk");
        shortcut(&link, Path::new(r"C:\Windows\notepad.exe")).unwrap();
        let bytes = fs::read(&link).unwrap();
        assert!(bytes.windows(11).any(|w| w == b"notepad.exe"));
    }
}
