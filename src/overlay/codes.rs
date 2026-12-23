//! Looks for a QR code in the selection, in the background.

use std::sync::{Arc, Mutex};
use std::thread;

use crate::app::{Msg, post};
use crate::code;
use crate::geometry::Rect;
use crate::screenshot::Image;

#[derive(Default)]
pub struct Codes {
    /// What is being searched, one selection at a time.
    running: Option<Rect>,
    answer: Arc<Mutex<Option<Option<String>>>>,
    /// The last searched selection and its code.
    last: Option<(Rect, Option<String>)>,
}

impl Codes {
    /// Starts looking when `sel` has not been searched yet. [`Msg::CodeRead`] tells about the end.
    pub fn look(&mut self, sel: Rect, crop: impl FnOnce(Rect) -> Image) {
        if let Some(r) = self.running
            && let Some(text) = self.answer.lock().unwrap().take()
        {
            self.running = None;
            self.last = Some((r, text));
        }
        if self.running.is_some() || self.last.as_ref().is_some_and(|(r, _)| *r == sel) {
            return;
        }
        let (image, answer) = (crop(sel), self.answer.clone());
        let search = move || {
            let text = code::read(&image);
            *answer.lock().unwrap() = Some(text);
            post(Msg::CodeRead);
        };
        if thread::Builder::new().name("codes".into()).spawn(search).is_ok() {
            self.running = Some(sel);
        }
    }

    pub fn text(&self, sel: Rect) -> Option<&str> {
        self.last.as_ref().filter(|(r, _)| *r == sel)?.1.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::tests::picture;

    #[test]
    fn code_belongs_only_to_its_selection() {
        let mut c = Codes::default();
        let (a, b) = (Rect { x: 0, y: 0, w: 5, h: 5 }, Rect { x: 1, y: 0, w: 5, h: 5 });
        let mut wait = |sel, text: &str| {
            while c.text(sel).is_none() {
                c.look(sel, |_| picture(text, 3, (0, 255)));
                thread::sleep(std::time::Duration::from_millis(5));
            }
            (c.text(a).map(str::to_owned), c.text(b).map(str::to_owned))
        };
        assert_eq!(wait(a, "one"), (Some("one".into()), None));
        assert_eq!(wait(b, "two"), (None, Some("two".into())));
    }
}
