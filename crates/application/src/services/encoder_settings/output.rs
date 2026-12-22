//! The video encoder settings a user picks on Settings > Output
//! (`TASK.md` 7.3, ADR-0245).
//!
//! - [`EncoderControls`] is the model of one backend: the rate controls it
//!   offers, its bounds ([`EncoderLimits`]), how many B-frames it reorders
//!   and the native parameters each [`QualityPreset`] maps to. Each
//!   adapter crate builds its own; the page offers only what the backend
//!   takes.
//! - [`OutputVideoSettings`] is what the user picked: a rate control with
//!   its bitrate, peak or quality, a keyframe interval in seconds,
//!   B-frames, a low-latency switch and a preset. [`apply`] writes them
//!   into a [`VideoEncoderConfig`].
//! - [`OutputForm`] holds the fields as typed. [`OutputForm::check`] names
//!   the field of every problem, so the page validates while typing and
//!   never hands the encoder settings its backend refuses.
//!
//! A form that passes its check gives settings that the backend's own
//! check ([`video_setting_refusals`]) takes, for any picture the backend
//! takes; the tests check it over every rate control, preset and bound.
//!
//! [`apply`]: OutputVideoSettings::apply
//! [`video_setting_refusals`]: super::video_setting_refusals

use std::fmt;

use openrecord_media_core::FrameRate;

use super::{EncoderLimits, MAX_QP, MAX_QUALITY};
use crate::ports::encoding::{
    BackendDescriptor, GopConfig, LatencyMode, QualityPreset, RateControlMode, RateControlModeKind,
    VideoEncoderConfig,
};

#[cfg(test)]
mod tests;

/// The presets, from the fastest to the best.
pub const PRESETS: [QualityPreset; 5] = [
    QualityPreset::UltraFast,
    QualityPreset::Fast,
    QualityPreset::Balanced,
    QualityPreset::HighQuality,
    QualityPreset::Placebo,
];

/// The buffer of a constant bitrate, in milliseconds: one second, what
/// streaming platforms ask for and what Go Live already uses.
pub const CBR_BUFFER_MS: u32 = 1_000;

/// The longest keyframe interval the page offers, in seconds.
pub const MAX_KEYFRAME_SECONDS: u32 = 60;

/// What one backend lets a user set.
#[derive(Debug, Clone)]
pub struct EncoderControls {
    /// The backend's capability matrix.
    pub descriptor: BackendDescriptor,
    /// Its bounds beyond the matrix.
    pub limits: EncoderLimits,
    /// The most consecutive B-frames it reorders; read as 0 when the
    /// descriptor says it reorders none.
    pub max_b_frames: u8,
    /// The native parameters of each preset, in the order of [`PRESETS`],
    /// as the backend names them ("speed 7", "P4").
    pub presets: [(QualityPreset, String); 5],
}

impl EncoderControls {
    /// Whether the backend offers `kind`.
    #[must_use]
    pub fn offers(&self, kind: RateControlModeKind) -> bool {
        self.descriptor.supports_rate_control(kind)
    }

    /// The rate controls offered, in the port's order: constant bitrate,
    /// variable bitrate, constant quality, constant QP.
    #[must_use]
    pub fn rate_controls(&self) -> Vec<RateControlModeKind> {
        [
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ]
        .into_iter()
        .filter(|kind| self.offers(*kind))
        .collect()
    }

    /// The most B-frames the backend takes: 0 when it reorders none.
    #[must_use]
    pub fn b_frames(&self) -> u8 {
        if self.descriptor.supports_b_frames {
            self.max_b_frames
        } else {
            0
        }
    }

    /// The native parameters `preset` maps to on this backend.
    #[must_use]
    pub fn preset_parameters(&self, preset: QualityPreset) -> &str {
        self.presets
            .iter()
            .find(|(each, _)| *each == preset)
            .map_or("", |(_, parameters)| parameters.as_str())
    }

    /// The highest bitrate the page offers, in kbit/s.
    #[must_use]
    pub fn max_bitrate_kbps(&self) -> u32 {
        self.limits.max_bitrate_kbps
    }

    /// The longest keyframe interval at `rate`, in whole seconds, at most
    /// [`MAX_KEYFRAME_SECONDS`]; 0 when not even one second fits.
    #[must_use]
    pub fn max_keyframe_seconds(&self, rate: FrameRate) -> u32 {
        if !rate.is_valid() {
            return 0;
        }
        let per_second = u64::from(rate.num).div_ceil(u64::from(rate.den));
        let seconds = u64::from(self.limits.max_keyframe_interval) / per_second.max(1);
        u32::try_from(seconds.min(u64::from(MAX_KEYFRAME_SECONDS))).unwrap_or(MAX_KEYFRAME_SECONDS)
    }
}

