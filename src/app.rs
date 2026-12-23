//! Ties everything together. All windows live on one thread and talk to the
//! program by posting messages, which are handled one at a time.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::geometry::Rect;
use crate::i18n::{self, Lang, t, tf};
use crate::log::log;
use crate::naming::free_path;
use crate::overlay::drawing::{Shape, paint};
use crate::recorder::{AudioSource, RecordRequest, Recorder, RecorderEvent};
use crate::screenshot::{Frozen, Image, save};
use crate::settings::{self, Hotkey, ImageFormat, RecordOptions, Settings};
use crate::settings_window::{self, Draft, Folder};
use crate::state::{Action, Input, State, step};
use crate::tray::{self, Command, WM_TRAY};
use crate::ui::canvas::Canvas;
use crate::ui::theme;
use crate::ui::widgets::ButtonKind;
use crate::ui::window::{Window, refresh_all};
use crate::update::{self, Update};
use crate::win::{self, MonitorInfo};
use crate::{autostart, clipboard, controls, dialog, hotkey, install, overlay};

pub const MAIN_CLASS: PCWSTR = w!("FastScreenMain");
/// A second copy of the program was started.
pub const WM_SECOND: u32 = WM_APP + 2;
const WM_QUEUE: u32 = WM_APP + 3;
/// Timer that frees memory a moment after the work is done.
const TRIM: usize = 1;
/// Timer that looks for a new version.
const UPDATE: usize = 2;
/// Timer that tells about an update found during a selection or a recording.
const ANNOUNCE: usize = 3;
const FIRST_CHECK: u32 = if cfg!(debug_assertions) { 1000 } else { 20_000 };
const HOUR: u32 = 3_600_000;
const DAY: Duration = Duration::from_secs(24 * 3600);
/// Offered when PrtSc is taken: Ctrl+Shift+S.
const SPARE_HOTKEY: Hotkey = Hotkey { modifiers: 6, vk: 0x53 };

pub enum Msg {
    Input(Input),
    Command(Command),
    /// The area and what was drawn over it.
    Save(Rect, Vec<Shape>),
    Copy(Rect, Vec<Shape>),
    DrawColor(usize),
    Record(Rect, usize),
    Options(RecordOptions),
    Recorder(RecorderEvent),
    AskDiscard,
    Discard,
    AutostartAnswer(bool),
    HotkeyAnswer(Hotkey),
    Browse(Folder),
    Picked(Folder, PathBuf),
    /// The shortcut field in Settings waits for keys, or stopped waiting.
    HotkeyListening(bool),
    SettingsAccepted,
    SettingsClosed,
    NotificationClicked,
    /// Time to look for a new version.
    CheckUpdate,
    AnnounceUpdate,
    UpdateChecked(std::io::Result<Option<Update>>),
    InstallUpdate,
    Uninstall,
}

