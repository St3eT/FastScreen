//! Captures computer sound and the microphone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::sleep;
use std::time::Duration;

use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_media::{CMAudioFormatDescriptionGetStreamBasicDescription, CMSampleBuffer};
use objc2_foundation::NSString;
use objc2_screen_capture_kit::{SCStreamConfiguration, SCStreamOutputType};

use super::capture::{Receiver, Stream};
use super::system::now;
use crate::mixer::{Mixer, RATE};
use crate::recorder::{AudioSource, RecorderEvent, Res, Session};
use crate::timeline::SECOND;

/// Connected microphones as (id, name).
pub fn microphones() -> Vec<(String, String)> {
    unsafe {
        let Some(kind) = AVMediaTypeAudio else { return Vec::new() };
        #[allow(deprecated)] // The replacement needs a list of every kind of microphone.
        let all = AVCaptureDevice::devicesWithMediaType(kind);
        all.iter().map(|d| (d.uniqueID().to_string(), d.localizedName().to_string())).collect()
    }
}

#[derive(Clone, Copy)]
struct Format {
    rate: f64,
    channels: usize,
    float: bool,
    /// Channels one after another, instead of alternating.
    apart: bool,
    bytes: usize,
}

/// Turns sound of any format into 48 kHz stereo.
fn stereo(data: &[u8], f: Format) -> Vec<f32> {
    let frames = data.len() / (f.bytes * f.channels).max(1);
    let sample = |frame: usize, channel: usize| {
        let at = if f.apart { channel * frames + frame } else { frame * f.channels + channel } * f.bytes;
        let b = &data[at..at + f.bytes];
        match (f.float, b) {
            (true, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
            (false, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32768.0,
            (false, &[a, b, c, d]) => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }
    };
    let right = 1.min(f.channels.saturating_sub(1));
    let step = f.rate / RATE as f64;
    let count = (frames as f64 / step).round() as usize;
    let mut out = Vec::with_capacity(count * 2);
    for i in 0..count {
        let at = i as f64 * step;
        let (a, part) = ((at as usize).min(frames - 1), at.fract() as f32);
        let b = (a + 1).min(frames - 1);
        for channel in [0, right] {
            out.push(sample(a, channel) * (1.0 - part) + sample(b, channel) * part);
        }
    }
    out
}

struct Sound {
    samples: Mutex<mpsc::Sender<(i64, Vec<f32>)>>,
    lost: Arc<AtomicBool>,
}

fn read(buffer: &CMSampleBuffer) -> Option<Vec<f32>> {
    const FLOAT: u32 = 1;
    const APART: u32 = 1 << 5;
    unsafe {
        let description = buffer.format_description()?;
        let f = CMAudioFormatDescriptionGetStreamBasicDescription(&description).as_ref()?;
        let block = buffer.data_buffer()?;
        let mut data = vec![0u8; block.data_length()];
        let to = std::ptr::NonNull::new(data.as_mut_ptr().cast())?;
        if data.is_empty() || block.copy_data_bytes(0, data.len(), to) != 0 {
            return None;
        }
        let format = Format {
            rate: f.mSampleRate,
            channels: f.mChannelsPerFrame as usize,
            float: f.mFormatFlags & FLOAT != 0,
            apart: f.mFormatFlags & APART != 0,
            bytes: f.mBitsPerChannel as usize / 8,
        };
        (format.rate > 0.0 && format.channels > 0 && format.bytes > 0).then(|| stereo(&data, format))
    }
}

impl Receiver for Sound {
    fn sample(&self, buffer: &CMSampleBuffer) {
        if let Some(samples) = read(buffer) {
            let at = now() - samples.len() as i64 / 2 * SECOND / RATE;
            let _ = self.samples.lock().unwrap().send((at, samples));
        }
    }

    fn ended(&self, _: String) {
        self.lost.store(true, Ordering::SeqCst);
    }
}

fn open(kind: AudioSource, id: Option<&str>, samples: mpsc::Sender<(i64, Vec<f32>)>, lost: Arc<AtomicBool>) -> Res<Stream> {
    unsafe {
        let s = SCStreamConfiguration::new();
        // A stream always has a picture too, so it is as small as possible.
        s.setWidth(2);
        s.setHeight(2);
        let output = match kind {
            AudioSource::System => {
                s.setCapturesAudio(true);
                s.setSampleRate(RATE as isize);
                s.setChannelCount(2);
                SCStreamOutputType::Audio
            }
            AudioSource::Microphone => {
                s.setCaptureMicrophone(true);
                s.setMicrophoneCaptureDeviceID(id.map(NSString::from_str).as_deref());
                SCStreamOutputType::Microphone
            }
        };
        Stream::start(None, &s, output, Box::new(Sound { samples: Mutex::new(samples), lost }))
    }
}

/// Reads until the session stops. A lost device is reported once and looked for again.
pub fn capture(session: &Session, mixer: &Mutex<Mixer>, slot: usize, kind: AudioSource, id: Option<String>) {
    let mut reported = false;
    while session.listening() {
        let (tx, rx) = mpsc::channel();
        let lost = Arc::new(AtomicBool::new(false));
        let stream = open(kind, id.as_deref(), tx, lost.clone());
        while stream.is_ok() && session.listening() && !lost.load(Ordering::SeqCst) {
            let Ok((at, samples)) = rx.recv_timeout(Duration::from_millis(50)) else { continue };
            let position = session.timeline.lock().unwrap().media_time(at);
            if let Some(position) = position {
                mixer.lock().unwrap().push(slot, position, &samples);
            }
        }
        if session.listening() {
            if !reported {
                reported = true;
                session.emit(RecorderEvent::AudioLost(kind));
            }
            sleep(Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_becomes_48_khz_stereo() {
        let floats = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let f = Format { rate: 48_000.0, channels: 2, float: true, apart: true, bytes: 4 };
        assert_eq!(stereo(&floats(&[0.1, 0.2, 0.5, 0.6]), f), [0.1, 0.5, 0.2, 0.6]);
        assert_eq!(stereo(&floats(&[0.1, 0.2, 0.5, 0.6]), Format { apart: false, ..f }), [0.1, 0.2, 0.5, 0.6]);
        let mono = Format { rate: 24_000.0, channels: 1, float: false, apart: false, bytes: 2 };
        let shorts: Vec<u8> = [0i16, 16384].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(stereo(&shorts, mono), [0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.5, 0.5]);
    }
}
