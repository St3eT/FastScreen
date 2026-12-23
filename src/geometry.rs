//! Rectangles in physical pixels of the virtual desktop.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom()
    }

    pub fn encloses(self, r: Rect) -> bool {
        r.x >= self.x && r.y >= self.y && r.right() <= self.right() && r.bottom() <= self.bottom()
    }
}

/// Why a selection cannot be recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordBlock {
    TooSmall,
    MultipleMonitors,
}

/// Selections smaller than this in either direction count as a click.
pub const MIN_SELECTION: i32 = 8;
/// Smallest region the encoder is asked to handle.
pub const MIN_VIDEO: i32 = 64;
/// Gap between the selection, the toolbar and the monitor edge.
pub const MARGIN: i32 = 8;

pub fn from_drag(a: (i32, i32), b: (i32, i32)) -> Option<Rect> {
    let r = Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() };
    (r.w >= MIN_SELECTION && r.h >= MIN_SELECTION).then_some(r)
}

pub fn monitor_containing(r: Rect, monitors: &[Rect]) -> Option<usize> {
    monitors.iter().position(|m| m.encloses(r))
}

pub fn can_record(r: Rect, monitors: &[Rect]) -> Result<usize, RecordBlock> {
    if r.w < MIN_VIDEO || r.h < MIN_VIDEO {
        return Err(RecordBlock::TooSmall);
    }
    monitor_containing(r, monitors).ok_or(RecordBlock::MultipleMonitors)
}

/// Size of the encoded video: scaled down to `max` if needed, always even.
pub fn video_size(w: i32, h: i32, max: (u32, u32)) -> (u32, u32) {
    let (w, h) = (w.max(2) as f64, h.max(2) as f64);
    let scale = (max.0 as f64 / w).min(max.1 as f64 / h).min(1.0);
    let even = |v: f64| ((v * scale + 1e-6) as u32 & !1).max(2);
    (even(w), even(h))
}

/// Top-left corner of the toolbar: below the selection, else above, else inside.
pub fn toolbar_position(sel: Rect, bar: (i32, i32), monitor: Rect) -> (i32, i32) {
    let lowest = monitor.bottom() - bar.1 - MARGIN;
    let above = sel.y - bar.1 - MARGIN;
    let y = if sel.bottom() + MARGIN <= monitor.bottom() - bar.1 {
        sel.bottom() + MARGIN
    } else if above >= monitor.y {
        above
    } else {
        lowest
    };
    let x = (sel.right() - bar.0).min(monitor.right() - bar.0 - MARGIN).max(monitor.x + MARGIN);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONS: [Rect; 2] = [Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: -2560, y: 0, w: 2560, h: 1440 }];

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn drag_in_any_direction_gives_a_normal_rect() {
        assert_eq!(from_drag((100, 80), (20, 30)), Some(r(20, 30, 80, 50)));
    }

    #[test]
    fn click_or_sliver_selects_nothing() {
        assert_eq!(from_drag((10, 10), (12, 300)), None);
        assert_eq!(from_drag((10, 10), (10, 10)), None);
        assert_eq!(from_drag((10, 10), (18, 18)), Some(r(10, 10, 8, 8)));
    }

    #[test]
    fn finds_the_monitor_left_of_primary() {
        assert_eq!(monitor_containing(r(-500, 10, 400, 300), &MONS), Some(1));
        assert_eq!(monitor_containing(r(-50, 0, 100, 100), &MONS), None);
    }

    #[test]
    fn recording_needs_one_monitor_and_a_minimum_size() {
        assert_eq!(can_record(r(-50, 0, 100, 100), &MONS), Err(RecordBlock::MultipleMonitors));
        assert_eq!(can_record(r(0, 0, 63, 100), &MONS), Err(RecordBlock::TooSmall));
        assert_eq!(can_record(r(0, 0, 64, 64), &MONS), Ok(0));
    }

    #[test]
    fn video_size_is_even_and_fits_the_encoder() {
        assert_eq!(video_size(1281, 721, (4096, 2304)), (1280, 720));
        assert_eq!(video_size(5120, 1440, (4096, 2304)), (4096, 1152));
        assert_eq!(video_size(1440, 5120, (4096, 2304)), (648, 2304));
    }

    #[test]
    fn toolbar_goes_below_then_above_then_inside() {
        let m = MONS[0];
        assert_eq!(toolbar_position(r(100, 100, 600, 400), (300, 40), m), (400, 508));
        assert_eq!(toolbar_position(r(100, 600, 600, 470), (300, 40), m), (400, 552));
        assert_eq!(toolbar_position(m, (300, 40), m), (1612, 1032));
        // Never past the left edge of the monitor.
        assert_eq!(toolbar_position(r(10, 100, 50, 50), (300, 40), m), (8, 158));
    }
}
