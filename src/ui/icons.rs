//! The program's own icons, drawn with lines so they are sharp at every size.

use super::canvas::{Canvas, R};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Save,
    Copy,
    Settings,
    Close,
    Pause,
    Play,
    Stop,
    Delete,
    Down,
    Check,
    Undo,
    Redo,
    Record,
    Watermark,
    Pin,
    Text,
}

type Point = (f32, f32);

/// `n` points of an arc around (x, y), angles in turns from the right, clockwise.
fn arc((x, y): Point, radius: f32, from: f32, to: f32, n: usize) -> impl Iterator<Item = Point> {
    (0..n).map(move |i| {
        let a = (from + (to - from) * i as f32 / (n - 1) as f32) * std::f32::consts::TAU;
        (x + radius * a.cos(), y + radius * a.sin())
    })
}

/// Outline of a cog with eight teeth.
fn cog() -> Vec<Point> {
    let corners = [(-0.034, 6.5), (0.034, 6.5), (0.042, 4.9), (0.083, 4.9)];
    let tooth = |i: usize| corners.map(|(a, radius)| ((i as f32 / 8.0 + a) * std::f32::consts::TAU, radius));
    (0..8).flat_map(tooth).map(|(a, radius)| (8.0 + radius * a.cos(), 8.0 + radius * a.sin())).collect()
}

/// Draws in a square of `size` in the middle of `r`. The square has 16 units;
/// lines between them (at .5) fall exactly on pixels at 100 % scaling.
pub fn draw(c: &Canvas, icon: Icon, r: R, size: f32, rgb: u32) {
    let (left, top) = ((r.x + (r.w - size) / 2.0).round(), (r.y + (r.h - size) / 2.0).round());
    let unit = size / 16.0;
    let place = |points: &[Point]| points.iter().map(|p| (left + p.0 * unit, top + p.1 * unit)).collect::<Vec<_>>();
    let thick = |points: &[Point], closed: bool, width: f32| c.line(&place(points), closed, (width * unit).max(1.0), rgb, 1.0);
    let line = |points: &[Point]| thick(points, false, 1.0);
    let outline = |points: &[Point]| thick(points, true, 1.0);
    let fill = |points: &[Point]| c.polygon(&place(points), rgb);
    let bar = |x: f32, y: f32, w: f32, h: f32| fill(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
    match icon {
        Icon::Save => {
            outline(&[(2.5, 2.5), (11.5, 2.5), (13.5, 4.5), (13.5, 13.5), (2.5, 13.5)]);
            line(&[(5.5, 2.5), (5.5, 5.5), (10.5, 5.5), (10.5, 2.5)]);
            line(&[(4.5, 13.5), (4.5, 8.5), (11.5, 8.5), (11.5, 13.5)]);
        }
        Icon::Copy => {
            outline(&[(5.5, 5.5), (13.5, 5.5), (13.5, 14.5), (5.5, 14.5)]);
            line(&[(5.5, 10.5), (2.5, 10.5), (2.5, 1.5), (10.5, 1.5), (10.5, 5.5)]);
        }
        Icon::Settings => {
            outline(&cog());
            outline(&arc((8.0, 8.0), 2.2, 0.0, 1.0, 25).collect::<Vec<_>>());
        }
        Icon::Close => {
            line(&[(3.0, 3.0), (13.0, 13.0)]);
            line(&[(13.0, 3.0), (3.0, 13.0)]);
        }
        Icon::Pause => {
            bar(4.0, 3.0, 3.0, 10.0);
            bar(9.0, 3.0, 3.0, 10.0);
        }
        Icon::Play => fill(&[(4.0, 2.5), (13.0, 8.0), (4.0, 13.5)]),
        Icon::Stop => bar(3.0, 3.0, 10.0, 10.0),
        Icon::Delete => {
            line(&[(2.0, 3.5), (14.0, 3.5)]);
            line(&[(5.5, 3.5), (5.5, 1.5), (10.5, 1.5), (10.5, 3.5)]);
            line(&[(3.5, 3.5), (4.5, 14.5), (11.5, 14.5), (12.5, 3.5)]);
            line(&[(6.5, 6.5), (6.5, 11.5)]);
            line(&[(9.5, 6.5), (9.5, 11.5)]);
        }
        Icon::Down => thick(&[(1.5, 5.0), (8.0, 11.5), (14.5, 5.0)], false, 1.6),
        Icon::Check => thick(&[(1.5, 8.5), (6.0, 13.0), (14.5, 4.0)], false, 2.0),
        Icon::Undo => {
            let turn = arc((9.5, 10.0), 3.5, -0.25, 0.25, 17);
            line(&[(2.5, 6.5)].into_iter().chain(turn).chain([(6.0, 13.5)]).collect::<Vec<_>>());
            line(&[(6.5, 2.5), (2.5, 6.5), (6.5, 10.5)]);
        }
        Icon::Redo => {
            let turn = arc((6.5, 10.0), 3.5, -0.25, -0.75, 17);
            line(&[(13.5, 6.5)].into_iter().chain(turn).chain([(10.0, 13.5)]).collect::<Vec<_>>());
            line(&[(9.5, 2.5), (13.5, 6.5), (9.5, 10.5)]);
        }
        Icon::Record => {
            outline(&arc((8.0, 8.0), 6.5, 0.0, 1.0, 49).collect::<Vec<_>>());
            fill(&arc((8.0, 8.0), 4.0, 0.0, 1.0, 33).collect::<Vec<_>>());
        }
        Icon::Pin => {
            line(&[(5.5, 1.5), (10.5, 1.5)]);
            line(&[(6.5, 1.5), (6.5, 6.5), (3.5, 9.5), (12.5, 9.5), (9.5, 6.5), (9.5, 1.5)]);
            line(&[(8.0, 9.5), (8.0, 15.0)]);
        }
        Icon::Text => {
            for (x, y) in [(1.5, 1.5), (14.5, 1.5), (14.5, 14.5), (1.5, 14.5)] {
                let inside = |v: f32| if v < 8.0 { v + 3.0 } else { v - 3.0 };
                line(&[(inside(x), y), (x, y), (x, inside(y))]);
            }
            thick(&[(4.5, 5.0), (11.5, 5.0)], false, 1.4);
            thick(&[(8.0, 5.0), (8.0, 12.0)], false, 1.4);
        }
        Icon::Watermark => {
            outline(&[(1.5, 1.5), (14.5, 1.5), (14.5, 14.5), (1.5, 14.5)]);
            thick(&[(4.0, 8.0), (8.0, 4.0)], false, 1.6);
            thick(&[(4.0, 12.0), (12.0, 4.0)], false, 1.6);
            thick(&[(8.0, 12.0), (12.0, 8.0)], false, 1.6);
        }
    }
}