static QUEUE: Mutex<VecDeque<Msg>> = Mutex::new(VecDeque::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Hands a message to the program, from any thread.
pub fn post(msg: Msg) {
    QUEUE.lock().unwrap().push_back(msg);
    unsafe {
        let _ = PostMessageW(Some(HWND(MAIN.load(Ordering::SeqCst) as *mut _)), WM_QUEUE, WPARAM(0), LPARAM(0));
    }
}

/// Handles waiting messages. While one is being handled, nested calls leave
/// the rest to the outer one.
fn drain() {
    APP.with(|app| {
        loop {
            // The folder window stays open for long, the program has to work meanwhile.
            let browse = {
                let Ok(mut app) = app.try_borrow_mut() else { return };
                let Some(app) = app.as_mut() else { return };
                let Some(msg) = QUEUE.lock().unwrap().pop_front() else { return };
                match msg {
                    Msg::Browse(which) => app.browse(which),
                    msg => {
                        app.handle(msg);
                        None
                    }
                }
            };
            if let Some((owner, which, current)) = browse
                && let Some(chosen) = pick_folder(owner, &current)
            {
                post(Msg::Picked(which, chosen));
            }
        }
    });
}

struct App {
    window: HWND,
    settings: Settings,
    state: State,
    picture: Option<Rc<Frozen>>,
    overlay: Option<Window>,
    countdown: Option<Window>,
    target: Option<(Rect, MonitorInfo)>,
    recorder: Option<Recorder>,
    controls: Option<controls::Controls>,
    settings_window: Option<(Window, Rc<RefCell<Draft>>)>,
    question: Option<Window>,
    /// Separate, so another open question cannot hide it.
    discard_question: Option<Window>,
    /// Shown in Explorer when the last notification is clicked.
    notified: Option<PathBuf>,
    update: Option<Update>,
    /// Version the user was already told about.
    announced: Option<String>,
    /// The last notification was about an update.
    notified_update: bool,
    checking: bool,
    /// Last successful look for a new version.
    checked: Option<SystemTime>,
}

/// Told once after the program starts.
pub enum News {
    Installed,
    Updated,
}

pub fn run(background: bool, news: Option<News>) -> Result<()> {
    let settings = settings::load(&win::settings_file());
    apply_language(&settings);
    theme::set(settings.theme);
    tray::apply_menu_theme();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: MAIN_CLASS, ..Default::default() };
        RegisterClassW(&class);
        // Hidden but not message-only, so it hears about theme and display changes.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("FastScreen"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
        MAIN.store(window.0 as isize, Ordering::SeqCst);
        tray::show(window, false);
        install::register();
        if let Err(e) = autostart::repair_path() {
            log(&format!("autostart path: {e}"));
        }
        let mut app = App {
            window,
            settings,
            state: State::Idle,
            picture: None,
            overlay: None,
            countdown: None,
            target: None,
            recorder: None,
            controls: None,
            settings_window: None,
            question: None,
            discard_question: None,
            notified: None,
            update: None,
            announced: None,
            notified_update: false,
            checking: false,
            checked: None,
        };
        // The first drawing loads the graphics driver, which would delay the first selection.
        drop(Canvas::new(window, 1, 1));
        app.begin(background);
        match news {
            Some(News::Installed) => app.notify(t("installed"), t("installed_text"), None),
            Some(News::Updated) => app.notify("FastScreen", &tf("updated", &[("version", env!("CARGO_PKG_VERSION"))]), None),
            None => {}
        }
        SetTimer(Some(window), UPDATE, FIRST_CHECK, None);
        SetTimer(Some(window), TRIM, 3000, None);
        APP.with(|a| *a.borrow_mut() = Some(app));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        tray::remove(window);
    }
    Ok(())
}

fn apply_language(s: &Settings) {
    i18n::set(Lang::from_locale(&s.language.clone().unwrap_or_else(win::ui_locale)));
}

/// The monitor with the mouse.
fn active_monitor() -> MonitorInfo {
    let mut at = POINT::default();
    let handle = unsafe {
        let _ = GetCursorPos(&mut at);
        MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY).0 as isize
    };
    let all = win::monitors();
    all.iter().find(|m| m.handle == handle).or(all.first()).copied().unwrap_or(MonitorInfo { handle, rect: Rect { x: 0, y: 0, w: 1280, h: 720 }, scale: 1.0 })
}

/// Creates the folder and an empty file, to find out early that saving will not work.
fn reserve(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    File::create(path).map(|_| ())
}

impl App {
    fn begin(&mut self, background: bool) {
        let taken = hotkey::register(self.window, self.settings.hotkey).is_err();
        if taken && background {
            // No window at sign-in, only a notification.
            self.notify(&tf("ask_hotkey_title", &[("key", &hotkey::label_of(self.settings.hotkey))]), t("ask_hotkey_text"), None);
        } else if !background && !self.settings.first_run_done {
            self.settings.first_run_done = true;
            self.store();
            if autostart::is_enabled() {
                self.check_hotkey();
            } else {
                self.ask_autostart();
            }
        } else if taken {
            self.ask_hotkey();
        }
    }

    fn store(&self) {
        if let Err(e) = settings::save(&win::settings_file(), &self.settings) {
            log(&format!("settings not saved: {e}"));
        }
    }

    fn notify(&mut self, title: &str, body: &str, open: Option<PathBuf>) {
        tray::notify(self.window, title, body);
        self.notified = open;
        self.notified_update = false;
    }

    fn image_dir(&self) -> PathBuf {
        self.settings.image_dir.clone().unwrap_or_else(win::default_image_dir)
    }

