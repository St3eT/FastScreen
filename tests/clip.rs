//! Trimming and GIF of a video made here, without the screen.

#![cfg(windows)]

use std::path::{Path, PathBuf};

use fastscreen::clip::{Finder, Progress};
use fastscreen::gif;
use fastscreen::platform::clip::{Reader, cut};
use fastscreen::platform::encoder::load;
use fastscreen::timeline::SECOND;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{GUID, HSTRING};

const FPS: i64 = 30;
const FRAME: i64 = SECOND / FPS;

unsafe fn sample(data: &[u8], at: i64, length: i64) -> IMFSample {
    unsafe {
        let b = MFCreateMemoryBuffer(data.len() as u32).unwrap();
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None).unwrap();
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        b.Unlock().unwrap();
        b.SetCurrentLength(data.len() as u32).unwrap();
        let s = MFCreateSample().unwrap();
        s.AddBuffer(&b).unwrap();
        s.SetSampleTime(at).unwrap();
        s.SetSampleDuration(length).unwrap();
        s
    }
}

/// Grey of the picture number `i`.
fn grey(i: i64) -> i64 {
    20 + i * 2
}

/// Three seconds, each picture lighter than the one before, with or without sound.
fn video(name: &str, size: (u32, u32), sound: bool) -> PathBuf {
    uneven(name, size, 3 * FPS, if sound { 3 * FPS } else { 0 })
}

/// The same with chosen lengths of the picture and of the sound, in pictures.
fn uneven(name: &str, (w, h): (u32, u32), pictures: i64, sounds: i64) -> PathBuf {
    load();
    let path = std::env::temp_dir().join(format!("fastscreen-clip-{name}-{}.mp4", std::process::id()));
    unsafe {
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_path()), None, None).unwrap();
        let picture = |subtype: &GUID| {
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, subtype).unwrap();
            t.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(w) << 32 | u64::from(h)).unwrap();
            t.SetUINT64(&MF_MT_FRAME_RATE, (FPS as u64) << 32 | 1).unwrap();
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1).unwrap();
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
            t
        };
        let out = picture(&MFVideoFormat_H264);
        out.SetUINT32(&MF_MT_AVG_BITRATE, 4_000_000).unwrap();
        let v = writer.AddStream(&out).unwrap();
        let input = picture(&MFVideoFormat_RGB32);
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4).unwrap();
        writer.SetInputMediaType(v, &input, None).unwrap();
        let audio = |subtype: &GUID, bytes: u32| {
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, subtype).unwrap();
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000).unwrap();
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).unwrap();
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).unwrap();
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes).unwrap();
            t
        };
        let a = (sounds > 0).then(|| {
            let a = writer.AddStream(&audio(&MFAudioFormat_AAC, 16_000)).unwrap();
            let pcm = audio(&MFAudioFormat_PCM, 192_000);
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).unwrap();
            writer.SetInputMediaType(a, &pcm, None).unwrap();
            a
        });
        writer.BeginWriting().unwrap();
        for i in 0..pictures.max(sounds) {
            if i == pictures {
                writer.NotifyEndOfSegment(v).unwrap();
            }
            if let Some(a) = a.filter(|_| i == sounds) {
                writer.NotifyEndOfSegment(a).unwrap();
            }
            let g = grey(i % 90) as u8;
            let mut data = [g, g, g, 255].repeat((w * h) as usize);
            // The top left corner is black, to notice a picture turned over.
            for y in 0..h as usize / 4 {
                data[y * w as usize * 4..][..w as usize].fill(0);
            }
            if i < pictures {
                writer.WriteSample(v, &sample(&data, i * FRAME, FRAME)).unwrap();
            }
            if let Some(a) = a.filter(|_| i < sounds) {
                // Silence in the first half, a tone in the second.
                let pcm: Vec<u8> = (0..1600)
                    .flat_map(|n| {
                        let on = i >= 45;
                        let s = if on { ((n as f32 / 1600.0 * 20.0 * std::f32::consts::TAU).sin() * 10000.0) as i16 } else { 0 };
                        [s.to_le_bytes(), s.to_le_bytes()].concat()
                    })
                    .collect();
                writer.WriteSample(a, &sample(&pcm, i * FRAME, FRAME)).unwrap();
            }
        }
        writer.Finalize().unwrap();
    }
    path
}

/// Greys of the bottom right corner and of the top left one, for every picture, and the length.
fn greys(path: &Path) -> (Vec<(i64, i64)>, i64) {
    let mut r = Reader::open(path).unwrap();
    let mut out = vec![];
    while let Some(s) = r.read().unwrap() {
        let i = s.image().unwrap();
        out.push((i64::from(i.bgra[i.bgra.len() - 4]), i64::from(i.bgra[0])));
    }
    (out, r.length())
}

fn close(a: i64, b: i64, by: i64, what: &str) {
    assert!((a - b).abs() <= by, "{what}: {a} instead of {b}");
}

#[test]
fn cut_keeps_exactly_the_chosen_pictures() {
    let exact = (31 * FRAME, 70 * FRAME);
    // Rounded to either side.
    let (early, late) = ((exact.0 - 40, exact.1 + 40), (exact.0 + 40, exact.1 - 40));
    for (name, size, sound, part) in [
        ("small", (322, 182), true, early),
        ("full", (1920, 1080), true, exact),
        ("silent", (320, 180), false, late),
        ("silent2", (320, 180), false, early),
    ] {
        let path = video(name, size, sound);
        let out = path.with_extension("cut.mp4");
        let progress = Progress::default();
        cut(&path, &out, part, &progress).unwrap();
        let (pictures, length) = greys(&out);
        assert_eq!(pictures.len(), 39, "{name}");
        close(length, 39 * FRAME, 2 * FRAME, name);
        close(pictures[0].0, grey(31), 4, name);
        close(pictures.last().unwrap().0, grey(69), 4, name);
        assert!(pictures[0].1 < 25, "{name}: the black corner is at the top left, {}", pictures[0].1);
        assert!(progress.part() > 0.9);
        assert_eq!(Reader::open(&out).unwrap().size(), size);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&out).unwrap();
    }
}