/// The encoder the Output page sets: the controls of the backend the
/// recorder and Go Live open, at the frame rate it is fed.
#[derive(Debug, Clone)]
pub struct OutputEncoder {
    /// What the backend offers.
    pub controls: EncoderControls,
    /// The frame rate of the pictures it encodes, which turns the
    /// keyframe interval into frames.
    pub frame_rate: FrameRate,
}

impl OutputEncoder {
    /// The settings to show and to open the encoder with: `saved`
    /// [fitted](OutputVideoSettings::fit) to this encoder, or its
    /// [stream default](OutputVideoSettings::stream_default). Settings
    /// saved on another encoder (B-frames on NVENC, then rav1e after a
    /// driver change) never reach this one as they were.
    #[must_use]
    pub fn settings_or_default(&self, saved: Option<OutputVideoSettings>) -> OutputVideoSettings {
        saved.map_or_else(
            || OutputVideoSettings::stream_default(&self.controls),
            |saved| saved.fit(&self.controls, self.frame_rate),
        )
    }

    /// [`OutputForm::check`] on this encoder.
    ///
    /// # Errors
    ///
    /// Every field problem, each naming its field.
    pub fn check(
        &self,
        form: &OutputForm,
        saved: &OutputVideoSettings,
    ) -> Result<OutputVideoSettings, Vec<FieldProblem>> {
        form.check(&self.controls, self.frame_rate, saved)
    }
}

/// The video encoder settings a user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OutputVideoSettings {
    /// The rate control.
    pub rate_control: RateControlModeKind,
    /// The bitrate of a constant bitrate, the average of a variable one,
    /// in kbit/s.
    pub bitrate_kbps: u32,
    /// The peak of a variable bitrate, in kbit/s.
    pub peak_kbps: u32,
    /// The constant quality or QP, 0 (best) to 51.
    pub quality: u8,
    /// Seconds from one keyframe to the next.
    pub keyframe_seconds: u32,
    /// Consecutive B-frames; 0 turns them off.
    pub b_frames: u8,
    /// Low latency: the encoder looks ahead as little as it can
    /// ([`LatencyMode::LowLatency`]); off, it looks ahead as its preset
    /// does ([`LatencyMode::Balanced`]).
    pub low_latency: bool,
    /// The speed and quality preset.
    pub preset: QualityPreset,
}

impl OutputVideoSettings {
    /// Stream settings every backend here takes: a constant bitrate of
    /// 6000 kbit/s (or a variable one with that peak where constant is not
    /// offered), a keyframe every 2 seconds, no B-frames, low latency and
    /// the balanced preset. The quality fields hold 23, the H.264 CRF
    /// default, for a switch to constant quality.
    #[must_use]
    pub fn stream_default(controls: &EncoderControls) -> Self {
        let rate_control = [
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ]
        .into_iter()
        .find(|kind| controls.offers(*kind))
        .unwrap_or(RateControlModeKind::Cbr);
        let bitrate_kbps = 6_000.min(controls.max_bitrate_kbps()).max(1);
        Self {
            rate_control,
            bitrate_kbps,
            peak_kbps: bitrate_kbps,
            quality: 23,
            keyframe_seconds: 2,
            b_frames: 0,
            low_latency: true,
            preset: QualityPreset::Balanced,
        }
    }

