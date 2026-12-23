//! Downloading, checksums and reading GitHub's answers.

use std::process::Command;

use sha2::{Digest, Sha256};

use super::{Error, Result};
use crate::update::{Asset, LIMIT};

/// File of a release made for this system.
pub const ASSET: &str = if cfg!(target_os = "macos") { "FastScreen-macos.zip" } else { "FastScreen-linux-x86_64.tar.gz" };
/// Whether a new version can take the place of the running one. The previews
/// only tell about it.
pub const REPLACES_ITSELF: bool = false;

/// The tag and files in GitHub's description of a release.
pub fn release(json: &str) -> Option<(String, Vec<Asset>)> {
    let release: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().map(str::to_owned);
    let assets = release["assets"].as_array()?.iter();
    let assets = assets.filter_map(|a| Some(Asset { name: text(a, "name")?, digest: text(a, "digest"), url: text(a, "browser_download_url") }));
    Some((text(&release, "tag_name")?, assets.collect()))
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads `url`. Sends nothing about the user or the computer.
pub fn get(url: &str) -> Result<Vec<u8>> {
    let limit = LIMIT.to_string();
    let out = Command::new("curl").args(["-fsSL", "-A", "FastScreen", "--connect-timeout", "10", "--max-time", "120", "--max-filesize", &limit, "--", url]).output()?;
    if out.status.success() && out.stdout.len() <= LIMIT { Ok(out.stdout) } else { Err(Error::other(String::from_utf8_lossy(&out.stderr).trim().to_owned())) }
}
