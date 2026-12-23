//! Mixes timestamped 48 kHz stereo blocks into one continuous track.

use std::collections::VecDeque;

use crate::timeline::SECOND;

pub const RATE: i64 = 48_000;
/// Blocks closer than this to where the previous one ended simply continue it.
const JITTER: i64 = RATE / 100;

pub struct Mixer {
    /// Interleaved samples not given out yet, starting at frame `done`.
    pending: VecDeque<f32>,
    done: i64,
    /// Frame where each source's next block is expected.
    next: Vec<Option<i64>>,
}

impl Mixer {
    pub fn new(sources: usize) -> Self {
        Self { pending: VecDeque::new(), done: 0, next: vec![None; sources] }
    }

    /// Adds a block captured at media time `at`.
    pub fn push(&mut self, source: usize, at: i64, stereo: &[f32]) {
        let mut frame = at * RATE / SECOND;
        if let Some(next) = self.next[source]
            && (frame - next).abs() < JITTER
        {
            frame = next;
        }
        self.next[source] = Some(frame + stereo.len() as i64 / 2);

        let skip = ((self.done - frame).max(0) * 2) as usize;
        let Some(fresh) = stereo.get(skip..) else { return };
        let from = ((frame - self.done).max(0) * 2) as usize;
        if self.pending.len() < from + fresh.len() {
            self.pending.resize(from + fresh.len(), 0.0);
        }
        for (out, v) in self.pending.range_mut(from..).zip(fresh) {
            *out += v;
        }
    }

    /// Everything up to media time `until` that was not given out yet.
    pub fn drain(&mut self, until: i64) -> Vec<i16> {
        let frames = (until * RATE / SECOND - self.done).max(0);
        self.done += frames;
        let samples = frames as usize * 2;
        if self.pending.len() < samples {
            self.pending.resize(samples, 0.0);
        }
        self.pending.drain(..samples).map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 10_000_000;
    const MS: i64 = S / 1000;

    fn tone(v: f32, ms: i64) -> Vec<f32> {
        vec![v; (ms * 48 * 2) as usize]
    }

    /// Left sample at `ms`.
    fn at(pcm: &[i16], ms: i64) -> i16 {
        pcm[(ms * 48 * 2) as usize]
    }

    #[test]
    fn silence_is_filled_in_and_given_out_once() {
        let mut m = Mixer::new(1);
        assert_eq!(m.drain(S), vec![0i16; 96_000]);
        assert!(m.drain(S).is_empty());
    }

    #[test]
    fn sources_add_up_without_overflow() {
        let mut m = Mixer::new(2);
        m.push(0, 0, &tone(0.25, 10));
        m.push(1, 0, &tone(0.5, 10));
        m.push(0, 10 * MS, &tone(0.8, 10));
        m.push(1, 10 * MS, &tone(0.8, 10));
        let pcm = m.drain(20 * MS);
        assert_eq!((at(&pcm, 5), at(&pcm, 15)), ((0.75f32 * 32767.0) as i16, i16::MAX));
    }

    #[test]
    fn small_jitter_joins_and_a_real_gap_stays() {
        let mut m = Mixer::new(1);
        m.push(0, 0, &tone(0.5, 10));
        m.push(0, 15 * MS, &tone(0.5, 10)); // 5 ms late: continues at 10 ms
        m.push(0, 70 * MS, &tone(0.5, 10)); // 50 ms gap: placed by its time
        let pcm = m.drain(100 * MS);
        assert!((0..20).all(|ms| at(&pcm, ms) > 0));
        assert!((20..70).all(|ms| at(&pcm, ms) == 0));
        assert!((70..80).all(|ms| at(&pcm, ms) > 0));
        assert_eq!(at(&pcm, 80), 0);
    }

    #[test]
    fn sound_older_than_what_was_given_out_is_cut() {
        let mut m = Mixer::new(1);
        m.drain(100 * MS);
        m.push(0, 90 * MS, &tone(0.5, 20));
        let pcm = m.drain(120 * MS);
        assert_eq!(pcm.len(), 20 * 96);
        assert!(at(&pcm, 0) > 0 && at(&pcm, 9) > 0);
        assert_eq!(at(&pcm, 10), 0);
    }

    #[test]
    fn slow_drift_does_not_accumulate() {
        // The device delivers 480 frames every 10.01 ms for 60 s.
        let mut m = Mixer::new(1);
        for i in 0..6000i64 {
            m.push(0, i * 100_100, &tone(0.5, 10));
        }
        m.push(0, 6000 * 100_100, &tone(-0.5, 10));
        let pcm = m.drain(61 * S);
        let mark = pcm.iter().position(|v| *v < 0).unwrap() as i64 / 2 * S / 48_000;
        assert!((mark - 6000 * 100_100).abs() <= 10 * MS, "off by {} ms", (mark - 6000 * 100_100) / MS);
    }
}
