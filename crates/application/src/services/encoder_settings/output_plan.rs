//! The saved Settings > Output encoder settings as the encoder an output
//! opens (`TASK.md` 7.3, ADR-0263).
//!
//! The Output page keeps one set of settings (ADR-0245) for the encoder
//! Record and Go Live open. [`OutputEncoder::config`] turns them into the
//! [`VideoEncoderConfig`] of one output:
//!
//! - The saved settings are first [fitted](OutputVideoSettings::fit) to
//!   the encoder in use at the frame rate it is fed, and every field the
//!   fit changed is named ([`OutputEncoder::fitted`]), so settings kept on
//!   another encoder never reach this one as they were and the log says
//!   which.
//! - A recording takes the picked rate control as it is.
//! - A stream always runs at a bitrate: a picked constant or variable
//!   bitrate, held to the lowest limit its destinations' platforms
//!   document; a picked constant quality or QP streams at a constant
//!   bitrate of the saved bitrate (a variable one with that peak where the
//!   encoder offers no constant bitrate), held the same way.
//!
//! [`OutputEncoderSource`] is how the composition root names the encoder
//! to the Output page without probing a GPU at startup: it answers once
//! the encoder is known, `None` before.

use super::encoder_choice::EncoderChoice;
use super::output::{
    EncoderControls, OutputEncoder, OutputField, OutputVideoSettings, CBR_BUFFER_MS,
};
use super::program_facts::ProgramFacts;
use super::{video_setting_refusals, SettingRefusal};
use openrecord_media_core::FrameRate;

use crate::ports::encoding::{RateControlMode, RateControlModeKind, VideoEncoderConfig};
use crate::services::program_output::ProgramRate;
use crate::services::software_encoding::SoftwareEncoding;

#[cfg(test)]
mod tests;

/// Where the Output page learns which encoder it sets.
pub trait OutputEncoderSource: Send + Sync {
    /// The encoder Record and Go Live open now, at the frame rate it is
    /// fed; `None` while it is not known yet or there is none. Called
    /// while the page is drawn: never waits, never probes.
    fn output_encoder(&self) -> Option<OutputEncoder>;

    /// What Record and Go Live do on the video path in use, for the
    /// sentences of Settings that depend on it (ADR-0292); `None` while
    /// it is not known, or where nothing records. Never waits.
    fn program_facts(&self) -> Option<ProgramFacts> {
        None
    }

    /// The encoder Record and Go Live open and why each one before it is
    /// not used, for the Output page (ADR-0330); `None` while it is not
    /// known, or where nothing records. Never waits.
    fn encoder_choice(&self) -> Option<EncoderChoice> {
        None
    }

    /// How Record and Go Live encode on the processor (ADR-0349); `None`
    /// where an encoder of a graphics card is used, or while it is not
    /// known. Never waits.
    fn software_encoding(&self) -> Option<SoftwareEncoding> {
        None
    }

    /// The frame rate a canvas of `canvas` is encoded at by the encoder in
    /// use: its own while none is known, and with every encoder that keeps
    /// up with it. Never waits, never probes: the previews ask while they
    /// draw (ADR-0372).
    fn encoded_rate(&self, canvas: FrameRate) -> FrameRate {
        canvas
    }

    /// Whether this computer has an encoder for recordings in VP9
    /// (ADR-0343); `None` while it is not known. Never waits: the first
    /// call may start looking for one.
    fn records_vp9(&self) -> Option<bool> {
        None
    }

    /// Whether the graphics card that records encodes AV1 (ADR-0360);
    /// `None` while it is not known. Never waits: the first call may start
    /// looking.
    fn records_av1(&self) -> Option<bool> {
        Some(false)
    }
}

/// No encoder is named: the in-memory services, and systems that record
/// nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOutputEncoder;

impl OutputEncoderSource for NoOutputEncoder {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }
}

impl OutputEncoderSource for OutputEncoder {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        Some(self.clone())
    }
}

/// The rate control of `settings` for an output started at `rate` on the
/// encoder of `controls` (see the module documentation).
#[must_use]
pub fn rate_control_for(
    settings: &OutputVideoSettings,
    controls: &EncoderControls,
    rate: ProgramRate,
) -> RateControlMode {
    let ProgramRate::Stream { max_kbps } = rate else {
        return settings.rate_control_mode();
    };
    let cap = |kbps: u32| max_kbps.map_or(kbps, |max| kbps.min(max)).max(1);
    match settings.rate_control {
        RateControlModeKind::Vbr => {
            let peak = cap(settings.peak_kbps);
            RateControlMode::VariableBitrate {
                average_kbps: cap(settings.bitrate_kbps).min(peak),
                max_kbps: peak,
            }
        }
        RateControlModeKind::Cbr => constant_bitrate(cap(settings.bitrate_kbps)),
        RateControlModeKind::Cq | RateControlModeKind::Cqp => {
            let kbps = cap(settings.bitrate_kbps);
            if controls.offers(RateControlModeKind::Cbr)
                || !controls.offers(RateControlModeKind::Vbr)
            {
                constant_bitrate(kbps)
            } else {
                RateControlMode::VariableBitrate {
                    average_kbps: kbps,
                    max_kbps: kbps,
                }
            }
        }
    }
}

const fn constant_bitrate(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: CBR_BUFFER_MS,
    }
}

impl OutputEncoder {
    /// `saved` [fitted](OutputVideoSettings::fit) to this encoder, and
    /// the fields the fit changed, in the order of [`OutputField`].
    #[must_use]
    pub fn fitted(&self, saved: OutputVideoSettings) -> (OutputVideoSettings, Vec<OutputField>) {
        let fitted = saved.fit(&self.controls, self.frame_rate);
        let changed = [
            (
                OutputField::RateControl,
                fitted.rate_control != saved.rate_control,
            ),
            (
                OutputField::Bitrate,
                fitted.bitrate_kbps != saved.bitrate_kbps,
            ),
            (OutputField::Peak, fitted.peak_kbps != saved.peak_kbps),
            (OutputField::Quality, fitted.quality != saved.quality),
            (
                OutputField::KeyframeInterval,
                fitted.keyframe_seconds != saved.keyframe_seconds,
            ),
            (OutputField::BFrames, fitted.b_frames != saved.b_frames),
        ]
        .into_iter()
        .filter_map(|(field, changed)| changed.then_some(field))
        .collect();
        (fitted, changed)
    }

    /// The config an output started at `rate` opens this encoder with:
    /// `base` (its codec, picture, frame rate and scene-cut detection)
    /// with `settings`, which the caller [fitted](Self::fitted), and the
    /// rate control of [`rate_control_for`].
    #[must_use]
    pub fn config(
        &self,
        settings: &OutputVideoSettings,
        base: &VideoEncoderConfig,
        rate: ProgramRate,
    ) -> VideoEncoderConfig {
        VideoEncoderConfig {
            rate_control: rate_control_for(settings, &self.controls, rate),
            ..settings.apply(base)
        }
    }

    /// Every setting of `config` this encoder refuses, each named
    /// ([`SettingRefusal`] says which and why); empty when it takes it.
    #[must_use]
    pub fn refusals(&self, config: &VideoEncoderConfig) -> Vec<SettingRefusal> {
        video_setting_refusals(&self.controls.descriptor, &self.controls.limits, config)
    }
}
