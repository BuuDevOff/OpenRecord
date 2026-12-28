//! The encoder port's settings as VA-API's rate control and quality level.
//!
//! Pure, so the mapping is tested on every platform. Values follow `va.h`:
//! `VA_RC_*` for the rate control, quality levels from 1 (best) up to the
//! driver's highest (fastest).

use openrecord_application::ports::encoding::{
    QualityPreset, RateControlMode, RateControlModeKind,
};

/// `VA_RC_CBR`.
pub const RATE_CBR: u32 = 0x2;
/// `VA_RC_VBR`.
pub const RATE_VBR: u32 = 0x4;
/// `VA_RC_CQP`.
pub const RATE_CQP: u32 = 0x10;
/// `VA_RC_ICQ`.
pub const RATE_ICQ: u32 = 0x40;

/// The quantization parameter a stream at a bitrate starts from.
const NEUTRAL_QP: u8 = 26;

/// What a session asks of the driver's rate control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePlan {
    /// The `VA_RC_*` mode the VA config is made with.
    pub control: u32,
    /// The highest bitrate, in bits per second; 0 without one.
    pub bits_per_second: u32,
    /// The average, as a percentage of [`Self::bits_per_second`].
    pub target_percentage: u32,
    /// The time the rate is held over, in milliseconds.
    pub window_ms: u32,
    /// The decoder buffer the stream must fit, in bits.
    pub buffer_bits: u32,
    /// The factor of the driver's constant quality, 1 (best) to 51; 0 in
    /// the other modes.
    pub quality: u32,
    /// The quantization parameter of every picture in the constant QP mode,
    /// where the rate control starts in the others.
    pub qp: u8,
}

impl RatePlan {
    /// Whether the driver runs a rate control at all.
    #[must_use]
    pub const fn controlled(&self) -> bool {
        self.control != RATE_CQP
    }
}

/// Whether a driver whose rate controls are `offered` encodes in `kind`.
/// Constant quality falls back to a constant QP: drivers without the ICQ
/// mode, AMD's among them, have nothing closer.
pub(super) const fn offers(offered: u32, kind: RateControlModeKind) -> bool {
    offered
        & match kind {
            RateControlModeKind::Cbr => RATE_CBR,
            RateControlModeKind::Vbr => RATE_VBR,
            RateControlModeKind::Cq => RATE_ICQ | RATE_CQP,
            RateControlModeKind::Cqp => RATE_CQP,
        }
        != 0
}

/// `value` in 1 to 51: 0 means "the driver's choice" in VA-API.
const fn in_scale(value: u8) -> u8 {
    if value == 0 {
        1
    } else if value > 51 {
        51
    } else {
        value
    }
}

/// The plan of `mode` on a driver whose `VAConfigAttribRateControl` is
/// `offered`; `None` when it has no such rate control.
#[must_use]
pub fn rate_plan(mode: RateControlMode, offered: u32) -> Option<RatePlan> {
    if !offers(offered, mode.kind()) {
        return None;
    }
    let constant_qp = |qp: u8| RatePlan {
        control: RATE_CQP,
        bits_per_second: 0,
        target_percentage: 100,
        window_ms: 0,
        buffer_bits: 0,
        quality: 0,
        qp: in_scale(qp),
    };
    Some(match mode {
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            let bits_per_second = bitrate_kbps.saturating_mul(1_000);
            let buffer = u64::from(bits_per_second) * u64::from(buffer_ms) / 1_000;
            RatePlan {
                control: RATE_CBR,
                bits_per_second,
                target_percentage: 100,
                window_ms: buffer_ms,
                buffer_bits: u32::try_from(buffer).unwrap_or(u32::MAX),
                quality: 0,
                qp: NEUTRAL_QP,
            }
        }
        RateControlMode::VariableBitrate {
            average_kbps,
            max_kbps,
        } => {
            let peak = max_kbps.max(average_kbps).max(1);
            let percentage =
                (u64::from(average_kbps) * 100 + u64::from(peak) / 2) / u64::from(peak);
            let bits_per_second = peak.saturating_mul(1_000);
            RatePlan {
                control: RATE_VBR,
                bits_per_second,
                target_percentage: u32::try_from(percentage).unwrap_or(100).clamp(1, 100),
                window_ms: 1_000,
                buffer_bits: bits_per_second,
                quality: 0,
                qp: NEUTRAL_QP,
            }
        }
        RateControlMode::ConstantQuality { quality } if offered & RATE_ICQ != 0 => RatePlan {
            control: RATE_ICQ,
            quality: u32::from(in_scale(quality)),
            ..constant_qp(NEUTRAL_QP)
        },
        RateControlMode::ConstantQuality { quality: qp }
        | RateControlMode::ConstantQuantization { qp } => constant_qp(qp),
    })
}

