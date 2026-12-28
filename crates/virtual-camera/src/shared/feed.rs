//! What the camera shows at each frame tick, on the media source side.
//!
//! The latest ring frame when the writer is alive and the frame has the
//! negotiated format. Otherwise the last good frame is repeated for up to
//! [`HOLD`] (a short stall, a torn read, a format change in progress),
//! and after that the Open Record picture of
//! [`placeholder`](super::placeholder). A writer that says it stopped is
//! replaced by that picture at once. The ring outlives the applications
//! that watch the camera, so a frame published before the picture was
//! shown belongs to an earlier use and is never shown (ADR-0412).
//! Kept free of Win32 calls so that it is tested with fake clocks.

use std::sync::atomic::AtomicU64;

use super::formats::MediaFormat;
use super::placeholder;
use super::ring::{ReadOutcome, RingReader};

/// How long the last good frame is repeated (100 ns units, so 2 s).
pub const HOLD: u64 = 20_000_000;

/// What [`Feed::frame`] currently holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    /// A frame read from the ring at this tick.
    Live,
    /// The last good frame, repeated.
    Held,
    /// The placeholder picture.
    Placeholder,
}

/// The frame buffer of one stream at one negotiated format.
#[derive(Debug)]
pub struct Feed {
    format: MediaFormat,
    current: Vec<u8>,
    scratch: Vec<u8>,
    /// Time of the last live frame.
    last_live: Option<u64>,
    /// Sequence number of the frame in `current`, 0 if none.
    last_seq: u64,
    /// When the placeholder was last put up: frames older than this belong
    /// to an earlier use of the camera.
    since: u64,
    /// Sequence number of a frame found too old: not copied again.
    too_old: u64,
    showing: Showing,
}

impl Feed {
    /// A feed of `format` that starts on the placeholder at `now`. `None`
    /// for a format without a valid frame size.
    #[must_use]
    pub fn new(format: MediaFormat, now: u64) -> Option<Self> {
        let len = format.frame_len()?;
        let mut current = vec![0u8; len];
        if !placeholder::fill(&format, &mut current) {
            return None;
        }
        Some(Self {
            format,
            current,
            scratch: vec![0u8; len],
            last_live: None,
            last_seq: 0,
            since: now,
            too_old: 0,
            showing: Showing::Placeholder,
        })
    }

    /// The negotiated format.
    #[must_use]
    pub fn format(&self) -> MediaFormat {
        self.format
    }

    /// The frame to deliver, tightly packed.
    #[must_use]
    pub fn frame(&self) -> &[u8] {
        &self.current
    }

    /// What [`Feed::frame`] holds.
    #[must_use]
    pub fn showing(&self) -> Showing {
        self.showing
    }

