//! Captures computer sound and the microphone.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use wasapi::{AudioCaptureClient, AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use super::system::now;
use crate::mixer::{Mixer, RATE};
use crate::recorder::{AudioSource, RecorderEvent, Res, Session};
use crate::timeline::SECOND;

/// Active microphones as (id, name).
pub fn microphones() -> Vec<(String, String)> {
    let _ = wasapi::initialize_mta();
    let list = || -> Res<Vec<(String, String)>> {
        let all = DeviceEnumerator::new()?.get_device_collection(Direction::Capture)?;
        let mut found = Vec::new();
        for i in 0..all.get_nbr_devices()? {
            let d = all.get_device_at_index(i)?;
            found.push((d.get_id()?, d.get_friendlyname()?));
        }
        Ok(found)
    };
    list().unwrap_or_default()
}

struct Stream {
    client: AudioClient,
    capture: AudioCaptureClient,
    device: String,
}

fn find(id: Option<&str>) -> Res<Device> {
    let devices = DeviceEnumerator::new()?;
    Ok(match id {
        Some(id) => devices.get_device(id)?,
        None => devices.get_default_device(Direction::Render)?,
    })
}

fn open(id: Option<&str>) -> Res<Stream> {
    let device = find(id)?;
    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
    let mode = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: SECOND / 2 };
    // Capturing from a playback device records what it plays.
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;
    Ok(Stream { client, capture, device: device.get_id()? })
}

/// Reads until the session stops. A lost device is reported once and looked for again.
pub fn capture(session: &Session, mixer: &Mutex<Mixer>, slot: usize, kind: AudioSource, id: Option<String>) {
    let _ = wasapi::initialize_mta();
    let mut reported = false;
    while session.listening() {
        let result = open(id.as_deref()).and_then(|s| {
            let r = read(session, mixer, slot, &s, id.is_none());
            let _ = s.client.stop_stream();
            r
        });
        if result.is_err() && session.listening() {
            if !reported {
                reported = true;
                session.emit(RecorderEvent::AudioLost(kind));
            }
            sleep(Duration::from_millis(500));
        }
    }
}

/// Returns `Ok` when the session stops or Windows switches to another output.
fn read(session: &Session, mixer: &Mutex<Mixer>, slot: usize, stream: &Stream, follow_default: bool) -> Res<()> {
    let mut checked = Instant::now();
    while session.listening() {
        while stream.capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            let mut bytes = VecDeque::new();
            let info = stream.capture.read_from_device_to_deque(&mut bytes)?;
            let frames = bytes.len() as i64 / 8;
            let at = if info.flags.timestamp_error || info.timestamp == 0 { now() - frames * SECOND / RATE } else { info.timestamp as i64 };
            let position = session.timeline.lock().unwrap().media_time(at);
            if let Some(position) = position.filter(|_| !info.flags.silent) {
                let samples: Vec<f32> = bytes.make_contiguous().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                mixer.lock().unwrap().push(slot, position, &samples);
            }
        }
        if follow_default && checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            if find(None)?.get_id()? != stream.device {
                return Ok(());
            }
        }
        sleep(Duration::from_millis(5));
    }
    Ok(())
}