#[test]
fn sound_stays_with_the_picture() {
    let path = video("sound", (320, 180), true);
    let out = path.with_extension("cut.mp4");
    // The tone starts at picture 45, which is half a second after the cut.
    cut(&path, &out, (30 * FRAME, 90 * FRAME), &Progress::default()).unwrap();
    let loud = unsafe {
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(out.as_path()), None).unwrap();
        let a = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        let t = MFCreateMediaType().unwrap();
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
        r.SetCurrentMediaType(a, None, &t).unwrap();
        loop {
            let (mut at, mut flags, mut s) = (0, 0, None);
            r.ReadSample(a, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s)).unwrap();
            assert_eq!(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32, 0, "no tone");
            let b = s.unwrap().ConvertToContiguousBuffer().unwrap();
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n)).unwrap();
            let pcm = std::slice::from_raw_parts(p.cast::<i16>(), n as usize / 2);
            if let Some(i) = pcm.iter().position(|v| v.abs() > 3000) {
                break at + i as i64 / 2 * SECOND / 48000;
            }
        }
    };
    close(loud, SECOND / 2, SECOND / 25, "tone");
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&out).unwrap();
}

#[test]
fn finder_shows_the_right_picture_in_any_order() {
    let path = video("finder", (320, 180), false);
    let mut f = Finder::new(Reader::open(&path).unwrap());
    for i in [0, 1, 2, 60, 61, 10, 89, 0, 45] {
        let (_, shot) = f.at(i * FRAME + FRAME / 2).unwrap();
        let shot = shot.unwrap();
        close(shot.at(), i * FRAME, FRAME / 4, "time");
        let image = shot.image().unwrap();
        close(i64::from(image.bgra[image.bgra.len() - 4]), grey(i), 4, "picture");
    }
    assert!(!f.at(45 * FRAME + FRAME / 2 + 10).unwrap().0, "the same picture is not new");
    drop(f);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn stopped_or_broken_work_is_an_error() {
    let path = video("stop", (320, 180), false);
    let out = path.with_extension("cut.mp4");
    let p = Progress::default();
    p.stop();
    assert!(cut(&path, &out, (0, 90 * FRAME), &p).is_err());
    assert!(gif::write(&path, &out, (0, 90 * FRAME), &p).is_err());
    std::fs::write(&path, b"not a video").unwrap();
    assert!(Reader::open(&path).is_err());
    let _ = std::fs::remove_file(&out);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn gif_has_the_chosen_length() {
    let path = video("gif", (1200, 300), false);
    let out = path.with_extension("gif");
    gif::write(&path, &out, (SECOND, 2 * SECOND), &Progress::default()).unwrap();
    let mut d = ::gif::DecodeOptions::new().read_info(std::fs::File::open(&out).unwrap()).unwrap();
    assert_eq!((d.width(), d.height()), (800, 200));
    let (mut hundredths, mut frames) = (0, 0);
    while let Some(f) = d.read_next_frame().unwrap() {
        hundredths += u32::from(f.delay);
        frames += 1;
    }
    assert_eq!(hundredths, 104);
    assert!(frames > 3, "{frames}");
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&out).unwrap();
}

/// A video in place of a camera, because the computer may have none.
#[test]
fn camera_pictures_are_the_right_way_up() {
    use fastscreen::platform::camera::{Camera, cameras};
    let path = video("camera", (640, 480), false);
    let id = path.to_string_lossy().into_owned();
    // No other test here reads the environment.
    unsafe { std::env::set_var("FASTSCREEN_CAMERA", &id) };
    assert!(cameras().iter().any(|(i, _)| *i == id));
    let mut camera = Camera::open(&id).unwrap();
    for i in 0..90 {
        let image = camera.read().unwrap();
        assert_eq!((image.w, image.h), (640, 480));
        close(i64::from(image.bgra[image.bgra.len() - 4]), grey(i), 4, "picture");
        assert!(image.bgra[0] < 25);
    }
    assert!(camera.read().is_err(), "the end is an error");
    assert!(Camera::open("not connected").is_err());
    drop(camera);
    std::fs::remove_file(&path).unwrap();
}

/// The writer waits for the stream that is behind, so it must know when one ended.
#[test]
fn sound_and_picture_may_have_different_lengths() {
    for (name, pictures, sounds) in [("long-sound", 2 * FPS, 14 * FPS), ("long-picture", 14 * FPS, 2 * FPS)] {
        let path = uneven(name, (320, 180), pictures, sounds);
        let out = path.with_extension("out.mp4");
        let (tx, rx) = std::sync::mpsc::channel();
        let (from, to) = (path.clone(), out.clone());
        std::thread::spawn(move || {
            let _ = tx.send(cut(&from, &to, (0, 14 * FPS * FRAME), &Progress::default()).map_err(|e| e.to_string()));
        });
        let done = rx.recv_timeout(std::time::Duration::from_secs(20));
        done.unwrap_or_else(|_| panic!("{name} never ends")).unwrap();
        assert_eq!(greys(&out).0.len() as i64, pictures, "{name}");
        if name == "long-sound" {
            // Nothing to see in this part.
            assert!(cut(&path, &out, (5 * FPS * FRAME, 9 * FPS * FRAME), &Progress::default()).is_err());
        }
        std::fs::remove_file(&path).unwrap();
        let _ = std::fs::remove_file(&out);
    }
}
