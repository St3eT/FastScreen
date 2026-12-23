//! A short question with a few buttons.

use crate::geometry::{MonitorInfo, Rect};
use crate::platform;
use crate::settings::Hotkey;
use crate::ui::canvas::{Align, Font, R, measure};
use crate::ui::widgets::{ButtonKind, ROW, TEXT, Ui, VK_ESCAPE, VK_RETURN};
use crate::ui::window::{Kind, View, Window};

const WIDTH: f32 = 420.0;
const PAD: f32 = 20.0;

pub struct Question {
    pub title: String,
    pub text: String,
    /// Shows a field for choosing a shortcut.
    pub hotkey: Option<Hotkey>,
    /// The first button is the main one, the last one also answers Escape and closing.
    pub buttons: Vec<(String, ButtonKind)>,
}

/// Receives the index of the button and the chosen shortcut.
type Answer = Box<dyn FnOnce(usize, Option<Hotkey>)>;

struct Dialog {
    question: Question,
    answer: Option<Answer>,
}

pub fn ask(question: Question, monitor: MonitorInfo, answer: impl FnOnce(usize, Option<Hotkey>) + 'static) -> platform::Result<Window> {
    let s = |v: f32| (v * monitor.scale).round();
    let width = s(WIDTH) - 2.0 * s(PAD);
    let text = measure(&question.text, Font::Text, s(TEXT), Some(width)).1;
    let title = measure(&question.title, Font::Bold, s(16.0), Some(width)).1;
    let field = if question.hotkey.is_some() { s(ROW) + s(14.0) } else { 0.0 };
    let h = (s(PAD) * 2.0 + title + s(8.0) + text + s(18.0) + field + s(32.0)) as i32;
    let w = s(WIDTH) as i32;
    let m = monitor.rect;
    let place = Rect { x: m.x + (m.w - w) / 2, y: m.y + (m.h - h) / 2, w, h };
    Window::create(Kind::Dialog, "FastScreen", place, monitor.scale, Box::new(Dialog { question, answer: Some(Box::new(answer)) }))
}

impl Dialog {
    fn finish(&mut self, button: usize) {
        if let Some(f) = self.answer.take() {
            f(button, self.question.hotkey);
        }
    }
}

impl View for Dialog {
    fn build(&mut self, ui: &mut Ui) {
        let p = ui.palette;
        let pad = ui.s(PAD);
        let width = ui.area.w - 2.0 * pad;
        let title = measure(&self.question.title, Font::Bold, ui.s(16.0), Some(width)).1;
        let text = measure(&self.question.text, Font::Text, ui.s(TEXT), Some(width)).1;
        if let Some(c) = ui.canvas {
            c.fill(ui.area, p.background, 1.0);
            c.text(R::new(pad, pad, width, title), &self.question.title, Font::Bold, ui.s(16.0), Align::Left, p.text);
            c.paragraph(R::new(pad, pad + title + ui.s(8.0), width, text + 2.0), &self.question.text, ui.s(TEXT), p.muted);
        }
        if let Some(h) = &mut self.question.hotkey {
            ui.hotkey_field(R::new(pad, pad + title + ui.s(8.0) + text + ui.s(14.0), width, ui.s(ROW)), h);
        }
        let h = ui.s(32.0);
        let mut x = ui.area.w - pad;
        let mut chosen = None;
        for (i, (label, kind)) in self.question.buttons.iter().enumerate().rev() {
            let w = ui.button_width(false, label).max(ui.s(90.0));
            x -= w;
            if ui.button(R::new(x, ui.area.h - pad - h, w, h), label, *kind) {
                chosen = Some(i);
            }
            x -= ui.s(8.0);
        }
        if ui.take_key(VK_RETURN, 0) {
            // Enter never confirms a loss.
            let safe = self.question.buttons.iter().position(|(_, kind)| *kind != ButtonKind::Danger);
            chosen = safe;
        } else if ui.take_key(VK_ESCAPE, 0) {
            chosen = Some(self.question.buttons.len() - 1);
        }
        if let Some(i) = chosen {
            self.finish(i);
            ui.close = true;
        }
    }

    fn closed(&mut self) {
        self.finish(self.question.buttons.len() - 1);
    }
}

#[cfg(all(test, any(not(windows), feature = "software")))]
mod pictures {
    use super::*;
    use crate::render::window_picture;
    use crate::settings::ThemeChoice;

    #[test]
    fn question() {
        for (theme, name) in [(ThemeChoice::Light, "question-light"), (ThemeChoice::Dark, "question-dark")] {
            let question = Question {
                title: "Příliš žluťoučký kůň".into(),
                text: "The video will be deleted and cannot be restored. This text is long enough to need a second line.".into(),
                hotkey: Some(Hotkey { modifiers: 0, vk: 0x2C }),
                buttons: vec![("Discard".into(), ButtonKind::Danger), ("Keep recording".into(), ButtonKind::Normal)],
            };
            window_picture(name, &mut Dialog { question, answer: None }, (420, 210), 1.0, theme);
        }
    }
}
