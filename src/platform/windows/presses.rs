//! Looks at the mouse and the keyboard during a recording and paints clicks
//! and shortcuts into it.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

use super::direct2d::{Canvas, for_texture, measure};
use super::video::{size, texture};
use crate::geometry::Rect;
use crate::log::log;
use crate::overlay::drawing::ellipse;
use crate::presses::{Button, Circle, Held, Keys, Presses};
use crate::recorder::Res;
use crate::settings::Hotkey;
use crate::ui::canvas::{Align, Font, R};

pub const AVAILABLE: bool = true;

/// Radius of a circle and height of the text at 100 % scaling.
const RADIUS: f32 = 22.0;
const TEXT: f32 = 22.0;

pub struct Watcher {
    region: Rect,
    window: Option<HWND>,
    own: Option<Hotkey>,
    scale: f32,
    keys: Keys,
    presses: Presses,
    /// Began in this program or outside the recorded place.
    ignored: bool,
    /// A copy of the frame to paint over.
    copy: Option<(ID3D11Texture2D, Canvas)>,
    failed: bool,
}

/// Which keys and buttons are down, or were since the last look.
fn held() -> Held {
    std::array::from_fn(|vk| (1..0xE0).contains(&vk) && unsafe { GetAsyncKeyState(vk as i32) } != 0)
}

impl Watcher {
    pub fn new(region: Rect, monitor: isize, window: Option<isize>, own: Option<Hotkey>) -> Watcher {
        held(); // forgets what was pressed before
        let scale = super::system::monitors().iter().find(|m| m.handle == monitor).map_or(1.0, |m| m.scale);
        let window = window.map(|w| HWND(w as *mut _));
        Watcher { region, window, own, scale, keys: Keys::default(), presses: Presses::default(), ignored: false, copy: None, failed: false }
    }

    /// Top-left corner of the recorded picture on the screen.
    fn origin(&self) -> (i32, i32) {
        let Some(window) = self.window else { return (self.region.x, self.region.y) };
        let mut r = RECT::default();
        let _ = unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
        (r.left, r.top)
    }

    /// Whether keys go to what is recorded. For an area they always do.
    fn is_used(&self) -> bool {
        self.window.is_none_or(|w| unsafe {
            let front = GetForegroundWindow();
            front == w || GetAncestor(front, GA_ROOTOWNER) == w
        })
    }

    /// Whether a click there belongs into the video.
    fn belongs(&self, at: POINT) -> bool {
        unsafe {
            let under = GetAncestor(WindowFromPoint(at), GA_ROOT);
            let mut process = 0;
            GetWindowThreadProcessId(under, Some(&mut process));
            let inside = self.window.map_or(self.region.contains((at.x, at.y)), |w| w == under);
            inside && process != GetCurrentProcessId()
        }
    }

    /// Called often. Nothing is kept while the recording is not `running`.
    pub fn look(&mut self, now: i64, running: bool) {
        let held = held();
        let shortcut = self.keys.look(&held).filter(|h| Some(*h) != self.own && self.is_used());
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        // These are the buttons of the mouse itself, which can be swapped.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let (left, right) = if swapped { (held[2], held[1]) } else { (held[1], held[2]) };
        let mut button = if left { Some(Button::Left) } else { (right || held[4]).then_some(Button::Other) };
        let began = self.presses.button().is_none() && !self.ignored;
        if button.is_none() {
            self.ignored = false;
        } else if !running || began && !self.belongs(at) {
            self.ignored = true;
        }
        if self.ignored {
            button = None;
        }
        if running {
            let origin = self.origin();
            self.presses.look(now, ((at.x - origin.0) as f32, (at.y - origin.1) as f32), button, shortcut);
        } else {
            self.presses.clear();
        }
    }

    /// Hands `frame` to `write`, painted over when there is something to show.
    pub fn over(&mut self, frame: &ID3D11Texture2D, now: i64, write: impl FnOnce(&ID3D11Texture2D) -> Res<()>) -> Res<()> {
        if self.presses.is_empty() || self.failed {
            return write(frame);
        }
        match self.paint(frame, now) {
            Ok(marked) => write(&marked),
            Err(e) => {
                // The recording matters more.
                log(&format!("clicks: {e}"));
                self.failed = true;
                write(frame)
            }
        }
    }

    fn paint(&mut self, frame: &ID3D11Texture2D, now: i64) -> Res<ID3D11Texture2D> {
        let (w, h) = size(frame);
        unsafe {
            let device = frame.GetDevice()?;
            if self.copy.as_ref().is_none_or(|(t, _)| size(t) != (w, h)) {
                let t = texture(&device, w, h)?;
                let c = for_texture(&t)?;
                self.copy = Some((t, c));
            }
            let (copy, canvas) = self.copy.as_ref().ok_or("no copy")?;
            // Capturing and encoding use the same device from other threads.
            let lock: ID3D11Multithread = device.cast()?;
            lock.Enter();
            let context = device.GetImmediateContext();
            let done = context.map(|c| c.CopyResource(copy, frame)).and_then(|()| {
                canvas.begin();
                self.presses.circles(now).for_each(|c| circle(canvas, c, self.scale));
                if let Some(text) = self.presses.label() {
                    label(canvas, &text, (w as f32, h as f32), self.scale);
                }
                canvas.end()
            });
            lock.Leave();
            done?;
            Ok(copy.clone())
        }
    }
}

fn circle(c: &Canvas, m: Circle, scale: f32) {
    let radius = RADIUS * scale * (1.0 + 0.5 * m.faded);
    let color = if m.button == Button::Left { 0xFF_C1_07 } else { 0x2F_80_ED };
    let around = |r: f32| ellipse(R::new(m.at.0 - r, m.at.1 - r, 2.0 * r, 2.0 * r));
    // A line as wide as the radius fills the circle.
    c.line(&around(radius / 2.0), true, radius, color, 0.35 * (1.0 - m.faded));
    c.line(&around(radius), true, 2.5 * scale, color, 1.0 - m.faded);
}

/// At the bottom in the middle, smaller where there is no room.
fn label(c: &Canvas, text: &str, (w, h): (f32, f32), scale: f32) {
    let (tw, th) = measure(text, Font::Bold, TEXT * scale, None);
    let fit = (w * 0.9 / (tw + 28.0 * scale)).min(h * 0.4 / (th + 14.0 * scale)).min(1.0);
    let s = scale * fit;
    let (bw, bh) = ((tw * fit + 28.0 * s).ceil(), (th * fit + 14.0 * s).ceil());
    let r = R::new(((w - bw) / 2.0).round(), (h - bh - (24.0 * s).min(h * 0.1)).round(), bw, bh);
    c.fill_round(r, 8.0 * s, 0x1B1C1F);
    c.stroke_round(r, 8.0 * s, 1.0, 0x6B6E75);
    c.text(r, text, Font::Bold, TEXT * s, Align::Center, 0xFFFFFF);
}
