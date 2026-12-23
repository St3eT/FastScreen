//! Finds a newer release on GitHub, downloads it and puts it in place of the
//! running program.

use std::fs;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::args;
use crate::log::log;
use crate::naming::LocalTime;
use crate::platform::net::{ASSET, REPLACES_ITSELF, get, release, sha256};
use crate::platform::system::wait_for_process;

pub const PAGE: &str = "https://github.com/St3eT/FastScreen/releases/latest";
const LATEST: &str = "https://api.github.com/repos/St3eT/FastScreen/releases/latest";
const DOWNLOADS: &str = "https://github.com/St3eT/FastScreen/releases/download/";
/// Far more than the program needs, so a wrong answer cannot fill the memory.
pub const LIMIT: usize = 64 << 20;

pub struct Update {
    pub version: String,
    /// Downloaded beside the program. `false` when its folder cannot be written to.
    pub stored: bool,
}

/// What the Settings window shows about new versions.
#[derive(Debug, Default)]
pub struct Shown {
    pub look: Look,
    /// Last successful check, see [`stamp`].
    pub checked: Option<String>,
}

/// How the last check of this run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    NotYet,
    Running,
    Newest,
    Found(String),
    Failed,
}

/// A file of a release.
pub struct Asset {
    pub name: String,
    /// Such as "sha256:ba78…".
    pub digest: Option<String>,
    pub url: Option<String>,
}

struct Release {
    version: String,
    url: String,
    sha256: String,
}

/// "v1.2.3" or "1.2.3".
pub fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = text.strip_prefix('v').unwrap_or(text).split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

/// Reads GitHub's description of a release. Files from other addresses or
/// without a checksum are refused.
fn parse(json: &str, downloads: &str) -> Option<Release> {
    let (tag, assets) = release(json)?;
    version(&tag)?;
    let file = assets.into_iter().find(|a| a.name == ASSET)?;
    let sha256 = file.digest?.strip_prefix("sha256:")?.to_lowercase();
    let url = file.url?;
    let valid = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()) && url.starts_with(downloads);
    valid.then(|| Release { version: tag.trim_start_matches('v').to_owned(), url, sha256 })
}

/// How a time is kept in the settings, such as "2026-12-23 15:04".
pub fn stamp(t: LocalTime) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
}

/// A kept time in the words of `pattern`, such as "{day}. {month}. {year} {time}".
pub fn readable(stamp: &str, pattern: &str) -> Option<String> {
    let (date, time) = stamp.split_once(' ')?;
    let numbers = |text: &str, by: char| text.split(by).map(|n| n.parse::<u16>().ok()).collect::<Option<Vec<_>>>();
    let (date, time) = (numbers(date, '-')?, numbers(time, ':')?);
    let ([year, month, day], [hour, minute]) = (date[..].try_into().ok()?, time[..].try_into().ok()?);
    let [year, month, day]: [u16; 3] = [year, month, day];
    let [hour, minute]: [u16; 2] = [hour, minute];
    let text = pattern.replace("{day}", &day.to_string()).replace("{month}", &month.to_string());
    Some(text.replace("{year}", &year.to_string()).replace("{time}", &format!("{hour}:{minute:02}")))
}

/// "FastScreen.exe.new" for "FastScreen.exe".
pub fn beside(exe: &Path, what: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(what);
    name.into()
}

fn is_stored(exe: &Path, hash: &str) -> bool {
    fs::read(beside(exe, "new")).is_ok_and(|data| sha256(&data) == hash)
}

/// Keeps the downloaded program beside the running one, if it is undamaged.
pub fn store(exe: &Path, data: &[u8], hash: &str) -> Result<()> {
    if sha256(data) != hash {
        return Err(Error::other("the download is damaged"));
    }
    let part = beside(exe, "part");
    fs::write(&part, data).and_then(|()| fs::rename(&part, beside(exe, "new"))).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}

/// Windows lets a running program be renamed, but not overwritten.
pub fn swap(exe: &Path) -> Result<()> {
    let new = beside(exe, "new");
    fs::metadata(&new)?;
    fs::rename(exe, beside(exe, "old"))?;
    fs::rename(&new, exe).inspect_err(|_| {
        let _ = back(exe);
    })
}

fn back(exe: &Path) -> Result<()> {
    fs::rename(beside(exe, "old"), exe)
}

/// Where releases are described and downloaded from. Development builds never
/// ask GitHub, only a local test server.
fn source() -> Option<(String, String)> {
    if cfg!(debug_assertions) {
        let test = std::env::var("FASTSCREEN_UPDATE_SOURCE").ok().filter(|s| s.starts_with("http://127.0.0.1:"))?;
        return Some((format!("{test}/latest"), format!("{test}/")));
    }
    Some((LATEST.into(), DOWNLOADS.into()))
}

