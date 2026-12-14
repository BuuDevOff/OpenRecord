//! What a strip's meter shows: the level of each channel with its
//! fall-back, the peak hold, and the clipping indicator (TASK.md 6.5,
//! ADR-0074).
//!
//! The engine's meter slots give, per read, the highest sample of each
//! channel since the previous read and how many samples reached full
//! scale. [`StripMeter`] turns that into what is drawn. It is advanced by
//! the time of one meter tick, never by the wall clock, so a test drives
//! it with GPUI's fake clock. Everything is fixed-size: advancing and
//! reading allocate nothing.
//!
//! - The bar rises at once to a new peak and falls back at
//!   [`FALL_DB_PER_SECOND`].
//! - The hold mark stays at the highest peak for [`HOLD_SECONDS`], then
//!   falls at the same rate, never under the bar.
//! - The clipping indicator lights when a sample reached full scale and
//!   stays lit until the user clears it.
//! - A read with no new block is no news, not silence: the bar keeps
//!   falling as it would.

use openrecord_application::ports::audio_engine::MeterReading;

/// Lowest level drawn: the bottom of the meter.
pub const METER_FLOOR_DB: f32 = -60.0;

/// How fast the bar and an expired hold mark fall.
pub const FALL_DB_PER_SECOND: f32 = 24.0;

/// How long the hold mark stays at a peak.
pub const HOLD_SECONDS: f32 = 1.5;

/// Steps of the drawn height over the meter's range: a quarter decibel.
pub const STEPS: u16 = 240;

/// Channels a strip meter draws: two for stereo, one for mono. Wider
/// layouts draw their first two.
pub const CHANNELS: usize = 2;

/// One channel of a meter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Channel {
    /// The bar's level, in dBFS.
    level: f32,
    /// The hold mark's level, in dBFS.
    hold: f32,
    /// Seconds the hold mark stays where it is.
    hold_left: f32,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            level: f32::NEG_INFINITY,
            hold: f32::NEG_INFINITY,
            hold_left: 0.0,
        }
    }
}

impl Channel {
    fn advance(&mut self, peak: Option<f32>, seconds: f32) {
        let fall = FALL_DB_PER_SECOND * seconds;
        let fallen = self.level - fall;
        self.level = match peak {
            Some(peak) if peak > fallen => peak,
            _ => fallen,
        };
        if self.level < METER_FLOOR_DB - 1.0 {
            self.level = f32::NEG_INFINITY;
        }
        if self.level >= self.hold {
            self.hold = self.level;
            self.hold_left = HOLD_SECONDS;
        } else if self.hold_left > 0.0 {
            self.hold_left = (self.hold_left - seconds).max(0.0);
        } else {
            self.hold = (self.hold - fall).max(self.level);
        }
    }
}

/// What is drawn of a meter, quantised to [`STEPS`] so that a change too
/// small to see is no reason to draw again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeterView {
    /// Channels drawn: 1 or 2; 0 before the first reading.
    pub channels: u8,
    /// Height of each bar, in steps from the floor.
    pub level: [u16; CHANNELS],
    /// Height of each hold mark, in steps; 0 hides it.
    pub hold: [u16; CHANNELS],
    /// The clipping indicator is lit.
    pub clipped: bool,
}

impl MeterView {
    /// The height of `steps` as a share of the meter, 0 to 1.
    #[must_use]
    pub fn fraction(steps: u16) -> f32 {
        f32::from(steps.min(STEPS)) / f32::from(STEPS)
    }
}

/// Steps above the floor of `db`.
fn steps(db: f32) -> u16 {
    if db.is_nan() || db <= METER_FLOOR_DB {
        return 0;
    }
    let share = ((db - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0);
    // In 0..=STEPS after the clamp.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (share * f32::from(STEPS)).round() as u16;
    steps
}

/// The meter of one strip.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StripMeter {
    channels: [Channel; CHANNELS],
    /// Channels seen in the last reading, at most [`CHANNELS`].
    count: u8,
    clipped: bool,
}

impl StripMeter {
    /// Advance by `seconds` with `reading`, this meter's reading of the
    /// tick if the engine gave one.
    pub fn advance(&mut self, reading: Option<&MeterReading>, seconds: f32) {
        let fresh = reading.filter(|reading| reading.blocks > 0);
        if let Some(reading) = fresh {
            self.count = reading.channels.clamp(1, 2);
            if reading.clipped_samples > 0 {
                self.clipped = true;
            }
        }
        for (index, channel) in self.channels.iter_mut().enumerate() {
            let peak = fresh
                .filter(|reading| index < usize::from(reading.channels))
                .and_then(|reading| reading.peak_dbfs.get(index).copied())
                .filter(|peak| !peak.is_nan());
            channel.advance(peak, seconds);
        }
    }

    /// Put the clipping indicator out.
    pub fn clear_clip(&mut self) {
        self.clipped = false;
    }

    /// Whether the clipping indicator is lit.
    #[cfg(test)]
    #[must_use]
    pub fn clipped(&self) -> bool {
        self.clipped
    }

