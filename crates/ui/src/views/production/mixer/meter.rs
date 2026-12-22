//! What a strip's meter shows: the peak, peak hold and RMS of each
//! channel and the clipping indicator (TASK.md 6.1q, 6.5, ADR-0074,
//! ADR-0109).
//!
//! The engine runs the ballistics itself, on the mixer thread, in sample
//! time ([`AudioMeterLevels`](openrecord_application::ports::audio_meters::AudioMeterLevels)):
//! the peak falls back at 24 dB/s, the hold stays 1.5 s, the RMS covers
//! 300 ms and the clip latch stays until a reader clears it. A
//! [`StripMeter`] draws those levels as given and only quantises them to
//! [`STEPS`], so that a change too small to see is no reason to draw
//! again. Everything is fixed-size: advancing and reading allocate
//! nothing.
//!
//! - A strip whose target the engine does not meter (no engine yet, or a
//!   node it no longer renders) draws an empty meter, unlit.
//! - A meter whose block count has not moved for [`STALE_TICKS`] ticks is
//!   no longer rendered: its bars drop to the floor, the clip latch still
//!   shows as the engine holds it. The rule is the same wherever a meter
//!   is drawn ([`Freshness`]: the strips here, the patchbay's links), and
//!   ADR-0109 records it.
//! - Pressing the clipping indicator clears the latch in the engine and
//!   puts it out at once ([`StripMeter::clear_clip`]); the next reading
//!   shows the engine's latch again, lit if a block clipped since.

use openrecord_application::ports::audio_meters::MeterLevels;

/// Lowest level drawn: the bottom of the meter.
pub const METER_FLOOR_DB: f32 = -60.0;

/// Steps of the drawn height over the meter's range: a quarter decibel.
pub const STEPS: u16 = 240;

/// Channels a strip meter draws: two for stereo, one for mono. Wider
/// layouts draw their first two; a clip on any channel lights the
/// indicator.
pub const CHANNELS: usize = 2;

/// Meter ticks with the same block count after which a meter is no
/// longer rendered: half a second at 30 ticks a second
/// ([`METER_PERIOD`](super::panel::METER_PERIOD)), fifty blocks of
/// 10 ms. The one stale rule of every view that draws the engine's
/// meters (ADR-0109).
pub const STALE_TICKS: u16 = 15;

/// Whether a meter is still rendered, from its block count at each tick:
/// it is stale once the count has stood still for [`STALE_TICKS`] ticks,
/// and live again as soon as it moves. Fixed-size, so keeping one per
/// meter allocates nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Freshness {
    /// The block count of the last reading, if there was one.
    blocks: Option<u64>,
    /// Ticks since the block count last moved.
    still: u16,
}

impl Freshness {
    /// Take this tick's block count; returns whether the meter is live.
    pub fn advance(&mut self, blocks: u64) -> bool {
        if self.blocks == Some(blocks) {
            self.still = self.still.saturating_add(1);
        } else {
            self.still = 0;
        }
        self.blocks = Some(blocks);
        self.still < STALE_TICKS
    }
}

/// What is drawn of a meter, quantised to [`STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeterView {
    /// Channels drawn: 1 or 2; 0 before the first reading.
    pub channels: u8,
    /// Height of each peak bar, in steps from the floor.
    pub level: [u16; CHANNELS],
    /// Height of each RMS bar, in steps; never over the peak.
    pub rms: [u16; CHANNELS],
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StripMeter {
    view: MeterView,
    freshness: Freshness,
}

impl StripMeter {
    /// Take `levels`, the engine's levels of this strip's target at this
    /// tick, if it meters it.
    pub fn advance(&mut self, levels: Option<&MeterLevels>) {
        let Some(levels) = levels else {
            *self = Self::default();
            return;
        };
        let live = self.freshness.advance(levels.blocks);
        let channels = usize::from(levels.channels).min(CHANNELS);
        let mut view = MeterView {
            channels: u8::try_from(channels.max(1)).unwrap_or(1),
            clipped: levels.clipped(),
            ..MeterView::default()
        };
        if live {
            for channel in 0..channels {
                let peak = steps(levels.peak_dbfs[channel]);
                view.level[channel] = peak;
                view.rms[channel] = steps(levels.rms_dbfs[channel]).min(peak);
                view.hold[channel] = steps(levels.hold_dbfs[channel]).max(peak);
            }
        }
        self.view = view;
    }

    /// Put the clipping indicator out until the next reading; the caller
    /// clears the engine's latch.
    pub fn clear_clip(&mut self) {
        self.view.clipped = false;
    }

