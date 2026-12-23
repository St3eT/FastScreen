//! Captures computer sound and the microphone, with the tools of PulseAudio.
//! PipeWire understands them too.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use super::system::now;
use crate::mixer::{Mixer, RATE};
use crate::recorder::{AudioSource, RecorderEvent, Res, Session};
use crate::timeline::SECOND;

/// Hundredths of a second read at once.
const BLOCK: usize = RATE as usize / 50 * 2 * 4;

/// Connected microphones as (id, name).
pub fn microphones() -> Vec<(String, String)> {
    let out = Command::new("pactl").args(["-f", "json", "list", "sources"]).stderr(Stdio::null()).output();
    out.map(|o| parse(&o.stdout)).unwrap_or_default()
}

fn parse(json: &[u8]) -> Vec<(String, String)> {
    let all: Vec<serde_json::Value> = serde_json::from_slice(json).unwrap_or_default();
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().map(str::to_owned);
    let real = all.iter().filter_map(|s| Some((text(s, "name")?, text(s, "description")?)));
    // Monitors repeat what the computer plays.
    real.filter(|(id, _)| !id.ends_with(".monitor")).collect()
}

struct Stream(Child);

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn open(id: Option<&str>) -> Res<Stream> {
    let device = format!("--device={}", id.unwrap_or("@DEFAULT_MONITOR@"));
    let mut c = Command::new("parec");
    c.args(["--raw", "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=20", "--client-name=FastScreen"]).arg(device);
    Ok(Stream(c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?))
}

/// Reads until the session stops. A lost device is reported once and looked for again.
pub fn capture(session: &Session, mixer: &Mutex<Mixer>, slot: usize, kind: AudioSource, id: Option<String>) {
    let mut reported = false;
    while session.listening() {
        let result = open(id.as_deref()).and_then(|mut s| read(session, mixer, slot, &mut s));
        if result.is_err() && session.listening() {
            if !reported {
                reported = true;
                session.emit(RecorderEvent::AudioLost(kind));
            }
            sleep(Duration::from_millis(500));
        }
    }
}

fn read(session: &Session, mixer: &Mutex<Mixer>, slot: usize, stream: &mut Stream) -> Res<()> {
    let mut out = stream.0.stdout.take().ok_or("no output")?;
    let mut bytes = [0u8; BLOCK];
    while session.listening() {
        out.read_exact(&mut bytes)?;
        let samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let at = now() - samples.len() as i64 / 2 * SECOND / RATE;
        let position = session.timeline.lock().unwrap().media_time(at);
        if let Some(position) = position {
            mixer.lock().unwrap().push(slot, position, &samples);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_computer_plays_is_not_a_microphone() {
        let json = br#"[{"name":"alsa_output.pci.monitor","description":"Monitor of Speakers"},{"name":"alsa_input.usb","description":"USB Mic"}]"#;
        assert_eq!(parse(json), [("alsa_input.usb".to_owned(), "USB Mic".to_owned())]);
        assert!(parse(b"").is_empty());
    }
}