    /// What to draw.
    #[must_use]
    pub fn view(&self) -> MeterView {
        let mut view = MeterView {
            channels: self.count,
            clipped: self.clipped,
            ..MeterView::default()
        };
        for (index, channel) in self.channels.iter().enumerate() {
            view.level[index] = steps(channel.level);
            view.hold[index] = steps(channel.hold);
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio_engine::{MeterTarget, MAX_METER_CHANNELS};

    use super::*;

    /// One tick of the mixer's meter loop.
    const TICK: f32 = 1.0 / 30.0;

    fn reading(left: f32, right: f32, clipped: u64) -> MeterReading {
        let mut peak = [f32::NEG_INFINITY; MAX_METER_CHANNELS];
        peak[0] = left;
        peak[1] = right;
        MeterReading {
            target: MeterTarget::Master,
            channels: 2,
            peak_dbfs: peak,
            rms_dbfs: peak,
            clipped_samples: clipped,
            blocks: 3,
        }
    }

    #[test]
    fn the_bar_rises_at_once_and_falls_back_at_its_rate() {
        let mut meter = StripMeter::default();
        assert_eq!(meter.view(), MeterView::default());
        meter.advance(Some(&reading(-6.0, -30.0, 0)), TICK);
        let view = meter.view();
        assert_eq!(view.channels, 2);
        assert_eq!(view.level, [steps(-6.0), steps(-30.0)]);
        assert_eq!(view.level[0], 216);
        // One second of silence: 24 dB down, the hold mark still up.
        for _ in 0..30 {
            meter.advance(
                Some(&reading(f32::NEG_INFINITY, f32::NEG_INFINITY, 0)),
                TICK,
            );
        }
        let view = meter.view();
        assert_eq!(view.level[0], steps(-30.0));
        assert_eq!(view.level[1], steps(-54.0));
        assert_eq!(view.hold[0], steps(-6.0));
        assert!(!view.clipped);
    }

    #[test]
    fn the_hold_mark_stays_for_its_time_then_falls() {
        let mut meter = StripMeter::default();
        meter.advance(Some(&reading(-3.0, -3.0, 0)), TICK);
        let quiet = reading(-40.0, -40.0, 0);
        // 1.4 s later the mark is where the peak was.
        for _ in 0..42 {
            meter.advance(Some(&quiet), TICK);
        }
        assert_eq!(meter.view().hold[0], steps(-3.0));
        // From 1.5 s it falls; it never goes under the bar.
        for _ in 0..30 {
            meter.advance(Some(&quiet), TICK);
        }
        let view = meter.view();
        assert!(view.hold[0] < steps(-3.0), "{view:?}");
        assert!(view.hold[0] > view.level[0], "{view:?}");
        for _ in 0..60 {
            meter.advance(Some(&quiet), TICK);
        }
        let view = meter.view();
        assert_eq!(view.hold[0], view.level[0]);
        assert_eq!(view.level[0], steps(-40.0));
        // A new, higher peak takes the mark at once.
        meter.advance(Some(&reading(-1.0, -40.0, 0)), TICK);
        assert_eq!(meter.view().hold[0], steps(-1.0));
    }

    #[test]
    fn clipping_latches_until_cleared() {
        let mut meter = StripMeter::default();
        meter.advance(Some(&reading(0.0, -6.0, 12)), TICK);
        assert!(meter.view().clipped);
        for _ in 0..300 {
            meter.advance(Some(&reading(-50.0, -50.0, 0)), TICK);
        }
        assert!(meter.clipped(), "the indicator stays lit");
        meter.clear_clip();
        assert!(!meter.view().clipped);
        // A reading with no new block reports nothing, clipping included.
        let mut stale = reading(3.0, 3.0, 5);
        stale.blocks = 0;
        meter.advance(Some(&stale), TICK);
        assert!(!meter.clipped());
    }

    #[test]
    fn no_new_block_is_no_news_and_the_bar_keeps_falling() {
        let mut meter = StripMeter::default();
        meter.advance(Some(&reading(-12.0, -12.0, 0)), TICK);
        let mut stale = reading(-12.0, -12.0, 0);
        stale.blocks = 0;
        for _ in 0..30 {
            meter.advance(Some(&stale), TICK);
        }
        assert_eq!(meter.view().level[0], steps(-36.0));
        // No reading at all: the same.
        for _ in 0..30 {
            meter.advance(None, TICK);
        }
        assert_eq!(meter.view().level[0], 0);
    }

    #[test]
    fn a_mono_meter_draws_one_bar_and_full_scale_fills_it() {
        let mut meter = StripMeter::default();
        let mut mono = reading(0.0, f32::NEG_INFINITY, 0);
        mono.channels = 1;
        meter.advance(Some(&mono), TICK);
        let view = meter.view();
        assert_eq!(view.channels, 1);
        assert_eq!(view.level, [STEPS, 0]);
        assert!((MeterView::fraction(view.level[0]) - 1.0).abs() < f32::EPSILON);
        assert_eq!(steps(f32::NAN), 0);
        assert_eq!(steps(12.0), STEPS);
    }
}
