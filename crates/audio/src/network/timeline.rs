//! Where the frames of a network stream sit on the media clock
//! (ADR-0323).
//!
//! The sound of a live server comes with no time, and reaches this
//! computer sooner or later after it was sent. The [`Timeline`] counts
//! its frames, which are all there in order, and gives them a capture
//! time from a line: position 0 plus the frames at the stream's rate.
//! The line goes through what came the soonest, since a network only ever
//! adds delay:
//!
//! - a piece earlier than the line moves it back at once;
//! - when none came near the line for two seconds, the line moves later
//!   by what the soonest of them was late: the sender's clock runs slower
//!   than this one;
//! - a piece 200 ms late or more is a sender that stopped for a while:
//!   the line goes through it.
//!
//! Capture times are [`MARGIN_NS`] later than the line, so a piece has
//! that long, and the engine's own latency, to arrive. The engine's drift
//! correction then follows the line as it follows any device's clock.

/// How long the soonest piece is looked for before the line follows it.
const WINDOW_NS: i64 = 2_000_000_000;

/// A piece this late is not late: the sender stopped and went on.
const JUMP_NS: i64 = 200_000_000;

/// How much later than it arrives, at the soonest, a frame is mixed.
pub const MARGIN_NS: i64 = 20_000_000;

/// More sound than this ahead of time within one window is a file read
/// as fast as it goes, not a live sound. A server may still send what it
/// kept of the last seconds first.
const NOT_LIVE_NS: i64 = 10_000_000_000;

/// Where a piece goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Device position of its first frame.
    pub position: u64,
    /// Capture time of its first frame on the media clock.
    pub capture_ns: i64,
}

/// The timeline of one stream.
#[derive(Debug, Clone)]
pub struct Timeline {
    rate: u32,
    started: bool,
    /// Device position of the next frame.
    position: u64,
    /// Media time of position 0.
    base_ns: i64,
    /// When the window began, and what its soonest piece was late.
    window: (i64, i64),
    /// Since when, and how much sound came ahead of time.
    ahead: (i64, i64),
}

impl Timeline {
    /// The timeline of a stream at `rate`.
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            started: false,
            position: 0,
            base_ns: 0,
            window: (0, i64::MAX),
            ahead: (0, 0),
        }
    }

    fn length_ns(&self, frames: u64) -> i64 {
        let ns = u128::from(frames) * 1_000_000_000 / u128::from(self.rate);
        i64::try_from(ns).unwrap_or(i64::MAX)
    }

    /// The place of the next `frames` frames, which arrived at `now_ns`;
    /// `None` when the sound is not live: it comes much faster than it
    /// plays.
    pub fn place(&mut self, frames: u32, now_ns: i64) -> Option<Place> {
        let position = self.position;
        let end = position + u64::from(frames);
        // How much later than the line its last frame arrived.
        let late = now_ns - self.base_ns.saturating_add(self.length_ns(end));
        if !self.started || late > JUMP_NS {
            self.base_ns = self.base_ns.saturating_add(late);
            self.window = (now_ns, i64::MAX);
            if !self.started {
                self.started = true;
                self.ahead = (now_ns, 0);
            }
        } else if late < 0 {
            self.base_ns = self.base_ns.saturating_add(late);
            self.window = (now_ns, i64::MAX);
            if now_ns - self.ahead.0 >= WINDOW_NS {
                self.ahead = (now_ns, 0);
            }
            self.ahead.1 = self.ahead.1.saturating_sub(late);
            if self.ahead.1 > NOT_LIVE_NS {
                return None;
            }
        } else {
            self.window.1 = self.window.1.min(late);
            if now_ns - self.window.0 >= WINDOW_NS {
                self.base_ns = self.base_ns.saturating_add(self.window.1);
                self.window = (now_ns, i64::MAX);
            }
        }
        self.position = end;
        Some(Place {
            position,
            capture_ns: self.base_ns + self.length_ns(position) + MARGIN_NS,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;

    /// 5 ms pieces at 48 kHz.
    fn place(line: &mut Timeline, now_ns: i64) -> Place {
        line.place(240, now_ns).expect("a live sound")
    }

    #[test]
    fn pieces_follow_each_other_whatever_their_jitter() {
        let mut line = Timeline::new(48_000);
        let first = place(&mut line, 5 * MS);
        assert_eq!((first.position, first.capture_ns), (0, 20 * MS));
        // Up to 15 ms late, then the soonest one 2 ms before the line.
        for (at, late) in [(1_u32, 15), (2, 3), (3, 0), (4, 12)] {
            let place = place(&mut line, (5 + 5 * i64::from(at) + late) * MS);
            assert_eq!(place.position, u64::from(at) * 240);
            assert_eq!(place.capture_ns, (20 + 5 * i64::from(at)) * MS);
        }
        assert_eq!(place(&mut line, 28 * MS).capture_ns, 43 * MS);
    }

    #[test]
    fn a_sender_that_paused_goes_on_from_there() {
        let mut line = Timeline::new(48_000);
        for at in 1..=10 {
            place(&mut line, 5 * MS * at);
        }
        let later = place(&mut line, 1_055 * MS);
        assert_eq!(later.position, 2_400);
        assert_eq!(later.capture_ns, 1_070 * MS);
    }

    #[test]
    fn a_slow_sender_is_followed_within_a_window() {
        let mut line = Timeline::new(48_000);
        // 200 ppm slow: 5.001 ms per piece, for 20 s.
        let mut last = 0;
        for at in 1..=4_000_i64 {
            let now = at * 5_001_000;
            let placed = place(&mut line, now);
            assert!(placed.capture_ns > last, "time goes on");
            last = placed.capture_ns;
            let late = now - 5 * MS - (placed.capture_ns - MARGIN_NS);
            assert!((0..=1_000_000).contains(&late), "{late} ns at {at}");
        }
    }

    #[test]
    fn a_burst_is_brought_to_the_present_and_a_file_is_no_live_sound() {
        // What a server kept of the last two seconds, then live.
        let mut line = Timeline::new(48_000);
        for _ in 0..400 {
            place(&mut line, 5 * MS);
        }
        let present = place(&mut line, 10 * MS);
        assert_eq!(present.capture_ns, 25 * MS);
        // A sender 0.1 % fast for five hours is live all the same.
        for at in 1..=3_600_000_i64 {
            place(&mut line, 10 * MS + at * 4_995_000);
        }
        // A file of a minute, as fast as the network brings it.
        let mut line = Timeline::new(48_000);
        assert!((0..12_000_i64).any(|at| line.place(240, at * MS / 20).is_none()));
    }
}
