//! Creates windows and feeds their events to a [`View`].

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use super::canvas::{Canvas, for_window};
use super::cursor;
use crate::geometry::{Rect, resized};
use crate::ui::canvas::R;
use crate::ui::theme;
use crate::ui::widgets::{Input, Key, Pointer, Ui, UiState};
use crate::ui::window::{Kind, View, taking_pictures};

struct Host {
    view: RefCell<Box<dyn View>>,
    state: RefCell<UiState>,
    canvas: RefCell<Option<Canvas>>,
    scale: Cell<f32>,
    mouse: Cell<(f32, f32)>,
    pointer: Cell<Pointer>,
    /// First half of a character that comes in two messages.
    half: Cell<u16>,
}

thread_local! {
    static OPEN: RefCell<Vec<Window>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(pub(super) HWND);

const CLASS: PCWSTR = w!("FastScreenWindow");

fn module() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default()
}

/// The program's icon, 1 idle, 2 recording.
pub(super) fn load_icon(id: u16, size: i32) -> HICON {
    let icon = unsafe { LoadImageW(Some(module()), PCWSTR(id as usize as *const u16), IMAGE_ICON, size, size, LR_SHARED) };
    icon.map(|h| HICON(h.0)).unwrap_or_default()
}

/// No window of ours may appear in a recording.
pub(super) fn hide_from_capture(window: HWND) {
    if !taking_pictures() {
        unsafe {
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        }
    }
}

