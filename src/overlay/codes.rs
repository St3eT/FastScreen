//! Looks for a QR code in the selection, in the background.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::app::{Msg, post};
use crate::code;
use crate::geometry::Rect;
use crate::screenshot::Image;

/// After this long a new selection does not wait for the old one.
const PATIENCE: Duration = Duration::from_secs(3);
/// Searches running in the whole program, which cannot be stopped.
static SEARCHES: AtomicUsize = AtomicUsize::new(0);
const MOST: usize = 2;

/// Filled when the search ends.
type Answer = Arc<Mutex<Option<Option<String>>>>;

#[derive(Default)]
pub struct Codes {
    /// What is being searched, one selection at a time.
    running: Option<(Rect, Instant, Answer)>,
    /// The last searched selection and its code.
    last: Option<(Rect, Option<String>)>,
}

impl Codes {
    /// Starts looking when `sel` has not been searched yet. [`Msg::CodeRead`] tells about the end.
    pub fn look(&mut self, sel: Rect, crop: impl FnOnce(Rect) -> Image) {
        if let Some((r, _, answer)) = &self.running {
            let text = answer.lock().unwrap().take();
            if let Some(text) = text {
                self.last = Some((*r, text));
                self.running = None;
            }
        }
        let busy = self.running.as_ref().is_some_and(|(r, began, _)| *r == sel || began.elapsed() < PATIENCE);
        if busy || self.last.as_ref().is_some_and(|(r, _)| *r == sel) || SEARCHES.load(Ordering::SeqCst) >= MOST {
            return;
        }
        let answer = Answer::default();
        let (image, to) = (crop(sel), answer.clone());
        SEARCHES.fetch_add(1, Ordering::SeqCst);
        let search = move || {
            // The library gives up on some strange pictures with a panic.
            let text = catch_unwind(AssertUnwindSafe(|| code::read(&image))).unwrap_or(None);
            *to.lock().unwrap() = Some(text);
            SEARCHES.fetch_sub(1, Ordering::SeqCst);
            post(Msg::CodeRead);
        };
        match thread::Builder::new().name("codes".into()).spawn(search) {
            Ok(_) => self.running = Some((sel, Instant::now(), answer)),
            Err(_) => {
                SEARCHES.fetch_sub(1, Ordering::SeqCst);
            }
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
    fn next_selection_is_searched_after_a_crash() {
        let mut c = Codes::default();
        let (a, b) = (Rect { x: 0, y: 0, w: 5, h: 5 }, Rect { x: 1, y: 0, w: 5, h: 5 });
        // Too few pixels for its size.
        c.look(a, |_| Image { w: 50, h: 50, bgra: Vec::new() });
        for _ in 0..400 {
            c.look(b, |_| picture("two", 3, (0, 255)));
            thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(c.text(b), Some("two"));
    }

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