    /// Whether these settings hold on some backend, whatever it offers:
    /// a bitrate and a peak above zero, a quality of at most 51 and a
    /// keyframe interval of 1 to [`MAX_KEYFRAME_SECONDS`]. Kept settings
    /// are never otherwise; what one backend takes is
    /// [`OutputForm::check`]'s.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.bitrate_kbps > 0
            && self.peak_kbps > 0
            && self.quality <= MAX_QUALITY.max(MAX_QP)
            && (1..=MAX_KEYFRAME_SECONDS).contains(&self.keyframe_seconds)
    }

    /// These settings brought within what `controls` take at `rate`: a
    /// rate control it does not offer becomes its stream default's, the
    /// bitrate and peak are held from 1 to its highest with the peak at
    /// least the bitrate, the quality at most 51, the keyframe interval
    /// from 1 s to its longest and the B-frames to its count. Settings it
    /// takes come back unchanged.
    #[must_use]
    pub fn fit(&self, controls: &EncoderControls, rate: FrameRate) -> Self {
        let max_kbps = controls.max_bitrate_kbps().max(1);
        let bitrate_kbps = self.bitrate_kbps.clamp(1, max_kbps);
        Self {
            rate_control: if controls.offers(self.rate_control) {
                self.rate_control
            } else {
                Self::stream_default(controls).rate_control
            },
            bitrate_kbps,
            peak_kbps: self.peak_kbps.clamp(bitrate_kbps, max_kbps),
            quality: self.quality.min(MAX_QUALITY.min(MAX_QP)),
            keyframe_seconds: self
                .keyframe_seconds
                .clamp(1, controls.max_keyframe_seconds(rate).max(1)),
            b_frames: self.b_frames.min(controls.b_frames()),
            ..*self
        }
    }

    /// The port's rate control for these settings.
    #[must_use]
    pub fn rate_control_mode(&self) -> RateControlMode {
        match self.rate_control {
            RateControlModeKind::Cbr => RateControlMode::ConstantBitrate {
                bitrate_kbps: self.bitrate_kbps,
                buffer_ms: CBR_BUFFER_MS,
            },
            RateControlModeKind::Vbr => RateControlMode::VariableBitrate {
                average_kbps: self.bitrate_kbps,
                max_kbps: self.peak_kbps,
            },
            RateControlModeKind::Cq => RateControlMode::ConstantQuality {
                quality: self.quality,
            },
            RateControlModeKind::Cqp => RateControlMode::ConstantQuantization { qp: self.quality },
        }
    }

    /// The latency mode of the low-latency switch.
    #[must_use]
    pub const fn latency(&self) -> LatencyMode {
        if self.low_latency {
            LatencyMode::LowLatency
        } else {
            LatencyMode::Balanced
        }
    }

    /// Frames from one keyframe to the next at `rate`, rounded up.
    #[must_use]
    pub fn keyframe_interval_frames(&self, rate: FrameRate) -> u32 {
        if !rate.is_valid() {
            return 0;
        }
        let frames =
            (u64::from(self.keyframe_seconds) * u64::from(rate.num)).div_ceil(u64::from(rate.den));
        u32::try_from(frames).unwrap_or(u32::MAX)
    }

    /// `base` with these settings: its rate control, keyframe interval at
    /// its frame rate, B-frames, preset and latency. The codec, picture
    /// and scene-cut detection stay `base`'s.
    #[must_use]
    pub fn apply(&self, base: &VideoEncoderConfig) -> VideoEncoderConfig {
        VideoEncoderConfig {
            rate_control: self.rate_control_mode(),
            gop: GopConfig {
                keyframe_interval_frames: self.keyframe_interval_frames(base.frame_rate),
                max_b_frames: self.b_frames,
                scene_cut_detection: base.gop.scene_cut_detection,
            },
            preset: self.preset,
            latency: self.latency(),
            ..base.clone()
        }
    }
}

/// A field of the Output page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputField {
    /// The rate control.
    RateControl,
    /// The bitrate (constant) or average (variable).
    Bitrate,
    /// The peak of a variable bitrate.
    Peak,
    /// The constant quality or QP.
    Quality,
    /// The keyframe interval, in seconds.
    KeyframeInterval,
    /// The B-frames.
    BFrames,
}

/// What is wrong with a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldIssue {
    /// Nothing typed.
    Empty,
    /// Not a whole number.
    NotANumber,
    /// A number outside `min..=max`.
    OutOfRange {
        /// The smallest value taken.
        min: u32,
        /// The largest value taken.
        max: u32,
    },
    /// The backend does not offer this rate control.
    NotOffered,
    /// The peak is below the average.
    PeakBelowAverage,
}

/// One field and what is wrong with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldProblem {
    /// The field.
    pub field: OutputField,
    /// What is wrong.
    pub issue: FieldIssue,
}

impl fmt::Display for FieldProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let field = match self.field {
            OutputField::RateControl => "rate control",
            OutputField::Bitrate => "bitrate",
            OutputField::Peak => "peak bitrate",
            OutputField::Quality => "quality",
            OutputField::KeyframeInterval => "keyframe interval",
            OutputField::BFrames => "B-frames",
        };
        match self.issue {
            FieldIssue::Empty => write!(f, "the {field} is empty"),
            FieldIssue::NotANumber => write!(f, "the {field} is not a whole number"),
            FieldIssue::OutOfRange { min, max } => {
                write!(f, "the {field} must be from {min} to {max}")
            }
            FieldIssue::NotOffered => write!(f, "this encoder does not offer that {field}"),
            FieldIssue::PeakBelowAverage => write!(f, "the {field} is below the average"),
        }
    }
}

/// The Output page's fields as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputForm {
    /// The rate control picked.
    pub rate_control: RateControlModeKind,
    /// The preset picked.
    pub preset: QualityPreset,
    /// The low-latency switch.
    pub low_latency: bool,
    /// The bitrate or average, in kbit/s.
    pub bitrate: String,
    /// The peak, in kbit/s.
    pub peak: String,
    /// The constant quality or QP.
    pub quality: String,
    /// The keyframe interval, in seconds.
    pub keyframe_seconds: String,
    /// The B-frames.
    pub b_frames: String,
}

