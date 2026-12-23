//! Creates windows and feeds their events to a [`View`].

use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;

use winit::dpi::PhysicalPosition;
#[cfg(target_os = "linux")]
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent, MouseScrollDelta};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, WindowId, WindowLevel};

use super::{Error, Result, keys, shell};
use crate::geometry::{Rect, resized};
use crate::log::log;
use crate::render::Canvas;
use crate::ui::canvas::R;
use crate::ui::theme;
use crate::ui::widgets::{Input, Key, Pointer, Ui, UiState, VK_ESCAPE, VK_RETURN};
use crate::ui::window::{Kind, View};

/// Number of the window; the numbers below belong to timers of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(usize);

/// Windows are created when the event loop turns.
struct Waiting {
    id: Window,
    kind: Kind,
    title: String,
    rect: Rect,
    scale: f32,
    view: Box<dyn View>,
}

struct Host {
    id: Window,
    window: Rc<winit::window::Window>,
    canvas: Canvas,
    view: RefCell<Box<dyn View>>,
    state: RefCell<UiState>,
    scale: f32,
    mouse: Cell<(f32, f32)>,
    down: Cell<bool>,
    modifiers: Cell<ModifiersState>,
    pointer: Cell<Pointer>,
    /// Where the window is held while it follows the mouse.
    held: Cell<Option<(f32, f32)>>,
    #[cfg(target_os = "linux")]
    focused: Cell<bool>,
    #[cfg(target_os = "linux")]
    kind: Kind,
}

thread_local! {
    static LAST: Cell<usize> = const { Cell::new(100) };
    static WAITING: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
    static OPEN: RefCell<Vec<Rc<Host>>> = const { RefCell::new(Vec::new()) };
}

fn hosts() -> Vec<Rc<Host>> {
    OPEN.with_borrow(Clone::clone)
}

impl Window {
    /// `rect` is the content area in screen pixels.
    pub fn create(kind: Kind, title: &str, rect: Rect, scale: f32, view: Box<dyn View>) -> Result<Window> {
        LAST.set(LAST.get() + 1);
        let id = Window(LAST.get());
        WAITING.with_borrow_mut(|w| w.push(Waiting { id, kind, title: title.to_owned(), rect, scale, view }));
        shell::wake();
        Ok(id)
    }

    fn host(self) -> Option<Rc<Host>> {
        OPEN.with_borrow(|o| o.iter().find(|h| h.id == self).cloned())
    }

    pub fn destroy(self) {
        shell::end_timer(self.0);
        // Dropped after the lists are free, because dropping a view may destroy another window.
        let waiting = WAITING.with_borrow_mut(|w| w.iter().position(|w| w.id == self).map(|i| w.remove(i)));
        let host = OPEN.with_borrow_mut(|o| o.iter().position(|h| h.id == self).map(|i| o.remove(i)));
        if let Some(h) = &host {
            h.window.set_visible(false);
        }
        drop((waiting, host));
    }

    pub fn exists(self) -> bool {
        self.host().is_some() || WAITING.with_borrow(|w| w.iter().any(|w| w.id == self))
    }

    pub fn invalidate(self) {
        if let Some(h) = self.host() {
            h.window.request_redraw();
        }
    }

    pub fn to_front(self) {
        if let Some(h) = self.host() {
            h.window.focus_window();
        }
    }

    /// Keeps the window above others.
    pub fn keep_on_top(self) {
        if let Some(h) = self.host() {
            h.window.set_window_level(WindowLevel::AlwaysOnTop);
        }
    }

    pub fn set_timer(self, milliseconds: u32) {
        shell::start_timer(self.0, milliseconds);
    }

    /// Moves the window and changes the size of its content.
    pub fn place(self, r: Rect) {
        WAITING.with_borrow_mut(|w| w.iter_mut().filter(|w| w.id == self).for_each(|w| w.rect = r));
        if let Some(h) = self.host() {
            let (position, size) = place(r);
            h.window.set_outer_position(position);
            let _ = h.window.request_inner_size(size);
        }
    }
}

/// Redraws every window after the theme or language changed.
pub fn refresh_all() {
    hosts().iter().for_each(|h| h.window.request_redraw());
}

pub(super) fn destroy_all() {
    hosts().iter().for_each(|h| h.id.destroy());
}

pub(super) fn tick(now: Instant) {
    for h in hosts() {
        if shell::due(h.id.0, now) {
            h.run(None, Input { timer: true, ..Default::default() });
        }
    }
}

