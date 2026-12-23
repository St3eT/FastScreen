//! Pictures and recordings of the real screen on Linux and Mac. Run with:
//! cargo test --test screen -- --ignored --test-threads=1

#![cfg(not(windows))]

use std::fs;
use std::process::Command;
use std::sync::mpsc::channel;
use std::thread::sleep;
use std::time::Duration;

use fastscreen::geometry::Rect;
use fastscreen::platform::system;
use fastscreen::recorder::{RecordRequest, Recorder, RecorderEvent};
use fastscreen::settings::RecordOptions;

#[test]
#[ignore]
fn picture_covers_the_monitor() {
    let p = system::grab().unwrap();
    let m = system::active_monitor();
    println!("{m:?}, {} × {}", p.w, p.h);
    assert!(p.w >= m.rect.w && p.h >= m.rect.h);
    assert_eq!(p.bgra.len(), (p.w * p.h * 4) as usize);
}

#[test]
#[ignore]
fn recording_has_the_right_size_length_and_sound() {
    let m = system::active_monitor();
    let path = std::env::temp_dir().join("fastscreen test.mp4");
    let region = Rect { x: m.rect.x + 40, y: m.rect.y + 60, w: 641, h: 360 };
    let options = RecordOptions { system_audio: true, ..Default::default() };
    let (tx, rx) = channel();
    let r = Recorder::start(RecordRequest { region, monitor: m.handle, window: None, options, hotkey: None, path: path.clone() }, move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    sleep(Duration::from_secs(2));
    r.pause();
    sleep(Duration::from_secs(1));
    r.resume();
    sleep(Duration::from_secs(1));
    r.stop();
    let events: Vec<_> = rx.iter().take_while(|e| !matches!(e, RecorderEvent::Finished(_))).collect();
    assert!(events.is_empty(), "{events:?}");
    assert!(fs::metadata(&path).unwrap().len() > 1000);

    let out = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_name,width,height,duration", "-of", "csv=p=0"]).arg(&path).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    println!("{text}");
    let streams: Vec<Vec<&str>> = text.lines().map(|l| l.split(',').collect()).collect();
    let video = streams.iter().find(|s| s[0] == "h264").expect("video");
    assert_eq!(&video[1..3], ["640", "360"]);
    let sound = streams.iter().find(|s| s[0] == "aac").expect("sound");
    for s in [video, sound] {
        let seconds: f64 = s.last().unwrap().parse().unwrap();
        assert!((2.7..3.4).contains(&seconds), "{s:?}");
    }
}