impl Window {
    /// `rect` is the content area in screen pixels.
    pub fn create(kind: Kind, title: &str, rect: Rect, scale: f32, view: Box<dyn View>) -> Result<Window> {
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module(), lpszClassName: CLASS, hIcon: load_icon(1, 32), ..Default::default() };
            RegisterClassW(&class); // fails harmlessly the second time
            let (ex, style) = match kind {
                Kind::Overlay => (WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP),
                Kind::Floating | Kind::Recorded => (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP),
                Kind::Dialog => (WS_EX_APPWINDOW, WS_POPUP | WS_CAPTION | WS_SYSMENU),
            };
            let mut frame = RECT { left: rect.x, top: rect.y, right: rect.right(), bottom: rect.bottom() };
            if kind == Kind::Dialog {
                windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut frame, style, false, ex, (96.0 * scale) as u32)?;
            }
            let host = Box::new(Host {
                view: RefCell::new(view),
                state: RefCell::default(),
                canvas: RefCell::new(None),
                scale: Cell::new(scale),
                mouse: Cell::new((-1.0, -1.0)),
                pointer: Cell::default(),
                half: Cell::default(),
            });
            let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
            let hwnd = CreateWindowExW(ex, CLASS, &HSTRING::from(title), style, frame.left, frame.top, w, h, None, None, Some(module()), None)?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(host) as isize);
            let window = Window(hwnd);
            OPEN.with_borrow_mut(|o| o.push(window));
            let floats = matches!(kind, Kind::Floating | Kind::Recorded);
            if kind != Kind::Recorded {
                hide_from_capture(hwnd);
            }
            if floats {
                let round = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            }
            window.apply_theme();
            let _ = ShowWindow(hwnd, if floats { SW_SHOWNOACTIVATE } else { SW_SHOW });
            if !floats {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(hwnd));
            }
            let _ = UpdateWindow(hwnd);
            Ok(window)
        }
    }

    pub fn destroy(self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }

    pub fn exists(self) -> bool {
        OPEN.with_borrow(|o| o.contains(&self))
    }

    pub fn invalidate(self) {
        unsafe {
            let _ = InvalidateRect(Some(self.0), None, false);
        }
    }

    pub fn to_front(self) {
        unsafe {
            let _ = SetForegroundWindow(self.0);
        }
    }

    /// Keeps the window above others, such as a full-screen game being recorded.
    pub fn keep_on_top(self) {
        unsafe {
            let _ = SetWindowPos(self.0, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
    }

    pub fn set_timer(self, milliseconds: u32) {
        unsafe { SetTimer(Some(self.0), 1, milliseconds, None) };
    }

    /// Moves the window and changes the size of its content (windows without a title only).
    pub fn place(self, r: Rect) {
        unsafe {
            let _ = SetWindowPos(self.0, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn apply_theme(self) {
        let dark = windows::core::BOOL::from(theme::current_is_dark());
        unsafe {
            let _ = DwmSetWindowAttribute(self.0, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        }
        self.invalidate();
    }
}

/// Redraws every window after the theme or language changed.
pub fn refresh_all() {
    let open = OPEN.with_borrow(Vec::clone);
    open.into_iter().for_each(Window::apply_theme);
}

fn modifiers() -> u32 {
    let held = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0.into()) } < 0;
    let mut m = HOT_KEY_MODIFIERS(0);
    for (vk, flag) in [(VK_MENU, MOD_ALT), (VK_CONTROL, MOD_CONTROL), (VK_SHIFT, MOD_SHIFT), (VK_LWIN, MOD_WIN), (VK_RWIN, MOD_WIN)] {
        if held(vk) {
            m |= flag;
        }
    }
    m.0
}

fn client(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    (r.right.max(1) as u32, r.bottom.max(1) as u32)
}

impl Host {
    /// Runs the view once. Events that arrive while it is running are dropped.
    fn run(&self, hwnd: HWND, canvas: Option<&Canvas>, mut input: Input) {
        let (Ok(mut view), Ok(mut state)) = (self.view.try_borrow_mut(), self.state.try_borrow_mut()) else { return };
        input.mouse = self.mouse.get();
        input.down |= unsafe { GetKeyState(VK_LBUTTON.0.into()) } < 0 && !input.released;
        let (w, h) = client(hwnd);
        let area = R::new(0.0, 0.0, w as f32, h as f32);
        let mut ui = Ui::new(&mut state, canvas, input, theme::current(), self.scale.get(), area);
        view.build(&mut ui);
        ui.end();
        if canvas.is_none() {
            self.pointer.set(ui.pointer);
            // Posted, so they run after the view is done.
            unsafe {
                if let Some(size) = ui.size {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut r);
                    let r = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
                    Window(hwnd).place(resized(r, self.mouse.get(), size));
                }
                if ui.close {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                if ui.drag_window {
                    let _ = ReleaseCapture();
                    let _ = PostMessageW(Some(hwnd), WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }

    fn paint(&self, hwnd: HWND) {
        let mut slot = self.canvas.borrow_mut();
        if slot.is_none() {
            let (w, h) = client(hwnd);
            *slot = for_window(hwnd, w, h).ok();
        }
        if let Some(c) = &*slot {
            c.begin();
            self.run(hwnd, Some(c), Input::default());
            if c.end().is_err() {
                *slot = None;
                if let Ok(mut v) = self.view.try_borrow_mut() {
                    v.device_lost();
                }
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let host = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Host;
        let Some(host) = host.as_ref() else { return DefWindowProcW(hwnd, msg, wp, lp) };
        let at = |lp: LPARAM| (f32::from(lp.0 as i16), f32::from((lp.0 >> 16) as i16));
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                host.paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                let (w, h) = client(hwnd);
                if let Ok(slot) = host.canvas.try_borrow()
                    && let Some(c) = &*slot
                {
                    c.resize(w, h);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_MOUSEMOVE => {
                host.mouse.set(at(lp));
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut track);
                host.run(hwnd, None, Input::default());
            }
            WM_MOUSELEAVE => {
                host.mouse.set((-1.0, -1.0));
                host.run(hwnd, None, Input::default());
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                host.mouse.set(at(lp));
                host.run(hwnd, None, Input { pressed: true, down: true, ..Default::default() });
            }
            WM_LBUTTONUP => {
                host.mouse.set(at(lp));
                host.run(hwnd, None, Input { released: true, ..Default::default() });
                let _ = ReleaseCapture();
            }
            WM_MOUSEWHEEL => {
                // On the screen, unlike other positions.
                let (x, y) = at(lp);
                let mut p = POINT { x: x as i32, y: y as i32 };
                let _ = ScreenToClient(hwnd, &mut p);
                host.mouse.set((p.x as f32, p.y as f32));
                let wheel = f32::from((wp.0 >> 16) as i16) / WHEEL_DELTA as f32;
                host.run(hwnd, None, Input { wheel, ..Default::default() });
            }
            WM_RBUTTONDOWN => {
                SetCapture(hwnd);
            }
            WM_RBUTTONUP if GetCapture() == hwnd => {
                let _ = ReleaseCapture();
                host.run(hwnd, None, Input { right_clicked: true, ..Default::default() });
            }
            // Held Enter or Escape would answer the next thing too.
            WM_KEYDOWN if lp.0 >> 30 & 1 == 1 && (wp.0 == usize::from(VK_RETURN.0) || wp.0 == usize::from(VK_ESCAPE.0)) => {}
            WM_KEYDOWN | WM_SYSKEYDOWN if !(msg == WM_SYSKEYDOWN && wp.0 == usize::from(VK_F4.0)) => {
                let key = Key { vk: wp.0 as u32, modifiers: modifiers() };
                host.run(hwnd, None, Input { key: Some(key), ..Default::default() });
            }
            // Windows reports PrtSc only when it is released.
            WM_KEYUP | WM_SYSKEYUP if wp.0 == usize::from(VK_SNAPSHOT.0) => {
                let key = Key { vk: wp.0 as u32, modifiers: modifiers() };
                host.run(hwnd, None, Input { key: Some(key), ..Default::default() });
            }
            WM_CHAR => {
                let unit = wp.0 as u16;
                let first = host.half.replace(0);
                let units = [first, unit];
                let units = if first == 0 { &units[1..] } else { &units[..] };
                match char::decode_utf16(units.iter().copied()).next() {
                    Some(Ok(c)) => host.run(hwnd, None, Input { typed: Some(c), ..Default::default() }),
                    _ => host.half.set(unit),
                }
            }
            WM_KILLFOCUS => {
                if let Ok(mut s) = host.state.try_borrow_mut() {
                    s.stop_listening();
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_SYSCHAR => {} // no beep for Alt combinations
            WM_TIMER => host.run(hwnd, None, Input { timer: true, ..Default::default() }),
            WM_SETCURSOR if lp.0 as u32 & 0xFFFF == HTCLIENT => {
                let pointer = host.pointer.get();
                if pointer == Pointer::Cross {
                    SetCursor(Some(cursor::crosshair()));
                    return LRESULT(1);
                }
                let id = match pointer {
                    Pointer::Arrow | Pointer::Cross => IDC_ARROW,
                    Pointer::Hand => IDC_HAND,
                    Pointer::Move => IDC_SIZEALL,
                    Pointer::SizeWE => IDC_SIZEWE,
                    Pointer::SizeNS => IDC_SIZENS,
                    Pointer::SizeNWSE => IDC_SIZENWSE,
                    Pointer::SizeNESW => IDC_SIZENESW,
                };
                SetCursor(LoadCursorW(None, id).ok());
                return LRESULT(1);
            }
            WM_DPICHANGED if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 => {
                host.scale.set((wp.0 & 0xFFFF) as f32 / 96.0);
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_CLOSE => {
                if let Ok(mut v) = host.view.try_borrow_mut() {
                    v.closed();
                }
                let _ = DestroyWindow(hwnd);
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                OPEN.with_borrow_mut(|o| o.retain(|w| w.0 != hwnd));
                drop(Box::from_raw(std::ptr::from_ref(host).cast_mut()));
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
