//! The selection rectangle and how the mouse changes it. Knows nothing about windows.

use crate::geometry::{MIN_SELECTION, Rect, from_drag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Outside,
    Inside,
    /// -1 is the left or top edge, 1 the right or bottom one, 0 neither.
    Edge { x: i8, y: i8 },
}

enum Drag {
    New { from: (i32, i32), previous: Option<Rect> },
    Move { from: (i32, i32), start: Rect },
    Resize { from: (i32, i32), start: Rect, x: i8, y: i8 },
}

pub struct Model {
    desktop: Rect,
    selection: Option<Rect>,
    drag: Option<Drag>,
    /// Whether the mouse ended on the left and at the top when the area was drawn.
    corner: (bool, bool),
}

fn clamp(p: (i32, i32), r: Rect) -> (i32, i32) {
    (p.0.clamp(r.x, r.right()), p.1.clamp(r.y, r.bottom()))
}

impl Model {
    pub fn new(desktop: Rect) -> Self {
        Self { desktop, selection: None, drag: None, corner: (false, false) }
    }

    pub fn selection(&self) -> Option<Rect> {
        self.selection
    }

    pub fn corner(&self) -> (bool, bool) {
        self.corner
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// `reach` is how far from an edge it can still be grabbed.
    pub fn hit(&self, p: (i32, i32), reach: i32) -> Hit {
        let Some(s) = self.selection else { return Hit::Outside };
        let near = Rect { x: s.x - reach, y: s.y - reach, w: s.w + 2 * reach, h: s.h + 2 * reach };
        if !near.contains(p) {
            return Hit::Outside;
        }
        let side = |v: i32, low: i32, high: i32| match ((v - low).abs(), (v - high).abs()) {
            (a, b) if a.min(b) > reach => 0,
            (a, b) if a < b => -1,
            _ => 1,
        };
        match (side(p.0, s.x, s.right()), side(p.1, s.y, s.bottom())) {
            (0, 0) => Hit::Inside,
            (x, y) => Hit::Edge { x, y },
        }
    }

    pub fn press(&mut self, p: (i32, i32), reach: i32) {
        self.drag = Some(match (self.hit(p, reach), self.selection) {
            (Hit::Inside, Some(start)) => Drag::Move { from: p, start },
            (Hit::Edge { x, y }, Some(start)) => Drag::Resize { from: p, start, x, y },
            (_, previous) => Drag::New { from: clamp(p, self.desktop), previous },
        });
    }

    pub fn moved(&mut self, p: (i32, i32)) {
        let d = self.desktop;
        match &self.drag {
            None => {}
            Some(Drag::New { from, previous }) => {
                if let Some(new) = from_drag(*from, clamp(p, d)) {
                    self.selection = Some(new);
                    self.corner = (p.0 < from.0, p.1 < from.1);
                } else {
                    self.selection = *previous;
                }
            }
            Some(Drag::Move { from, start }) => {
                let x = (start.x + p.0 - from.0).clamp(d.x, d.right() - start.w);
                let y = (start.y + p.1 - from.1).clamp(d.y, d.bottom() - start.h);
                self.selection = Some(Rect { x, y, ..*start });
            }
            Some(Drag::Resize { from, start, x, y }) => {
                let (mut a, mut b) = ((start.x, start.y), (start.right(), start.bottom()));
                let (dx, dy) = (p.0 - from.0, p.1 - from.1);
                match x {
                    -1 => a.0 += dx,
                    1 => b.0 += dx,
                    _ => {}
                }
                match y {
                    -1 => a.1 += dy,
                    1 => b.1 += dy,
                    _ => {}
                }
                let (a, b) = (clamp(a, d), clamp(b, d));
                // Too thin to use: keep the last good size.
                if (a.0 - b.0).abs() >= MIN_SELECTION && (a.1 - b.1).abs() >= MIN_SELECTION {
                    self.selection = from_drag(a, b);
                }
            }
        }
    }

    /// Selects a whole window that was clicked.
    pub fn choose(&mut self, r: Rect) {
        self.corner = (false, false);
        self.selection = whole(r, self.desktop).or(self.selection);
    }

    pub fn desktop(&self) -> Rect {
        self.desktop
    }

    pub fn release(&mut self) {
        self.drag = None;
    }
}

/// The part of a window that can be selected.
pub fn whole(window: Rect, desktop: Rect) -> Option<Rect> {
    from_drag(clamp((window.x, window.y), desktop), clamp((window.right(), window.bottom()), desktop))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: Rect = Rect { x: 0, y: 0, w: 1000, h: 800 };

    fn r(x: i32, y: i32, w: i32, h: i32) -> Option<Rect> {
        Some(Rect { x, y, w, h })
    }

    #[test]
    fn window_past_the_edge_is_selected_up_to_it() {
        assert_eq!(whole(Rect { x: 900, y: -50, w: 300, h: 200 }, DESK), r(900, 0, 100, 150));
        assert_eq!(whole(Rect { x: 10, y: 20, w: 300, h: 200 }, DESK), r(10, 20, 300, 200));
    }

    fn drag(m: &mut Model, from: (i32, i32), to: (i32, i32)) {
        m.press(from, 8);
        m.moved(((from.0 + to.0) / 2, (from.1 + to.1) / 2));
        m.moved(to);
        m.release();
    }

    fn with_selection() -> Model {
        let mut m = Model::new(DESK);
        drag(&mut m, (100, 100), (300, 250));
        assert_eq!(m.selection(), r(100, 100, 200, 150));
        m
    }

    #[test]
    fn dragging_selects_and_shows_the_area_meanwhile() {
        let mut m = Model::new(DESK);
        m.press((300, 250), 8);
        m.moved((100, 100));
        assert!(m.dragging());
        assert_eq!(m.selection(), r(100, 100, 200, 150));
        m.release();
        assert!(!m.dragging());
        assert_eq!(m.selection(), r(100, 100, 200, 150));
    }

    #[test]
    fn click_without_dragging_selects_nothing() {
        let mut m = Model::new(DESK);
        drag(&mut m, (50, 50), (52, 51));
        assert_eq!(m.selection(), None);
    }

    #[test]
    fn chosen_window_is_cut_to_the_desktop() {
        let mut m = Model::new(DESK);
        m.choose(Rect { x: -50, y: 700, w: 200, h: 300 });
        assert_eq!(m.selection(), r(0, 700, 150, 100));
        m.choose(Rect { x: 1200, y: 0, w: 200, h: 300 });
        assert_eq!(m.selection(), r(0, 700, 150, 100));
    }

    #[test]
    fn edges_and_corners_resize_even_past_the_other_side() {
        let mut m = with_selection();
        drag(&mut m, (300, 175), (400, 500));
        assert_eq!(m.selection(), r(100, 100, 300, 150));
        drag(&mut m, (100, 100), (150, 120));
        assert_eq!(m.selection(), r(150, 120, 250, 130));
        drag(&mut m, (400, 200), (50, 200));
        assert_eq!(m.selection(), r(50, 120, 100, 130));
    }

    #[test]
    fn moving_stays_on_the_desktop() {
        let mut m = with_selection();
        drag(&mut m, (200, 175), (220, 165));
        assert_eq!(m.selection(), r(120, 90, 200, 150));
        drag(&mut m, (200, 175), (-5000, 5000));
        assert_eq!(m.selection(), r(0, 650, 200, 150));
    }

    #[test]
    fn dragging_outside_starts_again_but_a_click_keeps_the_selection() {
        let mut m = with_selection();
        drag(&mut m, (600, 600), (601, 601));
        assert_eq!(m.selection(), r(100, 100, 200, 150));
        drag(&mut m, (600, 600), (700, 650));
        assert_eq!(m.selection(), r(600, 600, 100, 50));
    }

    #[test]
    fn selection_never_leaves_the_desktop() {
        let mut m = Model::new(DESK);
        drag(&mut m, (900, 700), (2000, 2000));
        assert_eq!(m.selection(), r(900, 700, 100, 100));
    }

    #[test]
    fn hit_tells_what_is_under_the_mouse() {
        let m = with_selection();
        assert_eq!(m.hit((200, 170), 8), Hit::Inside);
        assert_eq!(m.hit((500, 500), 8), Hit::Outside);
        assert_eq!(m.hit((102, 98), 8), Hit::Edge { x: -1, y: -1 });
        assert_eq!(m.hit((300, 170), 8), Hit::Edge { x: 1, y: 0 });
    }
}
