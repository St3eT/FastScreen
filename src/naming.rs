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

/// The video saved last in `dir`, other than the one just being recorded.
pub fn newest_video(dir: &Path, except: Option<&Path>) -> Option<PathBuf> {
    let files = std::fs::read_dir(dir).ok()?.flatten().map(|f| f.path()).filter(|p| Some(p.as_path()) != except);
    let videos = files.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")));
    videos.filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).max().map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_video_ignores_other_files() {
        use std::time::{Duration, SystemTime};
        let dir = std::env::temp_dir().join(format!("fastscreen-newest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(newest_video(&dir, None), None);
        for (name, age) in [("a.mp4", 30), ("b.MP4", 10), ("c.mp4", 20), ("d.gif", 0)] {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        assert_eq!(newest_video(&dir, None), Some(dir.join("b.MP4")));
        // The newest one is still being recorded.
        assert_eq!(newest_video(&dir, Some(&dir.join("b.MP4"))), Some(dir.join("c.mp4")));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(newest_video(&dir, None), None);
    }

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
