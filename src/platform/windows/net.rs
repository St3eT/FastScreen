//! Downloading, checksums and reading GitHub's answers with what Windows has.

use std::ffi::c_void;
use std::io::{Error, Result};

use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::core::{HSTRING, PCWSTR, w};

use crate::update::{Asset, LIMIT};

/// File of a release made for this system.
pub const ASSET: &str = "FastScreen.exe";
/// Whether a new version can take the place of the running one.
pub const REPLACES_ITSELF: bool = true;

/// The tag and files in GitHub's description of a release.
pub fn release(json: &str) -> Option<(String, Vec<Asset>)> {
    let text = |o: &JsonObject, key: &str| o.GetNamedString(&HSTRING::from(key)).ok().map(|s| s.to_string());
    let release = JsonObject::Parse(&HSTRING::from(json)).ok()?;
    let files = release.GetNamedArray(&HSTRING::from("assets")).ok()?;
    let assets = (0..files.Size().ok()?).filter_map(|i| {
        let a = files.GetObjectAt(i).ok()?;
        Some(Asset { name: text(&a, "name")?, digest: text(&a, "digest"), url: text(&a, "browser_download_url") })
    });
    Some((text(&release, "tag_name")?, assets.collect()))
}

pub fn sha256(data: &[u8]) -> String {
    let mut hash = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    // An empty text matches no checksum.
    if status.is_ok() { hash.iter().map(|b| format!("{b:02x}")).collect() } else { String::new() }
}

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Self> {
        if h.is_null() { Err(Error::last_os_error()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Downloads `url`. Sends nothing about the user or the computer.
pub fn get(url: &str) -> Result<Vec<u8>> {
    let bad = || Error::other("wrong address");
    let (scheme, rest) = url.split_once("://").ok_or_else(bad)?;
    let (host, path) = rest.split_once('/').ok_or_else(bad)?;
    let secure = scheme == "https";
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (host, if secure { 443 } else { 80 }),
    };
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("FastScreen"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, what, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut())?;
        if status != 200 {
            return Err(Error::other(format!("answer {status}")));
        }
        let mut data = Vec::new();
        let mut buffer = vec![0u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read)?;
            if read == 0 {
                return Ok(data);
            }
            data.extend_from_slice(&buffer[..read as usize]);
            if data.len() > LIMIT {
                return Err(Error::other("too long"));
            }
        }
    }
}