/// Parse `text` as a whole number in `min..=max`.
fn number(text: &str, min: u32, max: u32) -> Result<u32, FieldIssue> {
    let text = text.trim();
    if text.is_empty() {
        return Err(FieldIssue::Empty);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(FieldIssue::NotANumber);
    }
    match text.parse::<u32>() {
        Ok(value) if (min..=max).contains(&value) => Ok(value),
        // Digits only: a parse failure is a number too large for u32.
        _ => Err(FieldIssue::OutOfRange { min, max }),
    }
}

/// The value of a field, or `keep` after noting its problem.
fn read(
    problems: &mut Vec<FieldProblem>,
    field: OutputField,
    value: Result<u32, FieldIssue>,
    keep: u32,
) -> u32 {
    value.unwrap_or_else(|issue| {
        problems.push(FieldProblem { field, issue });
        keep
    })
}

impl OutputForm {
    /// The fields of `settings`.
    #[must_use]
    pub fn from_settings(settings: &OutputVideoSettings) -> Self {
        Self {
            rate_control: settings.rate_control,
            preset: settings.preset,
            low_latency: settings.low_latency,
            bitrate: settings.bitrate_kbps.to_string(),
            peak: settings.peak_kbps.to_string(),
            quality: settings.quality.to_string(),
            keyframe_seconds: settings.keyframe_seconds.to_string(),
            b_frames: settings.b_frames.to_string(),
        }
    }

    /// The settings these fields give on the backend of `controls` at
    /// `rate`, or every problem, in the order of [`OutputField`].
    ///
    /// Only the fields of the picked rate control are checked: the
    /// bitrate for a constant bitrate, the bitrate and peak for a variable
    /// one, the quality otherwise. The others keep `saved`'s values, so a
    /// half-typed bitrate does not stop a switch to constant quality.
    ///
    /// # Errors
    ///
    /// Every field problem, each naming its field.
    pub fn check(
        &self,
        controls: &EncoderControls,
        rate: FrameRate,
        saved: &OutputVideoSettings,
    ) -> Result<OutputVideoSettings, Vec<FieldProblem>> {
        let mut problems = Vec::new();
        let kind = self.rate_control;
        if !controls.offers(kind) {
            problems.push(FieldProblem {
                field: OutputField::RateControl,
                issue: FieldIssue::NotOffered,
            });
        }
        let max_kbps = controls.max_bitrate_kbps();
        let bitrated = matches!(kind, RateControlModeKind::Cbr | RateControlModeKind::Vbr);
        let bitrate = if bitrated {
            read(
                &mut problems,
                OutputField::Bitrate,
                number(&self.bitrate, 1, max_kbps),
                saved.bitrate_kbps,
            )
        } else {
            saved.bitrate_kbps
        };
        let peak = if kind == RateControlModeKind::Vbr {
            match number(&self.peak, 1, max_kbps) {
                Ok(peak) if peak < bitrate => {
                    problems.push(FieldProblem {
                        field: OutputField::Peak,
                        issue: FieldIssue::PeakBelowAverage,
                    });
                    peak
                }
                value => read(&mut problems, OutputField::Peak, value, saved.peak_kbps),
            }
        } else {
            saved.peak_kbps
        };
        let quality = if bitrated {
            u32::from(saved.quality)
        } else {
            let max = u32::from(if kind == RateControlModeKind::Cq {
                MAX_QUALITY
            } else {
                MAX_QP
            });
            read(
                &mut problems,
                OutputField::Quality,
                number(&self.quality, 0, max),
                u32::from(saved.quality),
            )
        };
        let keyframe_seconds = read(
            &mut problems,
            OutputField::KeyframeInterval,
            number(
                &self.keyframe_seconds,
                1,
                controls.max_keyframe_seconds(rate),
            ),
            saved.keyframe_seconds,
        );
        let b_frames = read(
            &mut problems,
            OutputField::BFrames,
            number(&self.b_frames, 0, u32::from(controls.b_frames())),
            u32::from(saved.b_frames),
        );
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(OutputVideoSettings {
            rate_control: kind,
            bitrate_kbps: bitrate,
            peak_kbps: peak,
            quality: u8::try_from(quality).unwrap_or(saved.quality),
            keyframe_seconds,
            b_frames: u8::try_from(b_frames).unwrap_or(saved.b_frames),
            low_latency: self.low_latency,
            preset: self.preset,
        })
    }
}
