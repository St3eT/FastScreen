//! The text repeated over a picture, and how it is typed.

/// Longest text. More would not fit into a usual picture.
const LONGEST: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watermark {
    on: bool,
    text: String,
    typing: bool,
    /// The whole text is chosen, so typing replaces it.
    chosen: bool,
}

impl Watermark {
    pub fn new(on: bool, text: &str) -> Self {
        Self { on, text: text.to_owned(), ..Default::default() }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn is_chosen(&self) -> bool {
        self.chosen
    }

    /// What belongs into the picture.
    pub fn shown(&self) -> Option<&str> {
        Some(self.text.trim()).filter(|t| self.on && !t.is_empty())
    }

    /// Turns it on and offers the last text.
    pub fn open(&mut self) {
        self.on = true;
        self.typing = true;
        self.chosen = !self.text.is_empty();
    }

    pub fn type_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        if std::mem::take(&mut self.chosen) {
            self.text.clear();
        }
        if self.text.chars().count() < LONGEST {
            self.text.push(c);
        }
    }

    pub fn erase(&mut self) {
        if std::mem::take(&mut self.chosen) {
            self.text.clear();
        }
        self.text.pop();
    }

    /// Without a text it is off.
    pub fn finish(&mut self) {
        self.typing = false;
        self.chosen = false;
        self.text = self.text.trim().to_owned();
        self.on &= !self.text.is_empty();
    }

    /// Keeps the text for the next time.
    pub fn turn_off(&mut self) {
        self.finish();
        self.on = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(w: &mut Watermark, text: &str) {
        text.chars().for_each(|c| w.type_char(c));
    }

    #[test]
    fn typed_text_is_shown_at_once() {
        let mut w = Watermark::new(false, "");
        assert_eq!(w.shown(), None);
        w.open();
        assert!(w.typing() && w.is_on());
        assert_eq!(w.shown(), None);
        write(&mut w, "Petr\r\u{8}x");
        w.erase();
        assert_eq!(w.shown(), Some("Petr"));
        w.finish();
        assert!(!w.typing());
        assert_eq!(w.shown(), Some("Petr"));
    }

    #[test]
    fn last_text_is_offered_and_typing_replaces_it() {
        let mut w = Watermark::new(false, "Petr");
        assert_eq!(w.shown(), None);
        w.open();
        assert_eq!(w.shown(), Some("Petr"));
        write(&mut w, "Eva");
        assert_eq!(w.text(), "Eva");
        w.finish();
        w.open();
        w.erase();
        assert_eq!(w.text(), "");
        w.finish();
        assert!(!w.is_on());
    }

    #[test]
    fn spaces_are_not_a_text() {
        let mut w = Watermark::new(false, "");
        w.open();
        write(&mut w, "  ");
        assert_eq!(w.shown(), None);
        w.finish();
        assert!(!w.is_on());
    }

    #[test]
    fn turned_off_keeps_the_text() {
        let mut w = Watermark::new(true, "Petr");
        assert_eq!(w.shown(), Some("Petr"));
        w.turn_off();
        assert_eq!((w.shown(), w.text(), w.is_on()), (None, "Petr", false));
    }

    #[test]
    fn text_has_an_end() {
        let mut w = Watermark::new(false, "");
        w.open();
        write(&mut w, &"ž".repeat(200));
        assert_eq!(w.text().chars().count(), LONGEST);
    }
}
