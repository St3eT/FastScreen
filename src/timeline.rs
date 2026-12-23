//! Recording time with pauses cut out. All times are in 100 ns units.

pub const SECOND: i64 = 10_000_000;

pub struct Timeline {
    start: i64,
    /// Pauses as (from, to); the last one may still be open.
    pauses: Vec<(i64, Option<i64>)>,
}

impl Timeline {
    pub fn new(start: i64) -> Self {
        Self { start, pauses: Vec::new() }
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.pauses.last(), Some((_, None)))
    }

    pub fn pause(&mut self, now: i64) {
        if !self.is_paused() {
            self.pauses.push((now, None));
        }
    }

    pub fn resume(&mut self, now: i64) {
        if let Some((_, to @ None)) = self.pauses.last_mut() {
            *to = Some(now);
        }
    }

    /// Position in the recording, or `None` before the start and inside a pause.
    pub fn media_time(&self, now: i64) -> Option<i64> {
        let mut cut = 0;
        for &(from, to) in &self.pauses {
            if now < from {
                break;
            }
            match to {
                Some(to) if now >= to => cut += to - from,
                _ => return None,
            }
        }
        (now >= self.start).then_some(now - self.start - cut)
    }

    /// Recorded length so far; stands still during a pause.
    pub fn elapsed(&self, now: i64) -> i64 {
        let cut: i64 = self.pauses.iter().map(|&(from, to)| to.unwrap_or(now) - from).sum();
        (now - self.start - cut).max(0)
    }
}

/// Decides when the next video frame is due.
pub struct FramePacer {
    fps: i64,
    last: i64,
}

impl FramePacer {
    pub fn new(fps: u32) -> Self {
        Self { fps: i64::from(fps), last: -1 }
    }

    /// Timestamp of the frame due at `media_time`, at most once per frame.
    /// After a stall the missed frames are skipped.
    pub fn due(&mut self, media_time: i64) -> Option<i64> {
        let index = media_time * self.fps / SECOND;
        if index <= self.last {
            return None;
        }
        self.last = index;
        Some(index * SECOND / self.fps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 10_000_000;

    #[test]
    fn pause_is_cut_out() {
        let mut t = Timeline::new(1000 * S);
        assert_eq!(t.media_time(1003 * S), Some(3 * S));
        t.pause(1008 * S);
        assert_eq!(t.media_time(1010 * S), None);
        assert_eq!(t.elapsed(1010 * S), 8 * S);
        t.pause(1011 * S);
        t.resume(1013 * S);
        t.resume(1014 * S);
        assert_eq!(t.media_time(1020 * S), Some(15 * S));
        assert_eq!(t.elapsed(1020 * S), 15 * S);
    }

    #[test]
    fn times_before_the_start_or_from_an_earlier_pause_have_no_place() {
        let mut t = Timeline::new(1000 * S);
        assert_eq!(t.media_time(999 * S), None);
        t.pause(1005 * S);
        t.resume(1010 * S);
        t.pause(1012 * S);
        t.resume(1020 * S);
        // Late audio packets still map to where they were captured.
        assert_eq!(t.media_time(1004 * S), Some(4 * S));
        assert_eq!(t.media_time(1007 * S), None);
        assert_eq!(t.media_time(1011 * S), Some(6 * S));
        assert_eq!(t.media_time(1021 * S), Some(8 * S));
    }

    #[test]
    fn pacer_gives_every_frame_once() {
        let mut p = FramePacer::new(30);
        let due: Vec<i64> = (0..1000).filter_map(|ms| p.due(ms * S / 1000)).collect();
        assert_eq!(due.len(), 30);
        assert_eq!((due[0], due[1], due[29]), (0, S / 30, 29 * S / 30));
    }

    #[test]
    fn pacer_skips_after_a_stall_instead_of_bursting() {
        let mut p = FramePacer::new(30);
        assert_eq!(p.due(0), Some(0));
        assert_eq!(p.due(S / 2), Some(S / 2));
        assert_eq!(p.due(S / 2 + 1), None);
    }
}