pub(super) fn create_waiting(events: &ActiveEventLoop) {
    for mut w in WAITING.take() {
        match open(events, &w) {
            Ok((window, canvas)) => OPEN.with_borrow_mut(|o| o.push(Rc::new(Host::new(window, canvas, w)))),
            Err(e) => {
                log(&format!("window: {e}"));
                shell::end_timer(w.id.0);
                // As if the user closed it, so that nothing waits for it.
                w.view.closed();
            }
        }
    }
}

pub(super) fn handle(id: WindowId, event: WindowEvent) {
    if let Some(h) = hosts().into_iter().find(|h| h.window.id() == id) {
        h.handle(event);
    }
}

fn canvas(window: &Rc<winit::window::Window>) -> Result<Canvas> {
    let failed = |e: softbuffer::SoftBufferError| Error::other(e.to_string());
    let context = softbuffer::Context::new(window.clone()).map_err(failed)?;
    let surface = RefCell::new(softbuffer::Surface::new(&context, window.clone()).map_err(failed)?);
    let present = move |bgra: &[u8], w: u32, h: u32| {
        let (Some(w), Some(h)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else { return Ok(()) };
        let mut surface = surface.borrow_mut();
        surface.resize(w, h).map_err(failed)?;
        let mut buffer = surface.buffer_mut().map_err(failed)?;
        for (to, from) in buffer.iter_mut().zip(bgra.as_chunks::<4>().0) {
            *to = u32::from_le_bytes(*from) & 0x00FF_FFFF;
        }
        buffer.present().map_err(failed)
    };
    let size = window.inner_size();
    Ok(Canvas::new(size.width, size.height, Box::new(present)))
}

#[cfg(target_os = "macos")]
use crate::platform::system::place;

#[cfg(target_os = "linux")]
fn place(r: Rect) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    (PhysicalPosition::new(r.x, r.y), PhysicalSize::new(r.w as u32, r.h as u32))
}

#[cfg(target_os = "linux")]
fn monitor(events: &ActiveEventLoop, r: Rect) -> winit::window::Fullscreen {
    let found = events.available_monitors().find(|m| m.position() == PhysicalPosition::new(r.x, r.y));
    winit::window::Fullscreen::Borderless(found)
}

fn open(events: &ActiveEventLoop, w: &Waiting) -> Result<(Rc<winit::window::Window>, Canvas)> {
    let r = w.rect;
    let floats = matches!(w.kind, Kind::Floating | Kind::Recorded);
    let mut a = winit::window::Window::default_attributes()
        .with_title(&w.title)
        .with_position(place(r).0)
        .with_inner_size(place(r).1)
        .with_resizable(false)
        .with_decorations(w.kind == Kind::Dialog)
        .with_active(!floats)
        .with_content_protected(w.kind != Kind::Recorded && !crate::ui::window::taking_pictures());
    if w.kind != Kind::Dialog {
        a = a.with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(target_os = "linux")]
        {
            // A window manager would keep it off the panels. Without one it
            // could not get the keyboard on Wayland, so there it is full screen.
            use winit::platform::x11::WindowAttributesExtX11;
            let full = w.kind == Kind::Overlay && crate::platform::portal::is_wayland();
            a = if full { a.with_fullscreen(Some(monitor(events, r))) } else { a.with_override_redirect(true) };
        }
    }
    let window = Rc::new(events.create_window(a).map_err(Error::other)?);
    #[cfg(target_os = "macos")]
    crate::platform::system::raise(&window, w.kind);
    if !floats {
        window.focus_window();
    }
    window.request_redraw();
    let canvas = canvas(&window)?;
    Ok((window, canvas))
}

impl Host {
    fn new(window: Rc<winit::window::Window>, canvas: Canvas, w: Waiting) -> Host {
        Host {
            id: w.id,
            canvas,
            window,
            view: RefCell::new(w.view),
            state: RefCell::default(),
            scale: w.scale,
            mouse: Cell::new((-1.0, -1.0)),
            down: Cell::new(false),
            modifiers: Cell::default(),
            pointer: Cell::default(),
            held: Cell::default(),
            #[cfg(target_os = "linux")]
            focused: Cell::default(),
            #[cfg(target_os = "linux")]
            kind: w.kind,
        }
    }

