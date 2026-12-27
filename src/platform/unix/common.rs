//! Time and processes.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::naming::LocalTime;

/// Hundreds of nanoseconds, always growing.
pub fn now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    // Starts at an hour, so that a moment ago is not negative.
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64 / 100 + 36_000_000_000
}

pub fn local_time() -> LocalTime {
    let t = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut t = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut t);
        t
    };
    LocalTime {
        year: (t.tm_year + 1900) as _,
        month: (t.tm_mon + 1) as _,
        day: t.tm_mday as _,
        hour: t.tm_hour as _,
        minute: t.tm_min as _,
        second: t.tm_sec as _,
    }
}

/// These systems take unused memory back by themselves.
pub fn trim_memory() {}

/// Waits for another program to end.
pub fn wait_for_process(id: u32, milliseconds: u32) {
    let began = Instant::now();
    while unsafe { libc::kill(id as i32, 0) } == 0 && began.elapsed() < Duration::from_millis(milliseconds.into()) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Not here yet, like [`windows`].
pub fn window_picture(_window: isize, _place: crate::geometry::Rect) -> Option<crate::screenshot::Image> {
    None
}

/// Windows of other programs that can be recorded, the top one first. Not here yet.
pub fn windows() -> Vec<crate::geometry::WindowInfo> {
    Vec::new()
}
