//! Real recordings of the real screen. Run with:
//! cargo test --test recording -- --ignored --test-threads=1

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::Duration;

use fastscreen::geometry::Rect;
use fastscreen::recorder::{AudioSource, RecordRequest, Recorder, RecorderEvent};
use fastscreen::settings::RecordOptions;
use fastscreen::platform::system;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::HSTRING;

struct Clip {
    size: (u32, u32),
    seconds: f64,
    frames: u32,
    has_audio: bool,
    /// Last frame, BGRX.
    last: Vec<u8>,
}

fn read(path: &Path) -> Clip {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1).unwrap();
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).unwrap();
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs).unwrap();
        let (v, a) = (MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32);
        let has_audio = reader.GetNativeMediaType(a, 0).is_ok();
        let t = MFCreateMediaType().unwrap();
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).unwrap();
        reader.SetCurrentMediaType(v, None, &t).unwrap();
        let fs = reader.GetCurrentMediaType(v).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
        let (mut frames, mut end, mut last) = (0, 0i64, vec![]);
        loop {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            reader.ReadSample(v, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)).unwrap();
            if let Some(s) = sample {
                frames += 1;
                end = ts + s.GetSampleDuration().unwrap();
                let b = s.ConvertToContiguousBuffer().unwrap();
                let (mut p, mut n) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut n)).unwrap();
                last = std::slice::from_raw_parts(p, n as usize).to_vec();
                b.Unlock().unwrap();
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        Clip { size: ((fs >> 32) as u32, fs as u32), seconds: end as f64 / 1e7, frames, has_audio, last }
    }
}

fn silent() -> RecordOptions {
    RecordOptions { system_audio: false, cursor: false, ..Default::default() }
}

fn start(name: &str, monitor: usize, at: (i32, i32, i32, i32), options: RecordOptions) -> (Recorder, PathBuf, Receiver<RecorderEvent>) {
    system::set_dpi_awareness();
    let m = system::monitors()[monitor];
    let path = std::env::temp_dir().join(format!("fastscreen-test-{name}.mp4"));
    let _ = std::fs::remove_file(&path);
    let region = Rect { x: m.rect.x + at.0, y: m.rect.y + at.1, w: at.2, h: at.3 };
    let (tx, rx) = channel();
    let r = Recorder::start(RecordRequest { region, monitor: m.handle, window: None, options, hotkey: None, path: path.clone() }, move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    (r, path, rx)
}

fn finished(rx: &Receiver<RecorderEvent>) -> PathBuf {
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).expect("recorder finishes") {
            RecorderEvent::Finished(p) => return p,
            RecorderEvent::Failed { reason, .. } => panic!("{reason}"),
            _ => {}
        }
    }
}

fn about(value: f64, expected: f64) {
    assert!((value - expected).abs() <= 0.2, "{value} s instead of {expected} s");
}

#[test]
#[ignore = "records the screen"]
fn static_screen_has_full_length() {
    let (r, path, rx) = start("static", 0, (0, 0, 64, 64), RecordOptions::default());
    sleep(Duration::from_secs(3));
    about(r.elapsed().as_secs_f64(), 3.0);
    r.stop();
    assert_eq!(finished(&rx), path);
    let c = read(&path);
    about(c.seconds, 3.0);
    assert!(c.frames >= 85 && c.has_audio, "{} frames", c.frames);
}

#[test]
#[ignore = "records the screen"]
fn stop_while_paused() {
    let (r, path, rx) = start("paused", 0, (100, 100, 320, 240), RecordOptions::default());
    sleep(Duration::from_secs(2));
    r.pause();
    assert!(r.is_paused());
    sleep(Duration::from_secs(2));
    about(r.elapsed().as_secs_f64(), 2.0);
    r.stop();
    finished(&rx);
    about(read(&path).seconds, 2.0);
}

#[test]
#[ignore = "records the screen"]
fn odd_region_is_even() {
    let (r, path, rx) = start("odd", 0, (101, 101, 641, 361), silent());
    sleep(Duration::from_millis(500));
    r.stop();
    finished(&rx);
    assert_eq!(read(&path).size, (640, 360));
}