    fn video_dir(&self) -> PathBuf {
        self.settings.video_dir.clone().unwrap_or_else(win::default_video_dir)
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Input(i) => self.input(i),
            Msg::Command(c) => self.command(c),
            Msg::Save(r, shapes) => self.save_picture(r, &shapes),
            Msg::Copy(r, shapes) => self.copy_picture(r, &shapes),
            Msg::DrawColor(c) => {
                self.settings.draw_color = c;
                self.store();
            }
            Msg::Record(r, monitor) => self.record_clicked(r, monitor),
            Msg::Options(o) => {
                self.settings.record = o;
                self.store();
            }
            Msg::Recorder(e) => self.recorder_event(e),
            Msg::AskDiscard => self.ask_discard(),
            Msg::Discard => self.discard(),
            Msg::AutostartAnswer(yes) => {
                if yes && let Err(e) = autostart::set(true) {
                    log(&format!("autostart: {e}"));
                }
                self.close_question();
                self.check_hotkey();
            }
            Msg::HotkeyAnswer(h) => {
                self.settings.hotkey = h;
                self.store();
                self.close_question();
                self.check_hotkey();
            }
            Msg::Browse(_) => {} // handled by `drain`
            Msg::Picked(which, folder) => self.picked(which, folder),
            Msg::HotkeyListening(true) => hotkey::unregister(self.window),
            Msg::HotkeyListening(false) => {
                let _ = hotkey::register(self.window, self.settings.hotkey);
            }
            Msg::SettingsAccepted => self.accept_settings(),
            Msg::SettingsClosed => {
                self.settings_window = None;
                self.check_hotkey();
            }
            Msg::NotificationClicked => {
                if let Some(p) = self.notified.take() {
                    reveal(&p);
                } else if self.notified_update {
                    self.offer_update();
                }
            }
            Msg::CheckUpdate => self.check_update(),
            Msg::AnnounceUpdate => self.announce_update(),
            Msg::UpdateChecked(result) => self.update_checked(result),
            Msg::Uninstall => {
                // It closes this program, after a recording is finished.
                if let Err(e) = install::start_uninstall() {
                    log(&format!("uninstall: {e}"));
                }
            }
            Msg::InstallUpdate => self.install_update(),
        }
    }

    fn input(&mut self, i: Input) {
        let (state, action) = step(self.state, i, self.settings.record.countdown);
        self.state = state;
        match action {
            Action::None => {}
            Action::OpenOverlay => self.open_overlay(),
            Action::CloseOverlay => self.close_overlay(),
            Action::StartCountdown => {
                self.close_overlay();
                if let Some((region, monitor)) = self.target {
                    match controls::countdown(region, monitor, self.settings.record.countdown) {
                        Ok(w) => self.countdown = Some(w),
                        Err(_) => self.input(Input::CountdownDone),
                    }
                }
            }
            Action::StartRecording => {
                self.close_overlay();
                self.close_countdown();
                self.start_recording();
            }
            Action::StopRecording => {
                self.controls = None;
                // Kept until the file is complete, so that quitting can wait for it.
                if let Some(r) = &self.recorder {
                    r.stop();
                }
            }
        }
        if self.state == State::Idle {
            self.close_countdown();
            self.controls = None;
            self.recorder = None;
            // Nothing is left to discard.
            if let Some(w) = self.discard_question.take().filter(|w| w.exists()) {
                w.destroy();
            }
            tray::show(self.window, false);
            unsafe {
                SetTimer(Some(self.window), TRIM, 3000, None);
                // Later, so it does not replace the message about a saved file.
                SetTimer(Some(self.window), ANNOUNCE, 8000, None);
            }
        }
    }

    fn close_countdown(&mut self) {
        if let Some(w) = self.countdown.take() {
            w.destroy();
        }
    }

    fn close_overlay(&mut self) {
        if let Some(w) = self.overlay.take() {
            w.destroy();
        }
        self.picture = None;
    }

    fn open_overlay(&mut self) {
        let began = win::now();
        let opened = Frozen::grab().and_then(|p| {
            let p = Rc::new(p);
            self.picture = Some(p.clone());
            overlay::open(p, &win::monitors(), self.settings.record.clone(), self.settings.draw_color)
        });
        match opened {
            Ok(w) => {
                self.overlay = Some(w);
                log(&format!("selection shown in {} ms", (win::now() - began) / 10_000));
            }
            Err(e) => {
                log(&format!("selection: {e}"));
                self.notify(t("capture_failed"), &e.message(), None);
                self.input(Input::Cancel);
            }
        }
    }

    /// The chosen part of the picture with the drawing.
    fn finished(&mut self, r: Rect, shapes: &[Shape]) -> Option<Image> {
        let picture = self.picture.as_ref()?;
        let mut image = picture.crop(r);
        match paint(&mut image, shapes, (r.x - picture.origin.0, r.y - picture.origin.1)) {
            Ok(()) => Some(image),
            // Never hand over a picture without the blurring the user sees.
            Err(e) => {
                log(&format!("drawing: {e}"));
                self.notify(t("save_failed"), &e.message(), None);
                None
            }
        }
    }

    fn save_picture(&mut self, r: Rect, shapes: &[Shape]) {
        let Some(image) = self.finished(r, shapes) else { return };
        let format = self.settings.image_format;
        let extension = if format == ImageFormat::Png { "png" } else { "jpg" };
        let path = free_path(&self.image_dir(), win::local_time(), extension);
        match save(&image, &path, format, self.settings.jpeg_quality) {
            Ok(()) => {
                self.input(Input::Cancel);
                self.notify(t("saved_image"), &path.to_string_lossy(), Some(path.clone()));
            }
            Err(e) => self.save_failed(&path, &e),
        }
    }

    fn save_failed(&mut self, path: &Path, e: &std::io::Error) {
        log(&format!("cannot write {}: {e}", path.display()));
        let dir = path.parent().unwrap_or(path).to_string_lossy().into_owned();
        self.notify(t("save_failed"), &tf("save_failed_text", &[("path", &dir)]), None);
    }

    fn copy_picture(&mut self, r: Rect, shapes: &[Shape]) {
        let Some(image) = self.finished(r, shapes) else { return };
        match clipboard::copy_image(&image) {
            Ok(()) => self.input(Input::Cancel),
            Err(_) => self.notify(t("copy_failed"), t("clipboard_busy"), None),
        }
    }

    fn record_clicked(&mut self, region: Rect, monitor: usize) {
        if self.state != State::Selecting {
            return;
        }
        let Some(monitor) = win::monitors().get(monitor).copied() else { return };
        // Checked while the selection is still open, so nothing is lost.
        let path = free_path(&self.video_dir(), win::local_time(), "mp4");
        if let Err(e) = reserve(&path) {
            self.save_failed(&path, &e);
            return;
        }
        let _ = fs::remove_file(&path);
        self.target = Some((region, monitor));
        self.input(Input::RecordClicked);
    }

    fn start_recording(&mut self) {
        let Some((region, monitor)) = self.target else { return };
        let path = free_path(&self.video_dir(), win::local_time(), "mp4");
        let request = RecordRequest { region, monitor: monitor.handle, options: self.settings.record.clone(), path };
        match Recorder::start(request, |e| post(Msg::Recorder(e))) {
            Ok(r) => {
                match controls::Controls::show(region, monitor, r.watch()) {
                    Ok(c) => self.controls = Some(c),
                    Err(e) => log(&format!("control panel: {e}")),
                }
                self.recorder = Some(r);
                tray::show(self.window, true);
            }
            Err(e) => {
                log(&format!("recording did not start: {e}"));
                self.notify(t("record_failed"), t("record_failed_text"), None);
                self.input(Input::RecorderDone);
            }
        }
    }

    fn recorder_event(&mut self, e: RecorderEvent) {
        match e {
            RecorderEvent::AudioLost(source) => {
                log(&format!("sound source lost: {source:?}"));
                let title = if source == AudioSource::System { t("sound_lost") } else { t("mic_lost") };
                self.notify(title, t("lost_text"), None);
            }
            RecorderEvent::Finished(path) => {
                self.input(Input::RecorderDone);
                let title = if clipboard::copy_file(&path).is_ok() { t("saved_video") } else { t("saved_video_only") };
                self.notify(title, &path.to_string_lossy(), Some(path.clone()));
            }
            RecorderEvent::Failed { saved, reason } => {
                log(&format!("recording ended: {reason}"));
                self.input(Input::RecorderDone);
                match saved {
                    Some(p) => self.notify(t("record_cut"), t("record_cut_text"), Some(p)),
                    None => self.notify(t("record_failed"), t("record_failed_text"), None),
                }
            }
        }
    }

    fn ask(&mut self, q: dialog::Question, answer: impl FnOnce(usize, Option<Hotkey>) + 'static) {
        if let Some(open) = self.question.filter(|w| w.exists()) {
            open.to_front();
            return;
        }
        self.question = dialog::ask(q, active_monitor(), answer).inspect_err(|e| log(&format!("question: {e}"))).ok();
    }

    /// An answered question closes only after its answer; make room for the next one.
    fn close_question(&mut self) {
        if let Some(w) = self.question.take().filter(|w| w.exists()) {
            w.destroy();
        }
    }

    fn ask_autostart(&mut self) {
        let q = dialog::Question {
            title: t("ask_autostart_title").into(),
            text: t("ask_autostart_text").into(),
            hotkey: None,
            buttons: vec![(t("yes").into(), ButtonKind::Primary), (t("no").into(), ButtonKind::Normal)],
        };
        self.ask(q, |button, _| post(Msg::AutostartAnswer(button == 0)));
    }

    /// Registers the shortcut and asks for another one if it is taken.
    fn check_hotkey(&mut self) {
        if self.settings_window.is_none() && hotkey::register(self.window, self.settings.hotkey).is_err() {
            self.ask_hotkey();
        }
    }

    fn ask_hotkey(&mut self) {
        let key = hotkey::label_of(self.settings.hotkey);
        let q = dialog::Question {
            title: tf("ask_hotkey_title", &[("key", &key)]),
            text: t("ask_hotkey_text").into(),
            hotkey: Some(SPARE_HOTKEY),
            buttons: vec![(t("ok").into(), ButtonKind::Primary), (t("cancel").into(), ButtonKind::Normal)],
        };
        self.ask(q, |button, hotkey| {
            if let (0, Some(h)) = (button, hotkey) {
                post(Msg::HotkeyAnswer(h));
            }
        });
    }

    fn ask_discard(&mut self) {
        if let Some(open) = self.discard_question.filter(|w| w.exists()) {
            open.to_front();
            return;
        }
        let q = dialog::Question {
            title: t("ask_discard_title").into(),
            text: t("ask_discard_text").into(),
            hotkey: None,
            buttons: vec![(t("rec_discard").into(), ButtonKind::Danger), (t("ask_keep").into(), ButtonKind::Normal)],
        };
        let answer = |button, _| {
            if button == 0 {
                post(Msg::Discard);
            }
        };
        self.discard_question = dialog::ask(q, active_monitor(), answer).inspect_err(|e| log(&format!("question: {e}"))).ok();
        if let Some(w) = self.discard_question {
            w.keep_on_top();
        }
    }

    fn discard(&mut self) {
        // The recording may have ended while the question was open.
        if self.state == State::Recording {
            self.controls = None;
            if let Some(r) = self.recorder.take() {
                r.discard();
            }
            self.input(Input::RecorderDone);
        }
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Select => self.input(Input::TrayClick),
            Command::OpenImages => open_folder(&self.image_dir()),
            Command::OpenVideos => open_folder(&self.video_dir()),
            Command::Settings => self.open_settings(),
            Command::Language(l) => {
                self.settings.language = l.map(|l| l.code().to_owned());
                self.apply_look();
            }
            Command::Theme(choice) => {
                self.settings.theme = choice;
                self.apply_look();
            }
            Command::Autostart => {
                if let Err(e) = autostart::set(!autostart::is_enabled()) {
                    log(&format!("autostart: {e}"));
                }
            }
            Command::Update => self.offer_update(),
            Command::Uninstall => self.ask_uninstall(),
            Command::Quit => {
                self.finish_recording();
                unsafe { PostQuitMessage(0) };
            }
        }
    }

    /// Downloads a newer version in the background, once a day.
    fn check_update(&mut self) {
        // A clock set back must not stop the checks.
        let recent = self.checked.and_then(|t| t.elapsed().ok()).is_some_and(|e| e < DAY);
        if self.checking || recent || !self.settings.updates {
            return;
        }
        self.checking = true;
        std::thread::spawn(|| post(Msg::UpdateChecked(update::check())));
    }

    fn update_checked(&mut self, result: std::io::Result<Option<Update>>) {
        self.checking = false;
        match result {
            Ok(found) => {
                self.checked = Some(SystemTime::now());
                self.update = found.filter(|_| self.settings.updates);
                self.announce_update();
            }
            // Often just no connection, tried again in an hour.
            Err(e) => log(&format!("update: {e}")),
        }
        unsafe { SetTimer(Some(self.window), TRIM, 3000, None) };
    }

    /// Tells about each version once, never during a selection or a recording.
    fn announce_update(&mut self) {
        let Some(version) = self.update.as_ref().map(|u| u.version.clone()) else { return };
        if self.state == State::Idle && self.announced.as_ref() != Some(&version) {
            self.notify(&tf("update_title", &[("version", &version)]), t("update_click"), None);
            self.notified_update = true;
            self.announced = Some(version);
        }
    }

    fn offer_update(&mut self) {
        let Some(u) = &self.update else { return };
        let title = tf("update_title", &[("version", &u.version)]);
        let news = (t("update_news").to_owned(), ButtonKind::Normal);
        let later = (t("update_later").to_owned(), ButtonKind::Normal);
        if u.stored {
            let buttons = vec![(t("update_now").into(), ButtonKind::Primary), news, later];
            let q = dialog::Question { title, text: t("update_text").into(), hotkey: None, buttons };
            self.ask(q, |button, _| match button {
                0 => post(Msg::InstallUpdate),
                1 => open_page(),
                _ => {}
            });
        } else {
            let buttons = vec![(t("update_page").into(), ButtonKind::Primary), later];
            let q = dialog::Question { title, text: t("update_manual").into(), hotkey: None, buttons };
            self.ask(q, |button, _| {
                if button == 0 {
                    open_page();
                }
            });
        }
    }

    fn ask_uninstall(&mut self) {
        let q = dialog::Question {
            title: t("ask_uninstall_title").into(),
            text: t("ask_uninstall_text").into(),
            hotkey: None,
            buttons: vec![(t("uninstall").into(), ButtonKind::Danger), (t("cancel").into(), ButtonKind::Normal)],
        };
        self.ask(q, |button, _| {
            if button == 0 {
                post(Msg::Uninstall);
            }
        });
    }

    fn install_update(&mut self) {
        // A video being recorded is finished first.
        self.finish_recording();
        match update::install() {
            Ok(()) => unsafe { PostQuitMessage(0) },
            Err(e) => {
                log(&format!("update not installed: {e}"));
                self.notify(t("update_failed"), t("update_manual"), None);
            }
        }
    }

    /// Stops and waits until the file is complete.
    fn finish_recording(&mut self) {
        self.controls = None;
        if let Some(r) = self.recorder.take() {
            r.stop_and_wait();
        }
    }

    fn apply_look(&mut self) {
        self.store();
        apply_language(&self.settings);
        theme::set(self.settings.theme);
        tray::apply_menu_theme();
        refresh_all();
    }

    fn open_settings(&mut self) {
        if let Some((w, _)) = &self.settings_window {
            w.to_front();
            return;
        }
        match settings_window::open(&self.settings, autostart::is_enabled(), active_monitor()) {
            Ok(s) => self.settings_window = Some(s),
            Err(e) => {
                log(&format!("settings window: {e}"));
            }
        }
    }

    fn accept_settings(&mut self) {
        let Some((_, draft)) = &self.settings_window else { return };
        // Language, theme or video options may have changed elsewhere meanwhile.
        let (new, start) = {
            let d = draft.borrow();
            (self.settings.with_changes(&d.opened_with, &d.settings), (d.autostart != d.autostart_before).then_some(d.autostart))
        };
        self.settings = new;
        if self.settings.updates {
            unsafe { SetTimer(Some(self.window), UPDATE, 1000, None) };
        } else {
            self.update = None;
            self.checked = None;
        }
        if let Some(start) = start
            && let Err(e) = autostart::set(start)
        {
            log(&format!("autostart: {e}"));
        }
        self.apply_look();
    }

    fn browse(&self, which: Folder) -> Option<(HWND, Folder, PathBuf)> {
        let (window, _) = self.settings_window.as_ref()?;
        let current = match which {
            Folder::Images => self.image_dir(),
            Folder::Videos => self.video_dir(),
        };
        Some((window.0, which, current))
    }

    fn picked(&mut self, which: Folder, folder: PathBuf) {
        let Some((window, draft)) = &self.settings_window else { return };
        let mut d = draft.borrow_mut();
        match which {
            Folder::Images => d.settings.image_dir = Some(folder),
            Folder::Videos => d.settings.video_dir = Some(folder),
        }
        window.invalidate();
    }
}

