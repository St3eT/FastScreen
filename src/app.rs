//! Ties everything together. All windows live on one thread and talk to the
//! program by posting messages, which are handled one at a time.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::camera::Bubble;
use crate::clip::Format;
use crate::geometry::{MonitorInfo, Rect};
use crate::i18n::{self, Lang, t, tf};
use crate::log::log;
use crate::naming::{free_path, newest_video};
use crate::overlay::drawing::{Shape, paint};
use crate::platform::shell::{self, open_target, pick_folder, reveal};
use crate::platform::{self, Event, TextError, Timer, autostart, clipboard, install, ocr, system};
use crate::recorder::{self, AudioSource, RecordRequest, Recorder, RecorderEvent};
use crate::screenshot::{Frozen, Image, save};
use crate::settings::{self, Hotkey, ImageFormat, RecordOptions, Settings};
use crate::settings_window::{self, Draft, Folder};
use crate::state::{Action, Input, State, step};
use crate::tray::{self, Command};
use crate::ui::theme;
use crate::ui::widgets::ButtonKind;
use crate::ui::window::{Window, refresh_all};
use crate::update::{self, Look, Shown, Update};
use crate::{code, controls, dialog, editor, hotkey, overlay, pin};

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
    Pin(Rect, Vec<Shape>),
    SavePinned(Arc<Image>),
    CopyPinned(Arc<Image>),
    /// The selection now shows this.
    Picture(Arc<Frozen>),
    /// The selection was searched for a QR code.
    CodeRead,
    CopyText(String),
    OpenLink(String),
    /// Copy the text in the area.
    ReadText(Rect),
    /// The number of the selection it was asked in, and the text found.
    TextRead(u32, Result<String, TextError>),
    /// The colour and the size used last.
    DrawStyle(usize, usize),
    Watermark(bool, String),
    /// The area, its monitor and the window, when a whole window was chosen.
    Record(Rect, usize, Option<isize>),
    Options(RecordOptions),
    Recorder(RecorderEvent),
    /// The editor saved a file, or why it could not.
    Exported(Format, Result<PathBuf, String>),
    /// The first picture came.
    CameraReady,
    CameraLost(String),
    /// A video left unfinished by a crash plays again.
    Rescued(PathBuf),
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
    /// Asked for with the button in Settings.
    CheckUpdateNow,
    AnnounceUpdate,
    UpdateChecked(std::io::Result<Option<Update>>),
    InstallUpdate,
    Uninstall,
}