#[test]
#[ignore = "records the screen"]
fn no_audio_has_no_audio_track() {
    let (r, path, rx) = start("noaudio", 0, (0, 0, 320, 240), silent());
    sleep(Duration::from_millis(500));
    r.stop();
    finished(&rx);
    assert!(!read(&path).has_audio);
}

#[test]
#[ignore = "records the screen"]
fn discard_removes_file() {
    let (r, path, rx) = start("discard", 0, (0, 0, 320, 240), RecordOptions::default());
    sleep(Duration::from_millis(500));
    assert!(path.exists());
    r.discard();
    assert!(!path.exists());
    assert!(rx.try_iter().all(|e| matches!(e, RecorderEvent::AudioLost(_))));
}

#[test]
#[ignore = "records the screen"]
fn missing_microphone_records_silence() {
    let o = RecordOptions { microphone: Some("neexistuje".into()), ..silent() };
    let (r, path, rx) = start("nomic", 0, (0, 0, 320, 240), o);
    sleep(Duration::from_secs(2));
    r.stop();
    let mut lost = 0;
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            RecorderEvent::AudioLost(AudioSource::Microphone) => lost += 1,
            RecorderEvent::Finished(_) => break,
            other => panic!("{other:?}"),
        }
    }
    let c = read(&path);
    assert_eq!(lost, 1);
    assert!(c.has_audio);
    about(c.seconds, 2.0);
}

/// The video shows the chosen place in the right colours, on every monitor.
#[test]
#[ignore = "records the screen"]
fn video_matches_the_screen() {
    system::set_dpi_awareness();
    for i in 0..system::monitors().len() {
        let (w, h) = (640, 480);
        let (r, path, rx) = start(&format!("match{i}"), i, (300, 200, w, h), silent());
        sleep(Duration::from_millis(700));
        let m = system::monitors()[i].rect;
        let mut screen = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let dc = GetDC(None);
            let mem = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(mem, bmp.into());
            BitBlt(mem, 0, 0, w, h, Some(dc), m.x + 300, m.y + 200, SRCCOPY).unwrap();
            SelectObject(mem, old);
            let header = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            GetDIBits(mem, bmp, 0, h as u32, Some(screen.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, dc);
        }
        r.stop();
        finished(&rx);
        let c = read(&path);
        let sum: u64 = c.last.iter().zip(&screen).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (a, b))| a.abs_diff(*b) as u64).sum();
        let mean = sum as f64 / (w * h * 3) as f64;
        println!("monitor {i}: mean difference {mean:.2}");
        assert!(mean < 8.0, "monitor {i}: mean difference {mean:.2}");
    }
}

