//! A small text log for finding out what went wrong.

use std::fs::{self, OpenOptions};
use std::io::Write;

use crate::platform::system;

const LIMIT: u64 = 1024 * 1024;

pub fn log(message: &str) {
    let path = system::log_file();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::metadata(&path).is_ok_and(|m| m.len() > LIMIT) {
        let _ = fs::rename(&path, path.with_extension("old.log"));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let t = system::local_time();
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {message}", t.year, t.month, t.day, t.hour, t.minute, t.second);
    }
}