    /// Decide the frame for time `now`, reading `reader` when there is
    /// one and its writer is alive.
    pub fn update<M: AsRef<[AtomicU64]>>(
        &mut self,
        reader: Option<&RingReader<M>>,
        now: u64,
    ) -> Showing {
        let stopped = reader.is_some_and(RingReader::writer_stopped);
        if let Some(reader) = reader.filter(|reader| reader.writer_alive(now)) {
            let latest = reader.latest();
            if latest != 0 && latest == self.last_seq && self.last_live.is_some() {
                // Nothing new since the last tick: the writer is alive and
                // its latest frame is the one already held.
                self.last_live = Some(now);
                self.showing = Showing::Live;
                return self.showing;
            }
            if latest != self.too_old {
                if let ReadOutcome::Frame { seq, timestamp } =
                    reader.read_latest(&self.format, &mut self.scratch)
                {
                    if timestamp >= self.since {
                        std::mem::swap(&mut self.current, &mut self.scratch);
                        self.last_live = Some(now);
                        self.last_seq = seq;
                        self.showing = Showing::Live;
                        return self.showing;
                    }
                    self.too_old = seq;
                }
            }
        }
        let holding = !stopped
            && self
                .last_live
                .is_some_and(|at| now.saturating_sub(at) <= HOLD);
        if holding {
            self.showing = Showing::Held;
        } else if self.showing != Showing::Placeholder {
            // Fill only on the transition: the placeholder never changes.
            if placeholder::fill(&self.format, &mut self.current) {
                self.showing = Showing::Placeholder;
                self.last_live = None;
                self.last_seq = 0;
                self.since = now;
            }
        }
        self.showing
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use super::super::formats::Fourcc;
    use super::super::placeholder::BACKGROUND_LUMA;
    use super::super::ring::{Layout, RingReader, RingWriter};
    use super::*;

    const FORMAT: MediaFormat = MediaFormat::new(32, 16, Fourcc::Nv12, 30, 1);
    const T0: u64 = 50_000_000;

    fn memory() -> (Vec<AtomicU64>, Layout) {
        let layout = Layout::for_max_frame(FORMAT.frame_len().unwrap()).unwrap();
        let words = (0..layout.total_words())
            .map(|_| AtomicU64::new(0))
            .collect();
        (words, layout)
    }

    fn frame(value: u8) -> Vec<u8> {
        vec![value; FORMAT.frame_len().unwrap()]
    }

    #[test]
    fn without_a_ring_the_feed_shows_the_placeholder() {
        let mut feed = Feed::new(FORMAT, T0).unwrap();
        assert_eq!(feed.showing(), Showing::Placeholder);
        assert_eq!(
            feed.update(None::<&RingReader<&[AtomicU64]>>, T0),
            Showing::Placeholder
        );
        assert_eq!(feed.frame()[0], BACKGROUND_LUMA);
        assert_eq!(feed.frame().len(), FORMAT.frame_len().unwrap());
    }

    /// The camera is watched again while Open Record still runs, or Open
    /// Record comes back: the ring still holds the last picture of before.
    #[test]
    fn a_picture_of_an_earlier_use_is_never_shown() {
        let (words, layout) = memory();
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        writer.set_running(true, 1, T0);
        writer.publish(&FORMAT, &frame(200), T0).unwrap();

        // Another application opens the camera a minute later.
        let later = T0 + 600_000_000;
        writer.heartbeat(later);
        let mut feed = Feed::new(FORMAT, later).unwrap();
        assert_eq!(feed.update(Some(&reader), later), Showing::Placeholder);
        assert_eq!(feed.frame()[0], BACKGROUND_LUMA);
        writer.publish(&FORMAT, &frame(90), later + 1).unwrap();
        assert_eq!(feed.update(Some(&reader), later + 2), Showing::Live);
        assert_eq!(feed.frame(), &frame(90)[..]);

        // Open Record closes: its picture comes at once...
        writer.set_running(false, 1, later + 3);
        assert_eq!(feed.update(Some(&reader), later + 3), Showing::Placeholder);
        assert_eq!(feed.frame()[0], BACKGROUND_LUMA);
        // ...and stays until a picture made since, once it is back.
        writer.set_running(true, 2, later + 9);
        assert_eq!(feed.update(Some(&reader), later + 9), Showing::Placeholder);
        writer.publish(&FORMAT, &frame(70), later + 10).unwrap();
        assert_eq!(feed.update(Some(&reader), later + 10), Showing::Live);
        assert_eq!(feed.frame(), &frame(70)[..]);
    }

    #[test]
    fn live_frames_are_held_for_two_seconds_then_replaced_by_the_placeholder() {
        let (words, layout) = memory();
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let mut feed = Feed::new(FORMAT, T0).unwrap();

        // A writer that is not running is ignored, even with a frame.
        writer.publish(&FORMAT, &frame(200), T0).unwrap();
        assert_eq!(feed.update(Some(&reader), T0), Showing::Placeholder);

        writer.set_running(true, 1, T0);
        assert_eq!(feed.update(Some(&reader), T0), Showing::Live);
        assert_eq!(feed.frame(), &frame(200)[..]);

        // Same frame, writer still beating: still live, no new copy needed.
        writer.heartbeat(T0 + 5_000_000);
        assert_eq!(feed.update(Some(&reader), T0 + 5_000_000), Showing::Live);

        // The writer stops beating: the frame is held for HOLD...
        let silent = T0 + 5_000_000 + HEARTBEAT_GRACE;
        assert_eq!(feed.update(Some(&reader), silent), Showing::Held);
        assert_eq!(feed.frame(), &frame(200)[..]);
        assert_eq!(
            feed.update(Some(&reader), T0 + 5_000_000 + HOLD),
            Showing::Held
        );
        // ...then the placeholder takes over.
        assert_eq!(
            feed.update(Some(&reader), T0 + 5_000_000 + HOLD + 1),
            Showing::Placeholder
        );
        assert_eq!(feed.frame()[0], BACKGROUND_LUMA);

        // A new frame from a revived writer shows again.
        let later = T0 + 100_000_000;
        writer.set_running(true, 1, later);
        writer.publish(&FORMAT, &frame(90), later).unwrap();
        assert_eq!(feed.update(Some(&reader), later), Showing::Live);
        assert_eq!(feed.frame(), &frame(90)[..]);
    }

    /// Past the ring's 1 s heartbeat timeout.
    const HEARTBEAT_GRACE: u64 = 10_000_001;

    #[test]
    fn frames_of_another_format_are_never_shown() {
        let (words, layout) = memory();
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        writer.set_running(true, 1, T0);
        let other = MediaFormat::new(16, 16, Fourcc::Nv12, 30, 1);
        writer
            .publish(&other, &vec![200; other.frame_len().unwrap()], T0)
            .unwrap();
        let mut feed = Feed::new(FORMAT, T0).unwrap();
        assert_eq!(feed.update(Some(&reader), T0), Showing::Placeholder);
        assert_eq!(feed.frame()[0], BACKGROUND_LUMA);

        // During a live stream, a mismatching frame keeps the last good one.
        writer.publish(&FORMAT, &frame(150), T0).unwrap();
        assert_eq!(feed.update(Some(&reader), T0), Showing::Live);
        writer
            .publish(&other, &vec![1; other.frame_len().unwrap()], T0 + 1)
            .unwrap();
        assert_eq!(feed.update(Some(&reader), T0 + 1), Showing::Held);
        assert_eq!(feed.frame(), &frame(150)[..]);
    }

    #[test]
    fn invalid_formats_have_no_feed() {
        assert!(Feed::new(MediaFormat::new(33, 16, Fourcc::Nv12, 30, 1), T0).is_none());
    }
}