fn pick_folder(owner: HWND, current: &Path) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(current), None) {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

/// The latest release with its changes.
fn open_page() {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(update::PAGE), None, None, SW_SHOWNORMAL) };
}

fn open_folder(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(dir), None, None, SW_SHOWNORMAL) };
}

/// Opens the folder in Explorer with the file selected.
fn reveal(file: &Path) {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(file));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
    }
}

/// What the tray menu needs, `None` while a message is being handled.
fn menu_data() -> Option<(Settings, Option<String>)> {
    APP.with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().map(|a| (a.settings.clone(), a.update.as_ref().map(|u| u.version.clone())))))
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    thread_local! {
        static TASKBAR_CREATED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    }
    unsafe {
        match msg {
            WM_QUEUE => drain(),
            WM_TIMER if wp.0 == TRIM => {
                let _ = KillTimer(Some(hwnd), TRIM);
                let idle = APP.with(|a| a.try_borrow().is_ok_and(|a| a.as_ref().is_some_and(|a| a.state == State::Idle)));
                if idle {
                    win::trim_memory();
                }
            }
            WM_TIMER if wp.0 == UPDATE => {
                SetTimer(Some(hwnd), UPDATE, HOUR, None);
                post(Msg::CheckUpdate);
            }
            WM_TIMER if wp.0 == ANNOUNCE => {
                let _ = KillTimer(Some(hwnd), ANNOUNCE);
                post(Msg::AnnounceUpdate);
            }
            WM_HOTKEY => post(Msg::Input(Input::Hotkey)),
            WM_SECOND => post(Msg::Input(Input::SecondInstance)),
            WM_TRAY => match lp.0 as u32 & 0xFFFF {
                WM_LBUTTONUP => post(Msg::Input(Input::TrayClick)),
                WM_RBUTTONUP => {
                    if let Some((settings, update)) = menu_data()
                        && let Some(c) = tray::menu(hwnd, &settings, autostart::is_enabled(), update.as_deref())
                    {
                        post(Msg::Command(c));
                    }
                }
                NIN_BALLOONUSERCLICK => post(Msg::NotificationClicked),
                _ => {}
            },
            // Asked to end from outside, for example by `taskkill`.
            WM_CLOSE => post(Msg::Command(Command::Quit)),
            WM_SETTINGCHANGE => {
                tray::apply_menu_theme();
                refresh_all();
            }
            WM_DISPLAYCHANGE => {
                // The frozen picture no longer matches the monitors.
                let selecting = APP.with(|a| a.try_borrow().is_ok_and(|a| a.as_ref().is_some_and(|a| a.state == State::Selecting)));
                if selecting {
                    post(Msg::Input(Input::Cancel));
                }
            }
            WM_QUERYENDSESSION => {
                APP.with(|a| {
                    if let Ok(mut a) = a.try_borrow_mut()
                        && let Some(a) = a.as_mut()
                        && a.recorder.is_some()
                    {
                        let _ = ShutdownBlockReasonCreate(hwnd, &HSTRING::from(t("finishing")));
                        a.finish_recording();
                        let _ = ShutdownBlockReasonDestroy(hwnd);
                    }
                });
                return LRESULT(1);
            }
            m if m == TASKBAR_CREATED.with(|m| *m) => {
                let recording = APP.with(|a| a.try_borrow().is_ok_and(|a| a.as_ref().is_some_and(|a| a.recorder.is_some())));
                tray::show(hwnd, recording);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
