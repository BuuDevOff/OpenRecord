//! When the frames of a record stream were captured, on the media clock.
//!
//! The server puts no time on the samples it sends. It answers a latency
//! request with where it is: how many bytes it recorded for the stream
//! (`write_offset`) and sent (`read_offset`), how old what the device
//! still holds is (`source_usec`) and, for the monitor of an output, how
//! long until what was recorded is heard (`sink_usec`). The socket keeps
//! the order, so what was sent when the server answered is exactly what
//! was received when the answer is. The frame captured at that moment
//! follows, and with it the time of any other frame at the nominal rate:
//!
//! `frame now = received + (write − read) + (source − sink) × rate`.
//!
//! Each answer gives the time of frame 0. [`Timeline`] averages them, so
//! the times are regular to a few microseconds and follow the drift of
//! the device, which the audio engine measures (ADR-0020). An answer far
//! from the average is left out: on a busy computer the server answers
//! with late figures. Only when the answers agree on another time for a
//! while did the stream really move, because it lost frames.
//!
//! Reference: `calc_time` of libpulse (`src/pulse/stream.c`), described
//! in <https://www.freedesktop.org/software/pulseaudio/doxygen/structpa__timing__info.html>.

use pulseaudio::protocol::RecordLatency;

/// Distance from the average beyond which an answer is left out.
const OUTLIER_NS: f64 = 3_000_000.0;

/// Time during which answers beyond [`OUTLIER_NS`] have to agree, to
/// [`AGREE_NS`], for the stream to have moved.
const AGREED_FOR_NS: i64 = 400_000_000;
const AGREE_NS: f64 = 1_500_000.0;

/// Time after which the stream is said to have moved even if they do not:
/// it loses frames again and again.
const LOST_FOR_NS: i64 = 2_000_000_000;

/// Answers averaged evenly before the older ones start to fade.
const MEMORY: f64 = 12.0;

/// Longest round trip of an answer whose time is trusted.
pub(super) const MAX_ROUND_TRIP_NS: i64 = 10_000_000;

const NANOS_PER_SECOND: f64 = 1e9;

/// One answer: at media time `at_ns`, frame `frame` was being captured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Reading {
    pub(super) at_ns: i64,
    pub(super) frame: f64,
}

impl Reading {
    /// From the answer `latency` received when `received` frames of
    /// `frame_bytes` bytes had been, asked at `asked_ns` and read at
    /// `answered_ns`.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn new(
        latency: &RecordLatency,
        received: u64,
        frame_bytes: usize,
        rate: u32,
        (asked_ns, answered_ns): (i64, i64),
    ) -> Self {
        let waiting = (latency.write_offset - latency.read_offset) as f64 / frame_bytes as f64;
        let held_usec = latency.source_usec as f64 - latency.sink_usec as f64;
        Self {
            at_ns: asked_ns + (answered_ns - asked_ns) / 2,
            frame: received as f64 + waiting + held_usec * f64::from(rate) / 1e6,
        }
    }
}

/// What a reading changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Observed {
    /// It refined the times.
    Steady,
    /// It is far from the others and was left out. The next ones tell
    /// whether the stream moved, so they are worth having soon.
    Doubtful,
    /// The first times are known.
    Started,
    /// Every frame is this much later than it was said to be: earlier
    /// when negative. The times now follow the reading.
    Moved(f64),
}

/// Answers in a row that are far from the times known.
#[derive(Debug, Clone, Copy)]
struct Doubt {
    /// When the first came, and the first of those that agree, in
    /// nanoseconds.
    since: i64,
    agreed_since: i64,
    /// Media time of frame 0 they agree on, in nanoseconds.
    zero: f64,
}

/// The time of the frames of one stream.
#[derive(Debug, Clone)]
pub(super) struct Timeline {
    rate: f64,
    /// Media time of frame 0 at the nominal rate.
    zero_ns: Option<f64>,
    readings: f64,
    doubt: Option<Doubt>,
    trust_next: bool,
}

