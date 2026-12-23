//! File names for new screenshots and recordings.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// First name for `t` in `dir` that no file uses yet.
pub fn free_path(dir: &Path, t: LocalTime, ext: &str) -> PathBuf {
    let stem = format!(
        "FastScreen_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    );
    let mut path = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}_{n}.{ext}"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_files_taken_in_the_same_second() {
        let dir = std::env::temp_dir().join(format!("fastscreen-naming-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = LocalTime { year: 2026, month: 12, day: 23, hour: 14, minute: 5, second: 33 };
        let mut seen = vec![];
        for _ in 0..3 {
            let p = free_path(&dir, t, "png");
            std::fs::write(&p, b"x").unwrap();
            seen.push(p.file_name().unwrap().to_str().unwrap().to_owned());
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(seen, ["FastScreen_2026-12-23_14-05-33.png", "FastScreen_2026-12-23_14-05-33_2.png", "FastScreen_2026-12-23_14-05-33_3.png"]);
    }
}
