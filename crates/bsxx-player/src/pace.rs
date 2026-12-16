//! The 60 frames per second cap.

use std::time::{Duration, Instant};

/// One frame at 60 per second.
pub const PERIOD: Duration = Duration::from_nanos(16_666_667);
/// A frame may come this much before its time, so a display of exactly
/// 60 Hz whose vblanks jitter does not lose every other frame.
const SLACK: Duration = Duration::from_micros(1500);

/// Decides when the next frame may be presented. Deadlines advance by one
/// period each, so a faster display averages 60 and does not drift.
pub struct Pacer {
    next: Instant,
}

impl Pacer {
    pub fn new(now: Instant) -> Pacer {
        Pacer { next: now }
    }

    /// True when a frame may be presented at `now`.
    pub fn ready(&self, now: Instant) -> bool {
        now + SLACK >= self.next
    }

    /// The time the next frame is due.
    pub fn due(&self) -> Instant {
        self.next
    }

    /// A frame was presented at `now`.
    pub fn presented(&mut self, now: Instant) {
        self.next += PERIOD;
        // After a stall, do not rush to catch up.
        if self.next + PERIOD < now {
            self.next = now + PERIOD;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presents on every vblank of a `hz` display the pacer allows, for
    /// `secs` seconds; returns the frame count.
    fn frames(hz: f64, secs: f64) -> u32 {
        let t0 = Instant::now();
        let mut p = Pacer::new(t0);
        let mut n = 0;
        let mut k = 0.0;
        while k / hz < secs {
            let now = t0 + Duration::from_secs_f64(k / hz);
            if p.ready(now) {
                p.presented(now);
                n += 1;
            }
            k += 1.0;
        }
        n
    }

    #[test]
    fn a_fast_display_is_capped_at_60() {
        for hz in [75.0, 120.0, 144.0, 240.0] {
            let n = frames(hz, 10.0);
            assert!((590..=610).contains(&n), "{hz} Hz gave {n}");
        }
    }

    #[test]
    fn a_60_hz_display_loses_no_frame() {
        let n = frames(60.0, 10.0);
        assert!((599..=601).contains(&n), "{n}");
    }

    #[test]
    fn a_slow_display_is_not_held_back() {
        let n = frames(30.0, 10.0);
        assert!((299..=301).contains(&n), "{n}");
    }

    #[test]
    fn a_stall_does_not_cause_a_burst() {
        let t0 = Instant::now();
        let mut p = Pacer::new(t0);
        let late = t0 + Duration::from_secs(2);
        assert!(p.ready(late));
        p.presented(late);
        assert!(!p.ready(late + Duration::from_millis(5)));
    }
}