/// The recorded window is moved, covered and made narrower.
#[test]
#[ignore = "records the screen"]
fn window_is_followed_wherever_it_goes() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    system::set_dpi_awareness();
    let m = system::monitors()[0];
    let (x, y) = (m.rect.x + 200, m.rect.y + 200);
    unsafe {
        // 4 is a black rectangle, 6 a white one.
        let open = |ex: WINDOW_EX_STYLE, colour: u32, x: i32| {
            let w = CreateWindowExW(ex, w!("STATIC"), w!("FastScreen test"), WS_POPUP | WS_VISIBLE | WINDOW_STYLE(colour), x, y, 400, 300, None, None, None, None).unwrap();
            let _ = UpdateWindow(w);
            w
        };
        let pump = |ms: u64| {
            for _ in 0..ms / 10 {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                sleep(Duration::from_millis(10));
            }
        };
        let white = open(WS_EX_APPWINDOW, 6, x);
        pump(300);
        let path = std::env::temp_dir().join("fastscreen-test-window.mp4");
        let (tx, rx) = channel();
        let request = RecordRequest { region: Rect { x, y, w: 400, h: 300 }, monitor: m.handle, window: Some(white.0 as isize), options: silent(), hotkey: None, path: path.clone() };
        let r = Recorder::start(request, move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        pump(300);
        let black = open(WS_EX_TOPMOST, 4, x + 100);
        SetWindowPos(white, None, x + 100, y, 200, 300, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
        let _ = InvalidateRect(Some(white), None, true);
        pump(700);
        r.stop();
        finished(&rx);
        let _ = DestroyWindow(black);
        let _ = DestroyWindow(white);
        let c = read(&path);
        assert_eq!(c.size, (400, 300));
        let at = |x: usize| c.last[(150 * 400 + x) * 4];
        assert!(at(50) < 20 && at(350) < 20, "sides are {} and {}", at(50), at(350));
        assert!(at(200) > 235, "the window is {}", at(200));
    }
}

/// Presses F13, which nothing on the computer reacts to.
#[test]
#[ignore = "records the screen"]
fn clicks_and_shortcuts_are_painted_only_when_asked_for() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    system::set_dpi_awareness();
    let m = system::monitors()[0];
    let (x, y) = (m.rect.x + 200, m.rect.y + 200);
    let record = |presses: bool, window: Option<isize>| {
        let path = std::env::temp_dir().join("fastscreen-test-presses.mp4");
        let _ = std::fs::remove_file(&path);
        let (tx, rx) = channel();
        let options = RecordOptions { presses, ..silent() };
        let request = RecordRequest { region: Rect { x, y, w: 400, h: 300 }, monitor: m.handle, window, options, hotkey: None, path: path.clone() };
        let r = Recorder::start(request, move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        sleep(Duration::from_millis(300));
        let key = |flags| unsafe { keybd_event(VK_F13.0 as u8, 0, flags, 0) };
        key(KEYBD_EVENT_FLAGS(0));
        sleep(Duration::from_millis(100));
        key(KEYEVENTF_KEYUP);
        sleep(Duration::from_millis(300));
        r.stop();
        finished(&rx);
        read(&path)
    };
    unsafe {
        let white = CreateWindowExW(WS_EX_TOPMOST, w!("STATIC"), w!("FastScreen test"), WS_POPUP | WS_VISIBLE | WINDOW_STYLE(6), x, y, 400, 300, None, None, None, None).unwrap();
        let _ = UpdateWindow(white);
        sleep(Duration::from_millis(300));
        let _ = SetForegroundWindow(white);
        // Windows refuses while somebody works in another program.
        assert_eq!(GetForegroundWindow(), white, "the keyboard is in use elsewhere, try again later");
        // The label is dark and in the middle of the bottom.
        let dark = |c: &Clip| (200..290).any(|y| c.last[(y * 400 + 200) * 4] < 60);
        assert!(dark(&record(true, None)), "area");
        assert!(dark(&record(true, Some(white.0 as isize))), "window");
        assert!(!dark(&record(false, None)), "turned off");
        let _ = DestroyWindow(white);
    }
}

/// What is on the disk during a recording is what a crash would leave.
#[test]
#[ignore = "records the screen"]
fn interrupted_recording_is_kept() {
    let (r, path, rx) = start("interrupted", 0, (100, 100, 640, 480), RecordOptions::default());
    sleep(Duration::from_secs(7));
    let left = path.with_file_name("fastscreen-test-left.mp4");
    std::fs::copy(&path, &left).unwrap();
    r.stop();
    finished(&rx);
    fastscreen::mp4::finish(&left).unwrap();
    let (left, whole) = (read(&left), read(&path));
    assert!(left.has_audio && left.seconds > 5.5, "{} s left", left.seconds);
    assert!(left.frames as f64 > left.seconds * 28.0, "{} frames", left.frames);
    about(whole.seconds, 7.0);
}

/// The panel is shown before the first picture is in.
#[test]
#[ignore = "records the screen"]
fn stopped_before_it_starts_leaves_no_file() {
    system::set_dpi_awareness();
    let m = system::monitors()[0];
    let path = std::env::temp_dir().join("fastscreen-test-early.mp4");
    let region = Rect { x: m.rect.x, y: m.rect.y, w: 320, h: 240 };
    for stop in [true, false] {
        let (tx, rx) = channel();
        let request = RecordRequest { region, monitor: m.handle, window: None, options: silent(), hotkey: None, path: path.clone() };
        let r = Recorder::begin(request, move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        if stop {
            r.stop();
            assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(RecorderEvent::Cancelled)));
            assert!(!path.exists());
        } else {
            assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(RecorderEvent::Started(false))));
            assert!(r.watch().has_started());
            r.discard();
        }
    }
}
