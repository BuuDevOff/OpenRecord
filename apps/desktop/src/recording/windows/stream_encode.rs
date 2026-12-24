//! A stream with an encode of its own (TASK.md 9.4b, ADR-0321): a
//! [`WindowsProgram`] of one canvas beside the program, whose encoder
//! makes what the stream's destinations ask for: another codec, a lower
//! frame rate, the bitrate chosen, their mixes in another bitrate or in
//! mono.
//!
//! HEVC comes from NVENC, or the GPU's Media Foundation encoder, when the
//! GPU makes it, and AV1 from NVENC on a card that makes it (ADR-0360).
//! On the others AV1 comes from rav1e, which then composes the canvas on
//! the same device and reads it back.

use std::sync::Arc;

use openrecord_application::ports::encoding::{RateControlMode, VideoCodec};
use openrecord_application::services::multi_canvas::{StreamEncode, StreamLauncherFactory};
use openrecord_application::services::program_output::{ProgramPlan, ProgramRate};
use openrecord_domain::canvas::ConfiguredCanvas;

use super::super::plan::VideoPath;
use super::prepared::{PreparedSlot, SceneDevice};
use super::{EncoderChoice, Prepared, SceneShape, WindowsProgram};

/// The codecs a stream can have on `prepared`'s computer, the program's
/// own first.
pub(super) fn codecs(prepared: &Prepared) -> Vec<VideoCodec> {
    match prepared.path {
        VideoPath::SoftwareAv1 => vec![VideoCodec::Av1],
        // Windows' software HEVC encoder is not offered: how large and
        // fast a canvas it keeps up with was not measured.
        VideoPath::MediaFoundationH264 { hardware: false } => {
            vec![VideoCodec::H264, VideoCodec::Av1]
        }
        VideoPath::NvencH264 | VideoPath::MediaFoundationH264 { hardware: true } => {
            let hevc = prepared
                .encoder
                .as_ref()
                .is_some_and(|found| found.descriptor.supports_video_codec(VideoCodec::Hevc));
            let mut codecs = vec![VideoCodec::H264];
            codecs.extend(hevc.then_some(VideoCodec::Hevc));
            codecs.push(VideoCodec::Av1);
            codecs
        }
    }
}

impl WindowsProgram {
    /// A program composing `canvas` beside this one for a stream encoded
    /// as `encode`; `None` when this computer composes no scene.
    fn streaming(&self, canvas: &ConfiguredCanvas, encode: &StreamEncode) -> Option<Self> {
        let mut stream = self.beside(canvas)?;
        stream.encode = Some(*encode);
        let prepared = self.prepared();
        if encode.codec == Some(VideoCodec::Av1)
            && prepared.path != VideoPath::SoftwareAv1
            && !prepared.encodes_av1()
        {
            // rav1e, the canvas composed where the program's captures are.
            stream.choice = EncoderChoice::Software;
            stream.prepared = PreparedSlot::default();
            stream.prepared.serves(self.prepared.card());
            stream.prepared.keep(Prepared {
                path: VideoPath::SoftwareAv1,
                device: None,
                display: prepared.display,
                encoder: None,
                passed: Vec::new(),
                scene_device: prepared
                    .device
                    .as_ref()
                    .map_or_else(SceneDevice::default, |device| {
                        SceneDevice::holding(Arc::clone(device))
                    }),
            });
        }
        Some(stream)
    }

    /// `shape` at the frame rate the stream asks for, when it is lower.
    pub(super) fn slowed(&self, shape: SceneShape) -> SceneShape {
        match self.encode.and_then(|encode| encode.frame_rate) {
            Some(frame_rate) if shape.frame_rate.exceeds(frame_rate) => SceneShape {
                frame_rate,
                ..shape
            },
            _ => shape,
        }
    }

    /// `plan` for an output at `rate`, in the codec the stream asks for,
    /// given the saved settings by `settle`, then at the bitrate it asks
    /// for.
    ///
    /// # Errors
    ///
    /// As `settle`.
    pub(super) fn own_encode(
        &self,
        path: VideoPath,
        mut plan: ProgramPlan,
        settle: impl FnOnce(ProgramPlan) -> Result<ProgramPlan, String>,
        rate: ProgramRate,
    ) -> Result<ProgramPlan, String> {
        if let Some(codec) = self.encode.and_then(|encode| encode.codec) {
            plan.encoder.codec = codec;
        }
        let mut plan = settle(plan)?;
        plan.encoder.rate_control = self.own_rate(path, plan.encoder.rate_control, rate);
        Ok(plan)
    }

    /// `mode`, a stream's rate control at `rate`, at the bitrate the
    /// stream asks for: a bitrate chosen for a destination is streamed,
    /// not only a limit to the one the program would choose. rav1e takes
    /// it as a limit to its own, which is what it keeps up with.
    pub(super) fn own_rate(
        &self,
        path: VideoPath,
        mode: RateControlMode,
        rate: ProgramRate,
    ) -> RateControlMode {
        let ProgramRate::Stream { max_kbps } = rate else {
            return mode;
        };
        let Some(chosen) = self.encode.and_then(|encode| encode.video_kbps) else {
            return mode;
        };
        // Lowered while live, `max_kbps` is what is left.
        let kbps = max_kbps.map_or(chosen, |max| max.min(chosen));
        if path == VideoPath::SoftwareAv1 {
            return mode;
        }
        match mode {
            RateControlMode::ConstantBitrate { buffer_ms, .. } => {
                RateControlMode::ConstantBitrate {
                    bitrate_kbps: kbps,
                    buffer_ms,
                }
            }
            RateControlMode::VariableBitrate { .. } => RateControlMode::VariableBitrate {
                average_kbps: kbps,
                max_kbps: kbps,
            },
            other => other,
        }
    }
}

/// Makes, for each stream with an encode of its own, a program beside
/// `program`.
#[must_use]
pub fn stream_launchers(program: Arc<WindowsProgram>) -> StreamLauncherFactory<WindowsProgram> {
    Arc::new(move |canvas: &ConfiguredCanvas, encode: &StreamEncode| {
        program.streaming(canvas, encode).map(Arc::new)
    })
}
