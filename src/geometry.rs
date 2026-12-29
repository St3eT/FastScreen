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

/// A window of another program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    /// Known only to the system.
    pub handle: isize,
    pub rect: Rect,
}

/// Whether another window lies over a part of `window`. The top one is first.
pub fn is_covered(window: isize, windows: &[WindowInfo]) -> bool {
    let Some(at) = windows.iter().position(|w| w.handle == window) else { return false };
    let r = windows[at].rect;
    windows[..at].iter().any(|w| w.rect.x < r.right() && r.x < w.rect.right() && w.rect.y < r.bottom() && r.y < w.rect.bottom())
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

/// Which part of a picture goes where in the video, so that all of it is seen
/// and keeps its shape.
pub fn letterbox((w, h): (u32, u32), (out_w, out_h): (u32, u32)) -> (Rect, Rect) {
    let rect = |x: u32, y: u32, w: u32, h: u32| Rect { x: x as i32, y: y as i32, w: w as i32, h: h as i32 };
    // One pixel more is left out, scaling would make everything soft.
    if w >= out_w && h >= out_h && w - out_w <= 1 && h - out_h <= 1 {
        return (rect(0, 0, out_w, out_h), rect(0, 0, out_w, out_h));
    }
    let scale = (f64::from(out_w) / f64::from(w)).min(f64::from(out_h) / f64::from(h));
    let side = |v: u32, most: u32| ((f64::from(v) * scale).round() as u32).clamp(1, most);
    let (fit_w, fit_h) = (side(w, out_w), side(h, out_h));
    (rect(0, 0, w, h), rect((out_w - fit_w) / 2, (out_h - fit_h) / 2, fit_w, fit_h))
}

/// Size of the encoded video: scaled down to `max` if needed, always even.
pub fn video_size(w: i32, h: i32, max: (u32, u32)) -> (u32, u32) {
    let (w, h) = (w.max(2) as f64, h.max(2) as f64);
    let scale = (max.0 as f64 / w).min(max.1 as f64 / h).min(1.0);
    let even = |v: f64| ((v * scale + 1e-6) as u32 & !1).max(2);
    (even(w), even(h))
}

/// `r` with another size, where the point `at` inside stays under the mouse.
pub fn resized(r: Rect, at: (f32, f32), (w, h): (i32, i32)) -> Rect {
    let move_by = |at: f32, from: i32, to: i32| (at.clamp(0.0, from as f32) * (from - to) as f32 / from.max(1) as f32).round() as i32;
    Rect { x: r.x + move_by(at.0, r.w, w), y: r.y + move_by(at.1, r.h, h), w, h }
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

/// Like [`toolbar_position`], with the last button at the corner where the mouse
/// ended. `corner` says whether that is on the left and at the top.
pub fn toolbar_at_corner(sel: Rect, bar: (i32, i32), button: i32, corner: (bool, bool), monitor: Rect) -> (i32, i32) {
    let (mut x, mut y) = toolbar_position(sel, bar, monitor);
    if corner.0 {
        x = (sel.x + button - bar.0).max(monitor.x + MARGIN).min(x);
    }
    let above = sel.y - bar.1 - MARGIN;
    if corner.1 && above >= monitor.y {
        y = above;
    }
    (x, y)
}

/// Top-left corner of the drawing tools: right of the selection, else left, else inside.
/// Never over `bar`, the toolbar.
pub fn tools_position(sel: Rect, tools: (i32, i32), bar: Rect, monitor: Rect) -> (i32, i32) {
    let (w, h) = tools;
    let y = sel.y.min(monitor.bottom() - h - MARGIN).max(monitor.y + MARGIN);
    let place = |x: i32, y: i32| Rect { x, y, w, h };
    let apart = |a: Rect, b: Rect| a.right() <= b.x || a.x >= b.right() || a.bottom() <= b.y || a.y >= b.bottom();
    let inside = (sel.right() - w - MARGIN).min(monitor.right() - w - MARGIN).max(monitor.x + MARGIN);
    let above = (bar.y - h - MARGIN).max(monitor.y + MARGIN);
    [
        place(sel.right() + MARGIN, y),
        place(sel.x - w - MARGIN, y),
        place(inside, y),
        place(inside, above),
        place(bar.x - w - MARGIN, y),
        place(bar.right() + MARGIN, y),
    ]
    .into_iter()
    .find(|r| monitor.encloses(*r) && apart(*r, bar))
    .map_or((inside, y), |r| (r.x, r.y))
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorInfo {
    /// What the system calls it.
    pub handle: isize,
    pub rect: Rect,
    /// 1.0 at 100 % scaling.
    pub scale: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONS: [Rect; 2] = [Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: -2560, y: 0, w: 2560, h: 1440 }];

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn point_under_the_mouse_stays_when_resized() {
        let r = Rect { x: 100, y: 200, w: 400, h: 200 };
        assert_eq!(resized(r, (0.0, 0.0), (200, 100)), Rect { x: 100, y: 200, w: 200, h: 100 });
        assert_eq!(resized(r, (400.0, 100.0), (200, 100)), Rect { x: 300, y: 250, w: 200, h: 100 });
    }

    #[test]
    fn picture_of_another_size_is_seen_whole() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(letterbox((640, 360), (640, 360)), (r(0, 0, 640, 360), r(0, 0, 640, 360)));
        assert_eq!(letterbox((641, 361), (640, 360)), (r(0, 0, 640, 360), r(0, 0, 640, 360)));
        // Twice as large, wider, narrower.
        assert_eq!(letterbox((1280, 720), (640, 360)), (r(0, 0, 1280, 720), r(0, 0, 640, 360)));
        assert_eq!(letterbox((1280, 360), (640, 360)), (r(0, 0, 1280, 360), r(0, 90, 640, 180)));
        assert_eq!(letterbox((100, 100), (640, 360)), (r(0, 0, 100, 100), r(140, 0, 360, 360)));
    }

    #[test]
    fn tools_never_cover_the_toolbar_or_leave_the_monitor() {
        let (tools, bar) = ((44, 236), (366, 44));
        for m in MONS {
            for sel in [
                r(500, 300, 600, 400),
                r(0, 0, m.w, m.h),
                r(0, 0, 40, 40),
                r(m.w - 40, m.h - 40, 40, 40),
                r(m.w - 700, 100, 700, m.h - 100),
                r(0, 500, m.w, 60),
            ] {
                let sel = Rect { x: sel.x + m.x, ..sel };
                let (x, y) = toolbar_position(sel, bar, m);
                let bar = r(x, y, bar.0, bar.1);
                let (x, y) = tools_position(sel, tools, bar, m);
                let t = r(x, y, tools.0, tools.1);
                assert!(m.encloses(t), "{sel:?} {t:?}");
                assert!(t.right() <= bar.x || t.x >= bar.right() || t.bottom() <= bar.y || t.y >= bar.bottom(), "{sel:?} {t:?} {bar:?}");
            }
        }
        // Normally right next to the selection.
        let sel = r(500, 300, 600, 400);
        assert_eq!(tools_position(sel, tools, r(734, 708, 366, 44), MONS[0]), (1108, 300));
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
    fn a_window_is_covered_only_by_those_above_it() {
        let w = |handle, x| WindowInfo { handle, rect: r(x, 0, 100, 100) };
        let windows = [w(1, 0), w(2, 50), w(3, 200), w(4, 300)];
        assert_eq!([1, 2, 3, 4, 5].map(|h| is_covered(h, &windows)), [false, true, false, false, false]);
    }

    #[test]
    fn last_button_is_where_the_mouse_ended() {
        let (m, bar) = (MONS[0], (300, 40));
        let sel = r(800, 300, 600, 400);
        let at = |corner| toolbar_at_corner(sel, bar, 80, corner, m);
        assert_eq!(at((false, false)), toolbar_position(sel, bar, m));
        assert_eq!(at((true, false)), (580, 708));
        assert_eq!(at((false, true)), (1100, 252));
        assert_eq!(at((true, true)), (580, 252));
        // No room: stays on the monitor.
        assert_eq!(toolbar_at_corner(r(0, 0, 600, 400), bar, 80, (true, true), m), (8, 408));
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