/// The quality level of `preset` on a driver with `levels` of them, 1 the
/// best; `None` when it has only one, or on a Mesa driver, whose numbers
/// are not a scale, without the bits it reads.
///
/// Mesa reads the number as fields (`vlVaQualityBits` in its VA front end):
/// a valid bit, then 0 for speed, 1 for balanced and 2 for quality.
#[must_use]
pub fn quality_level(preset: QualityPreset, levels: u32, mesa: bool) -> Option<u32> {
    if levels <= 1 {
        return None;
    }
    if mesa {
        let mode = match preset {
            QualityPreset::UltraFast | QualityPreset::Fast => 0,
            QualityPreset::Balanced => 1,
            QualityPreset::HighQuality | QualityPreset::Placebo => 2,
        };
        return Some(1 | mode << 1);
    }
    let steps = levels - 1;
    Some(
        1 + match preset {
            QualityPreset::UltraFast => steps,
            QualityPreset::Fast => (steps * 3).div_ceil(4),
            QualityPreset::Balanced => steps / 2,
            QualityPreset::HighQuality => steps / 4,
            QualityPreset::Placebo => 0,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: u32 = RATE_CBR | RATE_VBR | RATE_CQP | RATE_ICQ;

    #[test]
    fn a_constant_bitrate_gives_the_rate_and_the_buffer_in_bits() {
        let mode = RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: 2_000,
        };
        let plan = rate_plan(mode, EVERY).unwrap();
        assert_eq!(plan.control, RATE_CBR);
        assert_eq!(plan.bits_per_second, 6_000_000);
        assert_eq!(plan.target_percentage, 100);
        assert_eq!((plan.window_ms, plan.buffer_bits), (2_000, 12_000_000));
        assert!(plan.controlled());
        assert_eq!(rate_plan(mode, RATE_CQP), None, "Intel's low power mode");
    }

    #[test]
    fn a_variable_bitrate_gives_the_peak_and_the_average_in_percent() {
        let mode = RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 12_000,
        };
        let plan = rate_plan(mode, EVERY).unwrap();
        assert_eq!(plan.control, RATE_VBR);
        assert_eq!(plan.bits_per_second, 12_000_000);
        assert_eq!(plan.target_percentage, 67);
    }

    #[test]
    fn constant_quality_uses_the_drivers_own_mode_or_a_constant_qp() {
        let mode = RateControlMode::ConstantQuality { quality: 23 };
        let own = rate_plan(mode, EVERY).unwrap();
        assert_eq!((own.control, own.quality), (RATE_ICQ, 23));
        let fallback = rate_plan(mode, RATE_CBR | RATE_CQP).unwrap();
        assert_eq!((fallback.control, fallback.qp), (RATE_CQP, 23));
        assert!(!fallback.controlled());
        assert_eq!(rate_plan(mode, RATE_CBR), None);
        let qp = |qp| {
            rate_plan(RateControlMode::ConstantQuantization { qp }, EVERY)
                .unwrap()
                .qp
        };
        assert_eq!((qp(0), qp(30), qp(200)), (1, 30, 51));
    }

    #[test]
    fn presets_run_from_the_fastest_level_to_the_best() {
        use QualityPreset::{Balanced, Fast, HighQuality, Placebo, UltraFast};
        let presets = [UltraFast, Fast, Balanced, HighQuality, Placebo];
        assert_eq!(
            presets.map(|preset| quality_level(preset, 7, false)),
            [Some(7), Some(6), Some(4), Some(2), Some(1)],
            "Intel's seven levels"
        );
        assert_eq!(
            presets.map(|preset| quality_level(preset, 32, true)),
            [Some(1), Some(1), Some(3), Some(5), Some(5)]
        );
        assert_eq!(quality_level(Balanced, 1, false), None);
        assert_eq!(quality_level(Balanced, 0, true), None);
    }
}