    /// What to draw.
    #[must_use]
    pub fn view(&self) -> MeterView {
        self.view
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio_engine::{MeterTarget, MAX_METER_CHANNELS};

    use super::*;

    fn levels(peak: [f32; 2], hold: [f32; 2], rms: [f32; 2], clip_mask: u8) -> MeterLevels {
        let mut out = MeterLevels {
            target: MeterTarget::Master,
            channels: 2,
            peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            hold_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            clip_mask,
            blocks: 1,
        };
        out.peak_dbfs[..2].copy_from_slice(&peak);
        out.hold_dbfs[..2].copy_from_slice(&hold);
        out.rms_dbfs[..2].copy_from_slice(&rms);
        out
    }

    #[test]
    fn the_engine_s_peak_hold_and_rms_are_drawn_as_given() {
        let mut meter = StripMeter::default();
        assert_eq!(meter.view(), MeterView::default());
        meter.advance(Some(&levels(
            [-6.0, -30.0],
            [-3.0, -30.0],
            [-12.0, -40.0],
            0,
        )));
        let view = meter.view();
        assert_eq!(view.channels, 2);
        assert_eq!(view.level, [steps(-6.0), steps(-30.0)]);
        assert_eq!(view.level[0], 216);
        assert_eq!(view.hold, [steps(-3.0), steps(-30.0)]);
        assert_eq!(view.rms, [steps(-12.0), steps(-40.0)]);
        assert!(!view.clipped);
        // A lower level shows at once: the strip runs no fall of its own.
        let mut lower = levels([-50.0, -50.0], [-50.0, -50.0], [-55.0, -55.0], 0);
        lower.blocks = 2;
        meter.advance(Some(&lower));
        assert_eq!(meter.view().level, [steps(-50.0), steps(-50.0)]);
        assert_eq!(meter.view().hold, [steps(-50.0), steps(-50.0)]);
    }

    #[test]
    fn the_rms_never_draws_over_the_peak_nor_the_hold_under_it() {
        let mut meter = StripMeter::default();
        meter.advance(Some(&levels(
            [-20.0, -20.0],
            [-30.0, -30.0],
            [-10.0, -10.0],
            0,
        )));
        let view = meter.view();
        assert_eq!(view.rms, view.level);
        assert_eq!(view.hold, view.level);
    }

    #[test]
    fn the_indicator_follows_the_engine_s_latch_and_a_press_puts_it_out() {
        let mut meter = StripMeter::default();
        // A clip on a channel past the two drawn still lights it.
        let mut wide = levels([-6.0, -6.0], [-6.0, -6.0], [-9.0, -9.0], 0b1_0000);
        wide.channels = 6;
        meter.advance(Some(&wide));
        assert!(meter.view().clipped);
        assert_eq!(meter.view().channels, 2);
        meter.clear_clip();
        assert!(!meter.view().clipped);
        // The engine cleared it too: it stays out.
        wide.clip_mask = 0;
        wide.blocks = 2;
        meter.advance(Some(&wide));
        assert!(!meter.view().clipped);
        // A block clips again: it lights again.
        wide.clip_mask = 0b1;
        wide.blocks = 3;
        meter.advance(Some(&wide));
        assert!(meter.view().clipped);
    }

    #[test]
    fn a_meter_whose_blocks_stop_drops_to_the_floor_and_keeps_its_latch() {
        let mut meter = StripMeter::default();
        let stuck = levels([-6.0, -6.0], [-6.0, -6.0], [-9.0, -9.0], 0b1);
        for _ in 0..STALE_TICKS {
            meter.advance(Some(&stuck));
        }
        assert_eq!(meter.view().level, [steps(-6.0), steps(-6.0)]);
        meter.advance(Some(&stuck));
        let view = meter.view();
        assert_eq!(view.level, [0, 0]);
        assert_eq!(view.rms, [0, 0]);
        assert_eq!(view.hold, [0, 0]);
        assert!(view.clipped);
        // Blocks moving again bring it back.
        let mut moving = stuck;
        moving.blocks = 2;
        meter.advance(Some(&moving));
        assert_eq!(meter.view().level, [steps(-6.0), steps(-6.0)]);
    }

    #[test]
    fn the_stale_rule_is_half_a_second_of_meter_ticks() {
        let stale = super::super::panel::METER_PERIOD * u32::from(STALE_TICKS);
        assert!(
            stale
                .abs_diff(std::time::Duration::from_millis(500))
                .as_millis()
                < 1
        );
        let mut freshness = Freshness::default();
        assert!(freshness.advance(7), "a first reading is live");
        for _ in 1..STALE_TICKS {
            assert!(freshness.advance(7));
        }
        assert!(!freshness.advance(7), "stale after the last live tick");
        assert!(freshness.advance(8), "live again once the count moves");
    }

    #[test]
    fn a_target_the_engine_does_not_meter_draws_an_empty_meter() {
        let mut meter = StripMeter::default();
        meter.advance(Some(&levels([0.0, 0.0], [0.0, 0.0], [-3.0, -3.0], 0b11)));
        assert!(meter.view().clipped);
        meter.advance(None);
        assert_eq!(meter.view(), MeterView::default());
    }

    #[test]
    fn a_mono_meter_draws_one_bar_and_full_scale_fills_it() {
        let mut meter = StripMeter::default();
        let mut mono = levels(
            [0.0, f32::NEG_INFINITY],
            [0.0, f32::NEG_INFINITY],
            [-3.0, f32::NEG_INFINITY],
            0,
        );
        mono.channels = 1;
        meter.advance(Some(&mono));
        let view = meter.view();
        assert_eq!(view.channels, 1);
        assert_eq!(view.level, [STEPS, 0]);
        assert!((MeterView::fraction(view.level[0]) - 1.0).abs() < f32::EPSILON);
        assert_eq!(steps(f32::NAN), 0);
        assert_eq!(steps(12.0), STEPS);
        assert_eq!(steps(f32::NEG_INFINITY), 0);
    }
}
