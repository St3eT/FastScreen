//! Clicks and shortcuts in a video. Not here yet, so they are not offered.

use crate::geometry::Rect;
use crate::recorder::Res;
use crate::settings::Hotkey;

pub const AVAILABLE: bool = false;

pub struct Watcher(());

impl Watcher {
    pub fn new(_region: Rect, _monitor: isize, _window: Option<isize>, _own: Option<Hotkey>) -> Watcher {
        Watcher(())
    }

    pub fn look(&mut self, _now: i64, _running: bool) {}

    pub fn over<T>(&mut self, frame: &T, _now: i64, write: impl FnOnce(&T) -> Res<()>) -> Res<()> {
        write(frame)
    }
}
