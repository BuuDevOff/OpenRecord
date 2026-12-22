//! The video encoder settings of Settings > Output as the preferences
//! file stores them (ADR-0245, ADR-0263): the field `output_video`,
//! added in version 23.

use openrecord_application::ports::encoding::{QualityPreset, RateControlModeKind};
use openrecord_application::services::encoder_settings::output::OutputVideoSettings;
use serde::{Deserialize, Serialize};

use super::{name_of, value_of, DecodeError};

/// The settings as stored: names for the rate control and the preset,
/// bitrates in kbit/s, the keyframe interval in seconds.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredOutputVideo {
    rate_control: String,
    bitrate_kbps: u32,
    peak_kbps: u32,
    quality: u8,
    keyframe_seconds: u32,
    b_frames: u8,
    low_latency: bool,
    preset: String,
}

/// The names the rate controls are stored as.
const RATE_CONTROLS: [(RateControlModeKind, &str); 4] = [
    (RateControlModeKind::Cbr, "cbr"),
    (RateControlModeKind::Vbr, "vbr"),
    (RateControlModeKind::Cq, "cq"),
    (RateControlModeKind::Cqp, "cqp"),
];

/// The names the quality presets are stored as.
const PRESETS: [(QualityPreset, &str); 5] = [
    (QualityPreset::UltraFast, "ultra_fast"),
    (QualityPreset::Fast, "fast"),
    (QualityPreset::Balanced, "balanced"),
    (QualityPreset::HighQuality, "high_quality"),
    (QualityPreset::Placebo, "placebo"),
];

/// `settings` as stored.
pub(super) fn encode_output_video(settings: &OutputVideoSettings) -> StoredOutputVideo {
    StoredOutputVideo {
        rate_control: name_of(&RATE_CONTROLS, settings.rate_control).to_owned(),
        bitrate_kbps: settings.bitrate_kbps,
        peak_kbps: settings.peak_kbps,
        quality: settings.quality,
        keyframe_seconds: settings.keyframe_seconds,
        b_frames: settings.b_frames,
        low_latency: settings.low_latency,
        preset: name_of(&PRESETS, settings.preset).to_owned(),
    }
}

/// The settings `stored` holds, `None` when nothing is stored. An unknown
/// name, or settings that are not [valid](OutputVideoSettings::is_valid),
/// make the file corrupt, like every other field.
pub(super) fn decode_output_video(
    stored: Option<&StoredOutputVideo>,
) -> Result<Option<OutputVideoSettings>, DecodeError> {
    stored.map(decode_stored).transpose()
}

fn decode_stored(stored: &StoredOutputVideo) -> Result<OutputVideoSettings, DecodeError> {
    let settings = OutputVideoSettings {
        rate_control: value_of(&RATE_CONTROLS, &stored.rate_control)?,
        bitrate_kbps: stored.bitrate_kbps,
        peak_kbps: stored.peak_kbps,
        quality: stored.quality,
        keyframe_seconds: stored.keyframe_seconds,
        b_frames: stored.b_frames,
        low_latency: stored.low_latency,
        preset: value_of(&PRESETS, &stored.preset)?,
    };
    if settings.is_valid() {
        Ok(settings)
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> OutputVideoSettings {
        OutputVideoSettings {
            rate_control: RateControlModeKind::Vbr,
            bitrate_kbps: 4_500,
            peak_kbps: 9_000,
            quality: 30,
            keyframe_seconds: 4,
            b_frames: 2,
            low_latency: false,
            preset: QualityPreset::HighQuality,
        }
    }

    #[test]
    fn every_rate_control_and_preset_reads_back_as_written() {
        for (kind, _) in RATE_CONTROLS {
            for (preset, _) in PRESETS {
                let kept = OutputVideoSettings {
                    rate_control: kind,
                    preset,
                    ..settings()
                };
                let read = decode_output_video(Some(&encode_output_video(&kept))).unwrap();
                assert_eq!(read, Some(kept));
            }
        }
    }

    #[test]
    fn nothing_stored_reads_as_none() {
        assert_eq!(decode_output_video(None), Ok(None));
    }

    #[test]
    fn unknown_names_and_invalid_settings_are_corrupt() {
        let mut stored = encode_output_video(&settings());
        stored.rate_control = "abr".to_owned();
        assert!(matches!(
            decode_output_video(Some(&stored)),
            Err(DecodeError::Corrupt)
        ));
        let mut stored = encode_output_video(&settings());
        stored.preset = "medium".to_owned();
        assert!(matches!(
            decode_output_video(Some(&stored)),
            Err(DecodeError::Corrupt)
        ));
        for broken in [
            OutputVideoSettings {
                bitrate_kbps: 0,
                ..settings()
            },
            OutputVideoSettings {
                keyframe_seconds: 0,
                ..settings()
            },
            OutputVideoSettings {
                keyframe_seconds: 61,
                ..settings()
            },
            OutputVideoSettings {
                quality: 52,
                ..settings()
            },
        ] {
            let stored = encode_output_video(&broken);
            assert!(
                matches!(
                    decode_output_video(Some(&stored)),
                    Err(DecodeError::Corrupt)
                ),
                "{broken:?}"
            );
        }
    }
}
