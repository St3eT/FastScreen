//! The picture from the camera shown over the recorded area. It is an ordinary
//! window, so it gets into the video together with the screen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::app::{Msg, post};
use crate::clip::shrink;
use crate::geometry::{MARGIN, MonitorInfo, Rect};
use crate::platform::Result;
use crate::platform::camera::{Camera, Switch};
use crate::screenshot::Image;
use crate::ui::canvas::Bitmap;
use crate::ui::widgets::{Pointer, Ui};
use crate::ui::window::{Kind, View, Window};

const WIDTH: f32 = 240.0;

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    picture: Mutex<Option<Image>>,
    switch: Mutex<Option<Switch>>,
}

/// The camera is on until dropped.
pub struct Bubble {
    shared: Arc<Shared>,
    window: Option<Window>,
    place: Rect,
    scale: f32,
}

/// Bottom right corner of the area, with sides 4 : 3.
fn place(region: Rect, scale: f32) -> Rect {
    let margin = (MARGIN as f32 * 2.0 * scale) as i32;
    let w = ((WIDTH * scale) as i32).min(region.w / 3).min(region.h / 2 * 4 / 3).max(40);
    let h = w * 3 / 4;
    Rect { x: region.right() - w - margin, y: region.bottom() - h - margin, w, h }
}

/// The largest part of the picture from its middle with the shape of the window.
fn cut(image: Image, (w, h): (u32, u32)) -> Image {
    let keep = (image.w.min(image.h * w / h).max(1), image.h.min(image.w * h / w).max(1));
    let (left, top) = ((image.w - keep.0) / 2, (image.h - keep.1) / 2);
    let rows = (top..top + keep.1).flat_map(|y| {
        let at = ((y * image.w + left) * 4) as usize;
        &image.bgra[at..at + keep.0 as usize * 4]
    });
    let part = Image { w: keep.0, h: keep.1, bgra: rows.copied().collect() };
    shrink(&part, (w, h))
}

impl Bubble {
    /// The window appears when the camera is ready, after [`Msg::CameraReady`].
    pub fn start(id: String, region: Rect, monitor: MonitorInfo) -> std::io::Result<Bubble> {
        let place = place(region, monitor.scale);
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        thread::Builder::new().name("camera".into()).spawn(move || {
            let mut shown = false;
            let mut go = || {
                let mut camera = Camera::open(&id)?;
                *s.switch.lock().unwrap() = Some(camera.switch());
                while !s.stop.load(Ordering::SeqCst) {
                    let picture = cut(camera.read()?, (place.w as u32, place.h as u32));
                    *s.picture.lock().unwrap() = Some(picture);
                    if !std::mem::replace(&mut shown, true) {
                        post(Msg::CameraReady);
                    }
                }
                Ok(())
            };
            let result: crate::recorder::Res<()> = go();
            if let Err(e) = result
                && !s.stop.load(Ordering::SeqCst)
            {
                post(Msg::CameraLost(e.to_string()));
            }
        })?;
        Ok(Bubble { shared, window: None, place, scale: monitor.scale })
    }

    pub fn show(&mut self) -> Result<()> {
        if self.window.is_none() {
            let view = Picture { shared: self.shared.clone(), picture: None, bitmap: None };
            let w = Window::create(Kind::Recorded, "FastScreen", self.place, self.scale, Box::new(view))?;
            w.set_timer(30);
            self.window = Some(w);
        }
        Ok(())
    }
}

impl Drop for Bubble {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // A camera that stopped sending pictures would otherwise stay on.
        // Not here, because its driver can take a while.
        if let Some(s) = self.shared.switch.lock().unwrap().take() {
            let _ = thread::Builder::new().spawn(move || s.off());
        }
        if let Some(w) = self.window.take().filter(|w| w.exists()) {
            w.destroy();
        }
    }
}

struct Picture {
    shared: Arc<Shared>,
    picture: Option<Image>,
    bitmap: Option<Bitmap>,
}

impl View for Picture {
    fn build(&mut self, ui: &mut Ui) {
        if let Some(new) = self.shared.picture.lock().unwrap().take() {
            self.picture = Some(new);
            self.bitmap = None;
        }
        if let (Some(c), Some(p)) = (ui.canvas, &self.picture) {
            if self.bitmap.is_none() {
                self.bitmap = c.bitmap(p.w, p.h, &p.bgra).ok();
            }
            if let Some(b) = &self.bitmap {
                c.image(b, ui.area);
            }
        }
        ui.pointer = Pointer::Move;
        if ui.input.pressed {
            ui.drag_window = true;
        }
    }

    fn device_lost(&mut self) {
        self.bitmap = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_is_in_the_corner_and_never_hides_much() {
        let r = place(Rect { x: 100, y: 200, w: 1920, h: 1080 }, 1.0);
        assert_eq!(r, Rect { x: 1764, y: 1084, w: 240, h: 180 });
        for region in [Rect { x: 0, y: 0, w: 300, h: 900 }, Rect { x: 0, y: 0, w: 900, h: 200 }] {
            let r = place(region, 1.5);
            assert!(region.encloses(r) && r.w <= region.w / 3 && r.h <= region.h / 2, "{r:?}");
        }
    }

    #[test]
    fn wide_picture_loses_its_sides() {
        // Columns 0 to 7, two rows.
        let row: Vec<u8> = (0..8).flat_map(|x| [x, x, x, 255]).collect();
        let small = cut(Image { w: 8, h: 2, bgra: row.repeat(2) }, (2, 2));
        assert_eq!((small.w, small.h, small.bgra[0], small.bgra[4]), (2, 2, 3, 4));
    }
}