static QUEUE: Mutex<VecDeque<Msg>> = Mutex::new(VecDeque::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Hands a message to the program, from any thread.
pub fn post(msg: Msg) {
    QUEUE.lock().unwrap().push_back(msg);
    shell::wake();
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
    settings: Settings,
    state: State,
    picture: Option<Arc<Frozen>>,
    overlay: Option<Window>,
    /// Tells the selection to choose this area.
    again: overlay::Again,
    /// Number of the open selection.
    opened: u32,
    reading: bool,
    countdown: Option<Window>,
    target: Option<(Rect, MonitorInfo)>,
    /// Recorded instead of the area.
    target_window: Option<isize>,
    recorder: Option<Recorder>,
    /// Makes a recording start sooner. Kept from the selection until then.
    warm: Option<platform::encoder::Warm>,
    /// When the recording was asked for.
    asked: i64,
    controls: Option<controls::Controls>,
    camera: Option<Bubble>,
    settings_window: Option<(Window, Rc<RefCell<Draft>>)>,
    editor: Option<Window>,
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
    /// Shown in the Settings window.
    shown: Rc<RefCell<Shown>>,
    /// Last successful look for a new version.
    checked: Option<SystemTime>,
}

/// Told once after the program starts.
pub enum News {
    Installed,
    Updated,
}

pub fn run(background: bool, news: Option<News>) -> platform::Result<()> {
    let settings = settings::load(&system::settings_file());
    apply_language(&settings);
    theme::set(settings.theme);
    tray::apply_menu_theme();
    shell::open(on_event)?;
    tray::show(false);
    install::register();
    if let Err(e) = autostart::repair_path() {
        log(&format!("autostart path: {e}"));
    }
    let shown = Rc::new(RefCell::new(Shown { checked: settings.update_checked.clone(), ..Default::default() }));
    let mut app = App {
        settings,
        state: State::Idle,
        picture: None,
        overlay: None,
        again: Default::default(),
        opened: 0,
        reading: false,
        countdown: None,
        target: None,
        target_window: None,
        recorder: None,
        warm: None,
        asked: 0,
        controls: None,
        camera: None,
        settings_window: None,
        editor: None,
        question: None,
        discard_question: None,
        notified: None,
        update: None,
        announced: None,
        notified_update: false,
        checking: false,
        shown,
        checked: None,
    };
    // The first drawing loads the graphics driver, which would delay the first selection.
    platform::canvas::warm_up();
    app.begin(background);
    rescue();
    match news {
        Some(News::Installed) => app.notify(t("installed"), t("installed_text"), None),
        Some(News::Updated) => app.notify("FastScreen", &tf("updated", &[("version", env!("CARGO_PKG_VERSION"))]), None),
        None => {}
    }
    shell::set_timer(Timer::Update, FIRST_CHECK);
    shell::set_timer(Timer::Trim, 3000);
    APP.with(|a| *a.borrow_mut() = Some(app));
    shell::run();
    tray::remove();
    Ok(())
}

fn apply_language(s: &Settings) {
    i18n::set(Lang::from_locale(&s.language.clone().unwrap_or_else(system::ui_locale)));
}

/// Holds the path of the video being recorded, and nothing otherwise.
fn note() -> PathBuf {
    system::log_file().with_file_name("recording.txt")
}

/// Completes the video that was being recorded when the program ended by itself.
fn rescue() {
    let Ok(path) = fs::read_to_string(note()) else { return };
    let _ = fs::remove_file(note());
    std::thread::spawn(move || match recorder::complete(Path::new(&path)) {
        Ok(()) => post(Msg::Rescued(path.into())),
        Err(e) => log(&format!("unfinished video: {e}")),
    });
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
        let taken = hotkey::register(self.settings.hotkey).is_err();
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
        if let Err(e) = settings::save(&system::settings_file(), &self.settings) {
            log(&format!("settings not saved: {e}"));
        }
    }

    fn notify(&mut self, title: &str, body: &str, open: Option<PathBuf>) {
        tray::notify(title, body);
        self.notified = open;
        self.notified_update = false;
    }

    fn image_dir(&self) -> PathBuf {
        self.settings.image_dir.clone().unwrap_or_else(system::default_image_dir)
    }

    fn video_dir(&self) -> PathBuf {
        self.settings.video_dir.clone().unwrap_or_else(system::default_video_dir)
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Input(i) => self.input(i),
            Msg::Command(c) => self.command(c),
            Msg::Save(r, shapes) => {
                self.remember(r);
                self.save_picture(r, &shapes);
            }
            Msg::Copy(r, shapes) => {
                self.remember(r);
                if let Some(image) = self.finished(r, &shapes)
                    && self.copied(clipboard::copy_image(&image))
                {
                    self.input(Input::Cancel);
                }
            }
            Msg::Pin(r, shapes) => {
                self.remember(r);
                self.pin(r, &shapes);
            }
            Msg::ReadText(r) => {
                self.remember(r);
                self.read_text(r);
            }
            Msg::TextRead(opened, result) => self.text_read(opened, result),
            Msg::SavePinned(image) => {
                self.save_image(&image);
            }
            Msg::CopyPinned(image) => {
                self.copied(clipboard::copy_image(&image));
            }
            Msg::CodeRead => {
                if let Some(w) = self.overlay {
                    w.invalidate();
                }
            }
            Msg::CopyText(text) => {
                if self.copied(clipboard::copy_text(&text)) {
                    self.input(Input::Cancel);
                }
            }
            Msg::OpenLink(address) => {
                if code::is_link(&address) {
                    self.input(Input::Cancel);
                    open_target(address);
                }
            }
            Msg::DrawStyle(color, size) => {
                self.settings.draw_color = color;
                self.settings.draw_size = size;
                self.store();
            }
            Msg::Watermark(on, text) => {
                self.settings.watermark = on;
                self.settings.watermark_text = text;
                self.store();
            }
            Msg::Record(r, monitor, window) => self.record_clicked(r, monitor, window),
            Msg::Options(o) => {
                self.settings.record = o;
                self.store();
            }
            Msg::Picture(p) => {
                if self.picture.is_some() {
                    self.picture = Some(p);
                }
            }
            Msg::Recorder(e) => self.recorder_event(e),
            Msg::Exported(format, result) => self.exported(format, result),
            Msg::CameraReady => {
                if let Some(c) = &mut self.camera
                    && let Err(e) = c.show()
                {
                    log(&format!("camera window: {e}"));
                }
            }
            Msg::CameraLost(why) => {
                log(&format!("camera: {why}"));
                if self.camera.take().is_some() {
                    self.notify(t("camera_lost"), t("lost_text"), None);
                }
            }
            Msg::Rescued(path) => self.notify(t("rescued"), &path.to_string_lossy(), Some(path.clone())),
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
            Msg::HotkeyListening(true) => hotkey::unregister(),
            Msg::HotkeyListening(false) => {
                let _ = hotkey::register(self.settings.hotkey);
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
            Msg::CheckUpdate => self.check_update(false),
            Msg::CheckUpdateNow => self.check_update(true),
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
            Action::SameArea => {
                self.again.set(self.settings.last_area);
                if let Some(w) = self.overlay {
                    w.invalidate();
                }
            }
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
                self.camera = None;
            }
        }
        if self.state == State::Idle {
            self.warm = None;
            self.close_countdown();
            self.controls = None;
            self.camera = None;
            if self.recorder.take().is_some() {
                let _ = fs::remove_file(note());
            }
            // Nothing is left to discard.
            if let Some(w) = self.discard_question.take().filter(|w| w.exists()) {
                w.destroy();
            }
            tray::show(false);
            shell::set_timer(Timer::Trim, 3000);
            // Later, so it does not replace the message about a saved file.
            shell::set_timer(Timer::Announce, 8000);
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
        let began = system::now();
        self.settings.record.presses = false;
        self.opened += 1;
        self.reading = false;
        self.again.set(None);
        let windows = system::windows();
        let opened = system::grab().and_then(|p| {
            let p = Arc::new(p);
            self.picture = Some(p.clone());
            overlay::open(p, &system::monitors(), &windows, &self.settings, self.again.clone())
        });
        match opened {
            Ok(w) => {
                self.overlay = Some(w);
                self.warm = Some(platform::encoder::warm());
                log(&format!("selection shown in {} ms", (system::now() - began) / 10_000));
            }
            Err(e) => {
                log(&format!("selection: {e}"));
                self.notify(t("capture_failed"), &platform::reason(&e), None);
                self.input(Input::Cancel);
            }
        }
    }

    fn remember(&mut self, r: Rect) {
        if self.settings.last_area != Some(r) {
            self.settings.last_area = Some(r);
            self.store();
        }
    }

    /// In the background, the selection stays open until the text is copied.
    fn read_text(&mut self, r: Rect) {
        let Some(picture) = self.picture.as_ref().filter(|_| !self.reading) else { return };
        let (image, opened) = (picture.crop(r), self.opened);
        self.reading = true;
        std::thread::spawn(move || post(Msg::TextRead(opened, ocr::read(&image))));
    }

    fn text_read(&mut self, opened: u32, result: Result<String, TextError>) {
        // Another selection may be open by now, or none.
        if self.opened != opened || self.picture.is_none() {
            return;
        }
        self.reading = false;
        match result {
            Ok(text) if text.trim().is_empty() => self.notify(t("text_none"), t("text_none_text"), None),
            Ok(text) => {
                if self.copied(clipboard::copy_text(&text)) {
                    self.input(Input::Cancel);
                    self.notify(t("text_copied"), &code::shown(&text, 120), None);
                }
            }
            Err(TextError::NoLanguage) => self.notify(t("text_failed"), t("text_no_language"), None),
            Err(TextError::Other(e)) => {
                log(&format!("reading text: {e}"));
                self.notify(t("text_failed"), &e, None);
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
                self.notify(t("save_failed"), &platform::reason(&e), None);
                None
            }
        }
    }

    fn save_picture(&mut self, r: Rect, shapes: &[Shape]) {
        if let Some(image) = self.finished(r, shapes)
            && self.save_image(&image)
        {
            self.input(Input::Cancel);
        }
    }

    fn save_image(&mut self, image: &Image) -> bool {
        let format = self.settings.image_format;
        let extension = if format == ImageFormat::Png { "png" } else { "jpg" };
        let path = free_path(&self.image_dir(), system::local_time(), extension);
        let result = save(image, &path, format, self.settings.jpeg_quality);
        match &result {
            Ok(()) => self.notify(t("saved_image"), &path.to_string_lossy(), Some(path.clone())),
            Err(e) => self.save_failed(&path, e),
        }
        result.is_ok()
    }

    fn save_failed(&mut self, path: &Path, e: &std::io::Error) {
        log(&format!("cannot write {}: {e}", path.display()));
        let dir = path.parent().unwrap_or(path).to_string_lossy().into_owned();
        self.notify(t("save_failed"), &tf("save_failed_text", &[("path", &dir)]), None);
    }

    /// Tells when it did not work.
    fn copied(&mut self, result: Result<(), clipboard::ClipboardBusy>) -> bool {
        if result.is_err() {
            self.notify(t("copy_failed"), t("clipboard_busy"), None);
        }
        result.is_ok()
    }

    /// The window lives on its own until it is closed.
    fn pin(&mut self, r: Rect, shapes: &[Shape]) {
        let Some(image) = self.finished(r, shapes) else { return };
        let middle = (r.x + r.w / 2, r.y + r.h / 2);
        let scale = system::monitors().iter().find(|m| m.rect.contains(middle)).map_or(1.0, |m| m.scale);
        let place = Rect { w: image.w as i32, h: image.h as i32, ..r };
        match pin::show(image, place, scale) {
            Ok(_) => self.input(Input::Cancel),
            Err(e) => {
                log(&format!("pin: {e}"));
                self.notify(t("capture_failed"), &platform::reason(&e), None);
            }
        }
    }

    fn record_clicked(&mut self, region: Rect, monitor: usize, window: Option<isize>) {
        if self.state != State::Selecting {
            return;
        }
        let Some(monitor) = system::monitors().get(monitor).copied() else { return };
        // Checked while the selection is still open, so nothing is lost.
        let path = free_path(&self.video_dir(), system::local_time(), "mp4");
        if let Err(e) = reserve(&path) {
            self.save_failed(&path, &e);
            return;
        }
        let _ = fs::remove_file(&path);
        self.remember(region);
        self.target = Some((region, monitor));
        // The camera is a window of its own, which only a recorded area shows.
        self.target_window = window.filter(|_| !self.wants_camera());
        self.start_camera();
        self.input(Input::RecordClicked);
    }

    fn wants_camera(&self) -> bool {
        platform::camera::AVAILABLE && self.settings.record.camera.is_some()
    }

    /// Before the countdown, because cameras need a while.
    fn start_camera(&mut self) {
        if let (Some((region, monitor)), Some(id), true, None) = (self.target, self.settings.record.camera.clone(), self.wants_camera(), &self.camera) {
            self.camera = Bubble::start(id, region, monitor).inspect_err(|e| log(&format!("camera: {e}"))).ok();
        }
    }

    fn start_recording(&mut self) {
        self.asked = system::now();
        let Some((region, monitor)) = self.target else { return };
        let path = free_path(&self.video_dir(), system::local_time(), "mp4");
        let request = RecordRequest { region, monitor: monitor.handle, window: self.target_window, options: self.settings.record.clone(), hotkey: Some(self.settings.hotkey), path: path.clone() };
        let kept = fs::create_dir_all(note().parent().unwrap_or(Path::new(""))).and_then(|()| fs::write(note(), path.to_string_lossy().as_bytes()));
        if let Err(e) = kept {
            log(&format!("note about the recording: {e}"));
        }
        match Recorder::begin(request, |e| post(Msg::Recorder(e))) {
            Ok(r) => {
                match controls::Controls::show(region, monitor, r.watch(), self.target_window.is_none()) {
                    Ok(c) => self.controls = Some(c),
                    Err(e) => log(&format!("control panel: {e}")),
                }
                self.recorder = Some(r);
                tray::show(true);
            }
            Err(e) => {
                log(&format!("recording did not start: {e}"));
                let _ = fs::remove_file(note());
                self.notify(t("record_failed"), t("record_failed_text"), None);
                self.input(Input::RecorderDone);
            }
        }
    }

    fn recorder_event(&mut self, e: RecorderEvent) {
        match e {
            RecorderEvent::Started(follows_window) => {
                log(&format!("recording started in {} ms", (system::now() - self.asked) / 10_000));
                self.warm = None;
                if let Some(c) = &mut self.controls {
                    c.started();
                    if self.target_window.is_some() && !follows_window {
                        c.add_frame();
                    }
                }
            }
            RecorderEvent::Cancelled => self.input(Input::RecorderDone),
            RecorderEvent::AudioLost(source) => {
                log(&format!("sound source lost: {source:?}"));
                let title = if source == AudioSource::System { t("sound_lost") } else { t("mic_lost") };
                self.notify(title, t("lost_text"), None);
            }
            RecorderEvent::Finished(path) => {
                self.input(Input::RecorderDone);
                let title = if clipboard::copy_file(&path).is_ok() { t("saved_video") } else { t("saved_video_only") };
                self.notify(title, &path.to_string_lossy(), Some(path.clone()));
                if self.settings.record.edit && platform::clip::AVAILABLE {
                    self.edit_video(path);
                }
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

    /// Replaces a video opened earlier, unless it is just being saved.
    fn edit_video(&mut self, path: PathBuf) {
        if let Some(open) = self.editor.take().filter(|w| w.exists()) {
            if editor::is_saving() {
                open.to_front();
                self.editor = Some(open);
                return;
            }
            open.destroy();
        }
        self.editor = editor::open(path, system::active_monitor()).inspect_err(|e| log(&format!("editor: {e}"))).ok();
    }

    /// An unfinished file is deleted, the original stays.
    fn close_editor(&mut self) {
        if let Some(w) = self.editor.take().filter(|w| w.exists()) {
            w.destroy();
        }
    }

    fn exported(&mut self, format: Format, result: Result<PathBuf, String>) {
        match result {
            Ok(path) => {
                self.close_editor();
                let copied = clipboard::copy_file(&path).is_ok();
                let title = match (format, copied) {
                    (Format::Video, true) => "saved_video",
                    (Format::Video, false) => "saved_video_only",
                    (Format::Gif, true) => "saved_gif",
                    (Format::Gif, false) => "saved_gif_only",
                };
                self.notify(t(title), &path.to_string_lossy(), Some(path.clone()));
                shell::set_timer(Timer::Trim, 3000);
            }
            Err(e) => {
                log(&format!("video not saved: {e}"));
                self.notify(t("save_failed"), t("record_failed_text"), None);
            }
        }
    }

    fn ask(&mut self, q: dialog::Question, answer: impl FnOnce(usize, Option<Hotkey>) + 'static) {
        if let Some(open) = self.question.filter(|w| w.exists()) {
            open.to_front();
            return;
        }
        self.question = dialog::ask(q, system::active_monitor(), answer).inspect_err(|e| log(&format!("question: {e}"))).ok();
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
        if self.settings_window.is_none() && hotkey::register(self.settings.hotkey).is_err() {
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
        self.discard_question = dialog::ask(q, system::active_monitor(), answer).inspect_err(|e| log(&format!("question: {e}"))).ok();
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
                let _ = fs::remove_file(note());
            }
            self.input(Input::RecorderDone);
        }
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Select => self.input(Input::TrayClick),
            Command::SelectAgain => {
                self.input(Input::TrayClick);
                if self.state == State::Selecting {
                    self.input(Input::Hotkey);
                }
            }
            Command::OpenImages => open_folder(&self.image_dir()),
            Command::OpenVideos => open_folder(&self.video_dir()),
            Command::EditVideo => match newest_video(&self.video_dir(), self.recorder.as_ref().map(Recorder::path)) {
                Some(path) => self.edit_video(path),
                None => self.notify("FastScreen", t("edit_nothing"), None),
            },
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
                shell::quit();
            }
        }
    }

    /// Downloads a newer version in the background, once a day or when asked to.
    fn check_update(&mut self, asked: bool) {
        // A clock set back must not stop the checks.
        let recent = self.checked.and_then(|t| t.elapsed().ok()).is_some_and(|e| e < DAY);
        if self.checking || !asked && (recent || !self.settings.updates) {
            return;
        }
        self.checking = true;
        self.show_look(Look::Running);
        std::thread::spawn(|| post(Msg::UpdateChecked(update::check())));
    }

    fn show_look(&self, look: Look) {
        *self.shown.borrow_mut() = Shown { look, checked: self.settings.update_checked.clone() };
        if let Some((w, _)) = &self.settings_window {
            w.invalidate();
        }
    }

    fn update_checked(&mut self, result: std::io::Result<Option<Update>>) {
        self.checking = false;
        match result {
            Ok(found) => {
                self.checked = Some(SystemTime::now());
                self.settings.update_checked = Some(update::stamp(system::local_time()));
                self.store();
                self.update = found;
                let look = self.update.as_ref().map_or(Look::Newest, |u| Look::Found(u.version.clone()));
                if self.settings_window.is_some() {
                    // The window tells about it.
                    self.announced = self.update.as_ref().map(|u| u.version.clone());
                }
                self.show_look(look);
                self.announce_update();
            }
            // Often just no connection, tried again in an hour.
            Err(e) => {
                log(&format!("update: {e}"));
                self.show_look(Look::Failed);
            }
        }
        shell::set_timer(Timer::Trim, 3000);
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
                1 => open_target(update::PAGE),
                _ => {}
            });
        } else {
            let buttons = vec![(t("update_page").into(), ButtonKind::Primary), later];
            let q = dialog::Question { title, text: t("update_manual").into(), hotkey: None, buttons };
            self.ask(q, |button, _| {
                if button == 0 {
                    open_target(update::PAGE);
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
            Ok(()) => shell::quit(),
            Err(e) => {
                log(&format!("update not installed: {e}"));
                self.notify(t("update_failed"), t("update_manual"), None);
            }
        }
    }

    /// Stops and waits until the file is complete.
    fn finish_recording(&mut self) {
        self.controls = None;
        self.close_editor();
        if let Some(r) = self.recorder.take() {
            r.stop_and_wait();
            let _ = fs::remove_file(note());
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
        match settings_window::open(&self.settings, autostart::is_enabled(), system::active_monitor(), self.shown.clone()) {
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
        let before = std::mem::replace(&mut self.settings, new);
        if self.settings.updates {
            shell::set_timer(Timer::Update, 1000);
        } else if before.updates {
            self.update = None;
            self.checked = None;
            if !self.checking {
                self.show_look(Look::NotYet);
            }
        }
        if let Some(start) = start
            && let Err(e) = autostart::set(start)
        {
            log(&format!("autostart: {e}"));
        }
        self.apply_look();
    }

    fn browse(&self, which: Folder) -> Option<(Window, Folder, PathBuf)> {
        let (window, _) = self.settings_window.as_ref()?;
        let current = match which {
            Folder::Images => self.image_dir(),
            Folder::Videos => self.video_dir(),
        };
        Some((*window, which, current))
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

fn open_folder(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    open_target(dir);
}

/// Asks the program something, `None` while a message is being handled.
fn ask_app<T>(f: impl FnOnce(&App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().map(f)))
}

fn on_event(e: Event) {
    match e {
        Event::Wake => drain(),
        Event::Timer(Timer::Trim) => {
            shell::stop_timer(Timer::Trim);
            if ask_app(|a| a.state == State::Idle) == Some(true) {
                system::trim_memory();
            }
        }
        Event::Timer(Timer::Update) => {
            shell::set_timer(Timer::Update, HOUR);
            post(Msg::CheckUpdate);
        }
        Event::Timer(Timer::Announce) => {
            shell::stop_timer(Timer::Announce);
            post(Msg::AnnounceUpdate);
        }
        Event::Hotkey => post(Msg::Input(Input::Hotkey)),
        Event::SecondInstance => post(Msg::Input(Input::SecondInstance)),
        Event::TrayClick => post(Msg::Input(Input::TrayClick)),
        Event::TrayMenu => {
            let entries = ask_app(|a| tray::menu(&a.settings, autostart::is_enabled(), a.update.as_ref().map(|u| u.version.as_str())));
            if let Some(c) = entries.and_then(|e| tray::popup(&e)) {
                post(Msg::Command(c));
            }
        }
        Event::TrayLost => tray::show(ask_app(|a| a.recorder.is_some()) == Some(true)),
        Event::NotificationClicked => post(Msg::NotificationClicked),
        Event::Quit => post(Msg::Command(Command::Quit)),
        Event::SettingsChanged => {
            tray::apply_menu_theme();
            refresh_all();
        }
        Event::MonitorsChanged => {
            // The frozen picture no longer matches the monitors.
            if ask_app(|a| a.state == State::Selecting) == Some(true) {
                post(Msg::Input(Input::Cancel));
            }
        }
        Event::SessionEnding => APP.with(|a| {
            if let Ok(mut a) = a.try_borrow_mut()
                && let Some(a) = a.as_mut()
                && (a.recorder.is_some() || a.editor.is_some())
            {
                let _hold = shell::hold_session(t("finishing"));
                a.finish_recording();
            }
        }),
    }
}