/// Looks for a newer version and downloads it. Takes a while, not for the main thread.
pub fn check() -> Result<Option<Update>> {
    let Some((latest, downloads)) = source() else { return Err(Error::other("a development build does not look for updates")) };
    let answer = String::from_utf8(get(&latest)?).map_err(Error::other)?;
    let release = parse(&answer, &downloads).ok_or_else(|| Error::other("unexpected answer"))?;
    if version(&release.version) <= version(env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    if !REPLACES_ITSELF {
        return Ok(Some(Update { version: release.version, stored: false }));
    }
    let exe = std::env::current_exe()?;
    let stored = is_stored(&exe, &release.sha256) || {
        let data = get(&release.url)?;
        if sha256(&data) != release.sha256 {
            return Err(Error::other("the download is damaged"));
        }
        store(&exe, &data, &release.sha256).inspect_err(|e| log(&format!("update not stored: {e}"))).is_ok()
    };
    Ok(Some(Update { version: release.version, stored }))
}

/// Replaces the program and starts the new one, which waits for this one to end.
pub fn install() -> Result<()> {
    let exe = std::env::current_exe()?;
    swap(&exe)?;
    let mut command = Command::new(&exe);
    command.args([args::UPDATED, &std::process::id().to_string()]);
    if args::has(args::PORTABLE) {
        command.arg(args::PORTABLE);
    }
    command.spawn().map(|_| ()).inspect_err(|_| {
        let _ = back(&exe);
    })
}

/// Waits for the replaced program to end and removes what is left of it.
pub fn clean_up(replaced: Option<u32>) {
    if let Some(id) = replaced {
        wait_for_process(id, 15_000);
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(beside(&exe, "old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "https://github.com/St3eT/FastScreen/releases/download/";

    fn release(tag: &str, name: &str, digest: &str, url: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","body":"\"x\"","assets":[{{"name":"notes.txt"}},{{"name":"{name}","digest":{digest},"browser_download_url":"{url}"}}]}}"#)
    }

    #[test]
    fn only_higher_versions_are_newer() {
        for (tag, newer) in [("v1.0.1", true), ("v1.1.0", true), ("v1.0.10", true), ("v2.0.0", true), ("v1.0.0", false), ("v0.9.9", false)] {
            assert_eq!(version(tag).unwrap() > version("1.0.0").unwrap(), newer, "{tag}");
        }
        for bad in ["", "v1", "v1.2", "v1.2.3.4", "v1.2.x", "nightly"] {
            assert_eq!(version(bad), None, "{bad}");
        }
    }

    #[test]
    fn release_is_read_only_when_complete_and_from_our_page() {
        let hash = "AB".repeat(32);
        let digest = format!("\"sha256:{hash}\"");
        let url = format!("{PREFIX}v1.2.0/{ASSET}");
        let r = parse(&release("v1.2.0", ASSET, &digest, &url), PREFIX).unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str(), r.sha256.as_str()), ("1.2.0", url.as_str(), hash.to_lowercase().as_str()));

        assert!(parse(&release("v1.2.0", "Other.exe", &digest, &url), PREFIX).is_none(), "no program");
        assert!(parse(&release("v1.2.0", ASSET, "null", &url), PREFIX).is_none(), "no digest");
        assert!(parse(&release("v1.2.0", ASSET, "\"sha256:12\"", &url), PREFIX).is_none(), "short digest");
        assert!(parse(&release("v1.2.0", ASSET, &digest, "https://example.com/FastScreen.exe"), PREFIX).is_none(), "elsewhere");
        assert!(parse("{\"message\":\"API rate limit exceeded\"}", PREFIX).is_none());
        assert!(parse("<html>", PREFIX).is_none());
    }

    #[test]
    fn time_of_the_last_check_is_kept_and_read_back() {
        let t = LocalTime { year: 2026, month: 2, day: 3, hour: 9, minute: 5, second: 59 };
        assert_eq!(stamp(t), "2026-02-03 09:05");
        assert_eq!(readable(&stamp(t), "{day}. {month}. {year} {time}").as_deref(), Some("3. 2. 2026 9:05"));
        assert_eq!(readable(&stamp(t), "{day}/{month}/{year}, {time}").as_deref(), Some("3/2/2026, 9:05"));
        for bad in ["", "yesterday", "2026-02-03", "2026-02 09:05", "2026-02-03 0905"] {
            assert_eq!(readable(bad, "{day}"), None, "{bad}");
        }
    }

    /// Needs the internet: `cargo test --lib -- --ignored`.
    #[test]
    #[ignore]
    fn published_release_can_be_downloaded() {
        let r = parse(&String::from_utf8(get(LATEST).unwrap()).unwrap(), DOWNLOADS).unwrap();
        assert_eq!(sha256(&get(&r.url).unwrap()), r.sha256);
    }

    #[test]
    fn sha256_matches_the_standard() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("fastscreen-update-{name}-{}", std::process::id()));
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
    fn swapping_keeps_the_old_program_until_the_new_one_runs() {
        let t = Temp::new("swap");
        let exe = t.0.join("My FastScreen.exe");
        fs::write(&exe, "old").unwrap();
        fs::write(beside(&exe, "new"), "new").unwrap();
        fs::write(beside(&exe, "old"), "older").unwrap(); // left by an earlier update
        swap(&exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(beside(&exe, "old")).unwrap(), b"old");
        assert!(!beside(&exe, "new").exists());
        back(&exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn failed_swap_leaves_the_program_in_place() {
        let t = Temp::new("fail");
        let exe = t.0.join("FastScreen.exe");
        fs::write(&exe, "old").unwrap();
        assert!(swap(&exe).is_err()); // nothing was downloaded
        assert_eq!(fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn damaged_download_is_never_stored() {
        let t = Temp::new("store");
        let exe = t.0.join("FastScreen.exe");
        assert!(store(&exe, b"abd", &sha256(b"abc")).is_err());
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
        store(&exe, b"abc", &sha256(b"abc")).unwrap();
        assert!(is_stored(&exe, &sha256(b"abc")) && !is_stored(&exe, &sha256(b"abd")));
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 1);
    }
}
