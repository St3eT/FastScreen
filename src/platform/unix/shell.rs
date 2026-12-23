//! The event loop, through which the system and other threads reach the program.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use super::window::{self, Window};
use super::{Error, Result, hotkey, tray};
use crate::app::{Msg, post};
use crate::log::log;
use crate::platform::{Event, Timer};
use crate::ui::window::taking_pictures;

static PROXY: OnceLock<Mutex<EventLoopProxy<Signal>>> = OnceLock::new();

thread_local! {
    static LOOP: RefCell<Option<EventLoop<Signal>>> = const { RefCell::new(None) };
    static HANDLER: Cell<Option<fn(Event)>> = const { Cell::new(None) };
    static TIMERS: RefCell<HashMap<usize, (Duration, Instant)>> = RefCell::new(HashMap::new());
    static ENDING: Cell<bool> = const { Cell::new(false) };
}

/// What wakes the main thread.
#[derive(Clone, Copy, Debug)]
pub enum Signal {
    Event(Event),
    /// The item of the menu with this number was chosen.
    Menu(usize),
}

impl From<Event> for Signal {
    fn from(e: Event) -> Signal {
        Signal::Event(e)
    }
}

/// Sends to the main thread, from any thread.
pub fn send(signal: impl Into<Signal>) {
    if let Some(p) = PROXY.get() {
        let _ = p.lock().unwrap().send_event(signal.into());
    }
}

fn socket() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    dir.join("fastscreen.socket")
}

/// Whether this is the only copy of the program. If not, the first one is told,
/// unless this one was started in the background.
pub fn claim(background: bool) -> bool {
    if taking_pictures() {
        return true;
    }
    let path = socket();
    if let Ok(mut first) = UnixStream::connect(&path) {
        if !background {
            let _ = first.write_all(b"open");
        }
        return false;
    }
    // Left by a copy that no longer runs.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut asked = [0; 4];
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    if stream.read_exact(&mut asked).is_ok() && &asked == b"open" {
                        // On Wayland the shortcut of the system starts the program again.
                        send(if hotkey::by_system() { Event::Hotkey } else { Event::SecondInstance });
                    }
                }
            });
        }
        Err(e) => log(&format!("single copy: {e}")),
    }
    true
}

/// Connects this thread, the main one, to the system. Events go to `handler`.
pub fn open(handler: fn(Event)) -> Result<()> {
    HANDLER.set(Some(handler));
    let mut builder = EventLoop::<Signal>::with_user_event();
    #[cfg(target_os = "linux")]
    {
        // Wayland does not let a program place its windows; XWayland does.
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    #[cfg(target_os = "macos")]
    {
        // No icon in the Dock.
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let events = builder.build().map_err(Error::other)?;
    let _ = PROXY.set(Mutex::new(events.create_proxy()));
    LOOP.set(Some(events));
    // Sent when the user signs out, so a recording has to be finished.
    let mut signals = Signals::new([SIGTERM, SIGINT])?;
    std::thread::spawn(move || signals.forever().for_each(|_| send(Event::Quit)));
    Ok(())
}

struct Program;

impl Program {
    fn handle(event: Event) {
        if let Some(h) = HANDLER.get() {
            h(event);
        }
    }
}

impl ApplicationHandler<Signal> for Program {
    fn resumed(&mut self, _: &ActiveEventLoop) {
        tray::start();
        Self::handle(Event::TrayMenu);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, signal: Signal) {
        match signal {
            Signal::Event(e) => {
                Self::handle(e);
                // Anything may have changed what the menu shows.
                Self::handle(Event::TrayMenu);
            }
            Signal::Menu(number) => {
                if let Some(c) = tray::command(number) {
                    post(Msg::Command(c));
                }
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        window::handle(id, event);
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        for t in [Timer::Trim, Timer::Update, Timer::Announce] {
            if due(t as usize, now) {
                Self::handle(Event::Timer(t));
            }
        }
        window::tick(now);
        window::create_waiting(events);
        if ENDING.get() {
            events.exit();
            return;
        }
        let next = TIMERS.with_borrow(|t| t.values().map(|(_, at)| *at).min());
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// Timers of the program have small numbers, those of windows follow.
pub(super) fn start_timer(id: usize, milliseconds: u32) {
    let period = Duration::from_millis(milliseconds.into());
    TIMERS.with_borrow_mut(|t| t.insert(id, (period, Instant::now() + period)));
}

pub(super) fn end_timer(id: usize) {
    TIMERS.with_borrow_mut(|t| t.remove(&id));
}

pub(super) fn due(id: usize, now: Instant) -> bool {
    TIMERS.with_borrow_mut(|t| match t.get_mut(&id) {
        Some((period, at)) if *at <= now => {
            *at = now + *period;
            true
        }
        _ => false,
    })
}

/// Delivers events until [`quit`].
pub fn run() {
    if let Some(events) = LOOP.take() {
        if let Err(e) = events.run_app(&mut Program) {
            log(&format!("events: {e}"));
        }
        window::destroy_all();
        let _ = std::fs::remove_file(socket());
    }
}

pub fn quit() {
    ENDING.set(true);
    wake();
}

/// Sends [`Event::Wake`], from any thread.
pub fn wake() {
    send(Event::Wake);
}

pub fn set_timer(timer: Timer, milliseconds: u32) {
    start_timer(timer as usize, milliseconds);
}

pub fn stop_timer(timer: Timer) {
    end_timer(timer as usize);
}

/// Holds back the end of the session while it exists. These systems wait for
/// programs by themselves.
pub struct Hold;

pub fn hold_session(_reason: &str) -> Hold {
    Hold
}

/// Stays open for long.
pub fn pick_folder(_owner: Window, current: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_directory(current).pick_folder()
}

const OPEN: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };

fn start(command: &mut Command) {
    match command.spawn() {
        // Waited for, so that it does not stay behind as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => log(&format!("open: {e}")),
    }
}

/// Opens a folder or a web page.
pub fn open_target(target: impl AsRef<OsStr>) {
    start(Command::new(OPEN).arg(target));
}

/// Shows the file in its folder.
pub fn reveal(file: &Path) {
    if cfg!(target_os = "macos") {
        start(Command::new(OPEN).arg("-R").arg(file));
    } else if let Some(dir) = file.parent() {
        open_target(dir);
    }
}