    /// Runs the view once. Events that arrive while it is running are dropped.
    fn run(&self, canvas: Option<&Canvas>, mut input: Input) {
        let (close, drag, size) = {
            let (Ok(mut view), Ok(mut state)) = (self.view.try_borrow_mut(), self.state.try_borrow_mut()) else { return };
            input.mouse = self.mouse.get();
            input.down |= self.down.get();
            let size = self.window.inner_size();
            let area = R::new(0.0, 0.0, size.width as f32, size.height as f32);
            let mut ui = Ui::new(&mut state, canvas, input, theme::current(), self.scale, area);
            view.build(&mut ui);
            ui.end();
            if canvas.is_some() {
                return;
            }
            if self.pointer.replace(ui.pointer) != ui.pointer {
                self.window.set_cursor(icon(ui.pointer));
            }
            (ui.close, ui.drag_window, ui.size)
        };
        self.window.request_redraw();
        if let (Some(to), Ok(at)) = (size, self.window.outer_position()) {
            let now = self.window.inner_size();
            let r = resized(Rect { x: at.x, y: at.y, w: now.width as i32, h: now.height as i32 }, self.mouse.get(), to);
            self.window.set_outer_position(PhysicalPosition::new(r.x, r.y));
            let mouse = self.mouse.get();
            self.mouse.set((mouse.0 - (r.x - at.x) as f32, mouse.1 - (r.y - at.y) as f32));
            let _ = self.window.request_inner_size(winit::dpi::PhysicalSize::new(r.w as u32, r.h as u32));
        }
        if drag {
            self.held.set(Some(self.mouse.get()));
        }
        if close {
            self.close();
        }
    }

    fn close(&self) {
        if let Ok(mut v) = self.view.try_borrow_mut() {
            v.closed();
        }
        self.id.destroy();
    }

    fn handle(&self, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => {
                let size = self.window.inner_size();
                self.canvas.resize(size.width, size.height);
                self.canvas.begin();
                self.run(Some(&self.canvas), Input::default());
                if let Err(e) = self.canvas.end() {
                    log(&format!("drawing: {e}"));
                }
                // Only a window that is already shown can get the keyboard.
                #[cfg(target_os = "linux")]
                if self.kind == Kind::Overlay && !self.focused.replace(true) {
                    crate::platform::system::focus(u64::from(self.window.id()) as u32);
                }
            }
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::Resized(_) => self.window.request_redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                let at = (position.x as f32, position.y as f32);
                if let (Some(held), Ok(window)) = (self.held.get(), self.window.outer_position()) {
                    let to = (window.x + (at.0 - held.0) as i32, window.y + (at.1 - held.1) as i32);
                    self.window.set_outer_position(PhysicalPosition::new(to.0, to.1));
                    return;
                }
                self.mouse.set(at);
                self.run(None, Input::default());
            }
            WindowEvent::CursorLeft { .. } if !self.down.get() => {
                self.mouse.set((-1.0, -1.0));
                self.run(None, Input::default());
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let pressed = state == ElementState::Pressed;
                self.held.set(None);
                self.down.set(pressed);
                self.run(None, Input { pressed, released: !pressed, ..Default::default() });
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                self.run(None, Input { right_clicked: true, ..Default::default() });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let wheel = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // A touchpad.
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 50.0,
                };
                self.run(None, Input { wheel, ..Default::default() });
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers.set(m.state()),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => self.key(&event),
            WindowEvent::Focused(false) => {
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.stop_listening();
                }
                self.window.request_redraw();
            }
            _ => {}
        }
    }

    fn key(&self, event: &KeyEvent) {
        let vk = keys::number(event);
        // Held Enter or Escape would answer the next thing too.
        if event.repeat && matches!(vk, Some(VK_RETURN | VK_ESCAPE)) {
            return;
        }
        if let Some(vk) = vk {
            let choosing = self.state.try_borrow().is_ok_and(|s| s.is_listening());
            let modifiers = keys::modifiers(self.modifiers.get(), choosing);
            self.run(None, Input { key: Some(Key { vk, modifiers }), ..Default::default() });
        }
        for c in event.text.iter().flat_map(|t| t.chars()).filter(|c| !c.is_control()) {
            // The key may have closed the window.
            if self.id.exists() {
                self.run(None, Input { typed: Some(c), ..Default::default() });
            }
        }
    }
}

fn icon(p: Pointer) -> CursorIcon {
    match p {
        Pointer::Arrow => CursorIcon::Default,
        Pointer::Hand => CursorIcon::Pointer,
        Pointer::Cross => CursorIcon::Crosshair,
        Pointer::Move => CursorIcon::Move,
        Pointer::SizeWE => CursorIcon::EwResize,
        Pointer::SizeNS => CursorIcon::NsResize,
        Pointer::SizeNWSE => CursorIcon::NwseResize,
        Pointer::SizeNESW => CursorIcon::NeswResize,
    }
}