impl Timeline {
    pub(super) fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate.max(1)),
            zero_ns: None,
            readings: 0.0,
            doubt: None,
            trust_next: false,
        }
    }

    /// The media time of frame `position`, `None` before the first
    /// reading.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(super) fn time_ns(&self, position: u64) -> Option<i64> {
        self.zero_ns
            .map(|zero| (zero + position as f64 * NANOS_PER_SECOND / self.rate).round() as i64)
    }

    /// The media time of frame 0.
    pub(super) fn zero_ns(&self) -> Option<f64> {
        self.zero_ns
    }

    /// Whether the times may be used: there is a reading, and none is
    /// awaited after a stop.
    pub(super) fn is_known(&self) -> bool {
        self.zero_ns.is_some() && !self.trust_next
    }

    /// The stream stopped for a while: the next reading is followed
    /// wherever it is.
    pub(super) fn interrupted(&mut self) {
        self.trust_next = self.zero_ns.is_some();
    }

    #[allow(clippy::cast_precision_loss)]
    pub(super) fn observe(&mut self, reading: Reading) -> Observed {
        let zero = reading.at_ns as f64 - reading.frame * NANOS_PER_SECOND / self.rate;
        let Some(known) = self.zero_ns else {
            self.follow(zero);
            return Observed::Started;
        };
        let distance = zero - known;
        let trusted = std::mem::take(&mut self.trust_next);
        if distance.abs() > OUTLIER_NS {
            let at_ns = reading.at_ns;
            let mut doubt = self.doubt.unwrap_or(Doubt {
                since: at_ns,
                agreed_since: at_ns,
                zero,
            });
            if (zero - doubt.zero).abs() > AGREE_NS {
                doubt.agreed_since = at_ns;
                doubt.zero = zero;
            }
            if trusted
                || at_ns - doubt.agreed_since >= AGREED_FOR_NS
                || at_ns - doubt.since >= LOST_FOR_NS
            {
                self.follow(zero);
                return Observed::Moved(distance);
            }
            self.doubt = Some(doubt);
            return Observed::Doubtful;
        }
        self.doubt = None;
        self.readings = (self.readings + 1.0).min(MEMORY);
        self.zero_ns = Some(known + distance / self.readings);
        Observed::Steady
    }

    fn follow(&mut self, zero: f64) {
        self.zero_ns = Some(zero);
        self.readings = 1.0;
        self.doubt = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    fn latency(source_usec: u64, sink_usec: u64, write: i64, read: i64) -> RecordLatency {
        RecordLatency {
            sink_usec,
            source_usec,
            playing: true,
            local_time: SystemTime::UNIX_EPOCH,
            remote_time: SystemTime::UNIX_EPOCH,
            write_offset: write,
            read_offset: read,
        }
    }

    #[test]
    fn an_answer_gives_the_frame_captured_when_it_was_written() {
        // 1000 frames received, 480 waiting in the server, 5 ms in the
        // device: frame 1720 is captured halfway through the round trip.
        let reading = Reading::new(
            &latency(5_000, 0, 11_840, 8_000),
            1_000,
            8,
            48_000,
            (100, 300),
        );
        assert_eq!(reading.at_ns, 200);
        assert!((reading.frame - 1_720.0).abs() < 1e-9);
        // On a monitor, what was recorded is heard 20 ms later.
        let monitor = Reading::new(&latency(0, 20_000, 0, 0), 1_000, 8, 48_000, (0, 0));
        assert!((monitor.frame - 40.0).abs() < 1e-9);
    }

    #[test]
    fn jitter_is_averaged_and_one_late_answer_is_left_out() {
        let mut timeline = Timeline::new(48_000);
        assert_eq!(timeline.time_ns(0), None);
        let mut frame = 0.0;
        for step in 0..100_i64 {
            let jitter = if step % 2 == 0 { 200_000 } else { -200_000 };
            let late = if step == 50 { 30_000_000 } else { 0 };
            let observed = timeline.observe(Reading {
                at_ns: step * 100_000_000 + jitter + late,
                frame,
            });
            assert_eq!(
                observed,
                match step {
                    0 => Observed::Started,
                    50 => Observed::Doubtful,
                    _ => Observed::Steady,
                }
            );
            frame += 4_800.0;
        }
        let time = timeline.time_ns(48_000).unwrap();
        assert!((time - 1_000_000_000).abs() < 40_000, "{time}");
    }

    #[test]
    fn a_drifting_device_is_followed() {
        // 100 ppm fast for a minute.
        let mut timeline = Timeline::new(48_000);
        for step in 0..=240_i32 {
            timeline.observe(Reading {
                at_ns: i64::from(step) * 250_000_000,
                frame: f64::from(step) * 12_000.0 * 1.000_1,
            });
        }
        let last = (240.0 * 12_000.0 * 1.000_1_f64).round();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let time = timeline.time_ns(last as u64).unwrap();
        assert!((time - 60_000_000_000).abs() < 400_000, "{time}");
    }

    #[test]
    fn a_stream_that_stopped_moves_by_the_time_it_missed() {
        let mut timeline = Timeline::new(48_000);
        let reading = |at_ms: i64, frame: f64| Reading {
            at_ns: at_ms * 1_000_000,
            frame,
        };
        timeline.observe(reading(0, 0.0));
        timeline.observe(reading(100, 4_800.0));
        // Announced: one reading is enough.
        timeline.interrupted();
        assert!(!timeline.is_known());
        assert_eq!(
            timeline.observe(reading(600, 4_800.0)),
            Observed::Moved(500_000_000.0)
        );
        assert!(timeline.is_known());
        assert_eq!(timeline.time_ns(4_800), Some(600_000_000));
        // Unannounced: once the answers agreed for 400 ms.
        for step in 0..8_i32 {
            let late = reading(
                650 + i64::from(step) * 50,
                4_800.0 + f64::from(step) * 2_400.0,
            );
            assert_eq!(timeline.observe(late), Observed::Doubtful);
        }
        assert_eq!(
            timeline.observe(reading(1_050, 24_000.0)),
            Observed::Moved(50_000_000.0)
        );
    }

    #[test]
    fn answers_that_do_not_agree_move_nothing_at_first() {
        let mut timeline = Timeline::new(48_000);
        let reading = |step: i32, late_ms: i64| Reading {
            at_ns: (i64::from(step) * 50 + late_ms) * 1_000_000,
            frame: f64::from(step) * 2_400.0,
        };
        timeline.observe(reading(0, 0));
        // A busy computer: late by 5 to 20 ms, never the same.
        for step in 1..30 {
            let late_ms = 5 + i64::from(step * 7 % 16);
            assert_eq!(timeline.observe(reading(step, late_ms)), Observed::Doubtful);
        }
        assert_eq!(timeline.observe(reading(30, 0)), Observed::Steady);
        assert_eq!(timeline.time_ns(0), Some(0));
        // Later and later: it loses frames all the time.
        let moved = (31..80)
            .find(|&step| {
                let late_ms = i64::from(step - 30) * 5;
                matches!(timeline.observe(reading(step, late_ms)), Observed::Moved(_))
            })
            .expect("followed in the end");
        assert!((60..75).contains(&moved), "{moved}");
    }
}
