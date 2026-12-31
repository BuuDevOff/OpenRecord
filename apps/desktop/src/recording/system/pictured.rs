//! A recording of a source (ADR-0465): a [`SystemProgram`] beside the
//! program, of one picture whatever is on air, encoded as its own profile
//! says.
//!
//! It runs on the program's device and opens its displays and windows
//! through the ports the canvases share, so that a source another output
//! shows is captured once and its textures are read by both. Its encoder and
//! its settings are its own: the settings of Settings > Output are the main
//! recording's and the stream's.
//!
//! It never falls back: neither to the display when its picture is gone, nor
//! to another encoder when its own does not open. It says why and does not
//! start, and nothing is remembered of it for the program, whose encoder
//! stays the one it was.

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{RateControlMode, RateControlModeKind, VideoCodec};
use openrecord_application::services::encoder_settings::output::{EncoderControls, OutputEncoder};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::program_output::{ProgramPlan, ProgramRate};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_recordings::CaptureRates;
use openrecord_domain::canvas::ConfiguredCanvas;
use openrecord_domain::scene::LayerOutput;
use openrecord_domain::source_recording::{EncoderPlace, SourceRate, SourceTarget, SourceVideo};
use openrecord_domain::stream::profile::StreamCodec;
use openrecord_media_core::{ColorSpace, PixelFormat};
use tracing::{info, warn};

use super::super::plan::VideoPath;
use super::canvases::saved_set;
use super::encoder_fallback::NotReady;
use super::output_settings::{path_controls, SETTING_REFUSED};
use super::{system_encoder, Prepared, SceneShape, SystemProgram};

#[cfg(test)]
mod tests;

/// Why a source is not recorded where no scene is composed.
pub const NOT_COMPOSED: &str = "This computer cannot compose the picture of a source.";

/// Why it does not start once what it shows was removed.
pub const TARGET_GONE: &str = "What it records is not in the scenes any more.";

/// Why it does not start while its canvas is off.
pub const CANVAS_OFF: &str = "Its canvas is turned off or was removed.";

/// Why it does not start while its canvas shows nothing.
pub const CANVAS_EMPTY: &str = "No scene is on air on its canvas.";

/// Why an encoder of the graphics card did not open for it.
pub const CARD_REFUSED: &str = "The graphics card did not open an encoder for it: stop another \
                                output, or have the processor encode it.";

/// Why one of the processor did not.
pub const PROCESSOR_REFUSED: &str = "The encoder of the processor did not open.";

/// Why a codec cannot be had on this computer.
pub const CODEC_MISSING: &str = "This computer has no encoder for its codec: choose another.";

/// Said while it is encoded smaller or slower than it was asked.
pub const MADE_SMALLER: &str =
    "AV1 on the processor is recorded smaller, at 30 pictures a second at most.";

/// What makes a program one of a source.
pub(super) struct Pictured {
    /// The picture shown whatever is on air; `None` for a canvas, whose
    /// Program is.
    fixed: Option<FollowedProgram>,
    video: SourceVideo,
    /// Whether it opens the recorded tracks.
    pub(super) sound: bool,
}

const fn codec_of(video: &SourceVideo) -> VideoCodec {
    match video.codec {
        StreamCodec::H264 => VideoCodec::H264,
        StreamCodec::Hevc => VideoCodec::Hevc,
        StreamCodec::Av1 => VideoCodec::Av1,
    }
}

impl SystemProgram {
    /// A program beside this one of `target`, encoded as `video` says, with
    /// the recorded tracks when `sound`. Probes the hardware once, as a start
    /// does; opens nothing.
    ///
    /// # Errors
    ///
    /// Why there is none, in one sentence for the user.
    pub(in crate::recording) fn picturing(
        &self,
        target: SourceTarget,
        video: SourceVideo,
        sound: bool,
    ) -> Result<Self, String> {
        let scene = self.scene.as_ref().ok_or(NOT_COMPOSED)?;
        let main = self.for_start();
        if !main.composes() {
            return Err(NOT_COMPOSED.to_owned());
        }
        let prepared = prepared_for(&main, &video)?;
        let canvas_id = match target {
            SourceTarget::Canvas(id) => {
                let on = saved_set(self.canvases.as_deref())
                    .is_some_and(|set| set.get(id).is_some_and(ConfiguredCanvas::enabled));
                if !on {
                    return Err(CANVAS_OFF.to_owned());
                }
                Some(id)
            }
            _ => None,
        };
        let fixed = canvas_id
            .is_none()
            .then(|| FollowedProgram::fixed(Arc::clone(&scene.scenes), target, video.size));
        let mut beside = Self::new(self.choice, self.sound.clone(), Arc::clone(&self.clock));
        info!(path = prepared.path.name(), codec = ?video.codec, "a source is recorded");
        // A slot of its own: an encoder refused here is not the program's.
        beside.prepared = self.prepared.beside(prepared);
        beside.probe.clone_from(&self.probe);
        beside.scene.clone_from(&self.scene);
        beside.canvases.clone_from(&self.canvases);
        beside.program.clone_from(&self.program);
        beside.canvas_id = canvas_id;
        beside.shared_capture.clone_from(&self.shared_capture);
        // A recording: the layers over all scenes are those of recordings,
        // as for the main recording of a canvas (ADR-0464).
        beside.layers_of = LayerOutput::Recording;
        beside.pictured = Some(Pictured {
            fixed,
            video,
            sound,
        });
        Ok(beside)
    }

    /// Where the recordings of sources say the rates of their captures.
    #[must_use]
    pub fn capture_rates(&self) -> CaptureRates {
        self.rates.clone()
    }

    /// The scenes a target is one of, for a recording of a source.
    pub(in crate::recording) fn scenes(&self) -> Option<&Arc<SceneService>> {
        self.scene.as_ref().map(|scene| &scene.scenes)
    }

    /// The picture shown whatever is on air, for a recording of a source.
    pub(super) fn fixed_picture(&self) -> Option<FollowedProgram> {
        self.pictured.as_ref()?.fixed.clone()
    }

    /// What a recording of a source starts with: what was prepared for it.
    pub(super) fn pictured_start(&self) -> Option<Arc<Prepared>> {
        self.pictured.as_ref()?;
        let prepared = self.prepared();
        prepared.hold();
        Some(prepared)
    }

    /// Why a recording of a source shows nothing, when its picture is gone.
    pub(super) fn refuses_empty(&self, prepared: &Prepared) -> Option<Result<(), String>> {
        let pictured = self.pictured.as_ref()?;
        Some(if self.scene_in_use(prepared).is_some() {
            Ok(())
        } else if pictured.fixed.is_some() {
            Err(TARGET_GONE.to_owned())
        } else {
            Err(CANVAS_EMPTY.to_owned())
        })
    }

    /// The shape a recording of a source is composed at on `path`.
    pub(super) fn pictured_shape(&self, path: VideoPath) -> Option<SceneShape> {
        let video = &self.pictured.as_ref()?.video;
        let (width, height) = (video.size.width, video.size.height);
        Some(SceneShape {
            canvas: CanvasFormat {
                width,
                height,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace::BT709_SDR,
            },
            frame_rate: path.encoded_rate(video.frame_rate),
            encoded: path.encoded_size((width, height)),
        })
    }

    /// `plan` in the codec and at the bitrate a recording of a source asks
    /// for, with the other settings recordings have; `None` for another
    /// program.
    pub(super) fn pictured_encode(
        &self,
        prepared: &Prepared,
        plan: &ProgramPlan,
    ) -> Option<Result<ProgramPlan, String>> {
        let video = &self.pictured.as_ref()?.video;
        let mut plan = plan.clone();
        let controls = path_controls(prepared.path, prepared.encoder.as_ref());
        plan.encoder.codec = codec_of(video);
        plan.encoder.rate_control = rate_control(prepared.path, video.rate, controls.as_ref());
        let refusals = controls.map_or_else(Vec::new, |controls| {
            let encoder = OutputEncoder {
                controls,
                frame_rate: plan.encoder.frame_rate,
            };
            encoder.refusals(&plan.encoder)
        });
        Some(if refusals.is_empty() {
            Ok(plan)
        } else {
            warn!(
                ?refusals,
                "the encoder refuses a setting of a recording of a source"
            );
            Err(SETTING_REFUSED.to_owned())
        })
    }

    /// The codec of a recording of a source.
    pub(in crate::recording) fn pictured_codec(&self) -> Option<VideoCodec> {
        self.pictured
            .as_ref()
            .map(|pictured| codec_of(&pictured.video))
    }

    /// Why a pipeline did not start, in a sentence for the user: a recording
    /// of a source says what to do about an encoder that did not open.
    pub(super) fn refusal_words(&self, prepared: &Prepared, error: NotReady) -> String {
        let NotReady::Encoder(refused) = &error else {
            return error.words();
        };
        if self.pictured.is_none() {
            return error.words();
        }
        warn!(error = %refused, "the encoder of a recording of a source did not open");
        match prepared.path {
            VideoPath::NvencH264 | VideoPath::SystemH264 { hardware: true } => CARD_REFUSED,
            VideoPath::SystemH264 { hardware: false } | VideoPath::SoftwareAv1 => PROCESSOR_REFUSED,
        }
        .to_owned()
    }

    /// That a recording of a source is encoded smaller or slower than asked.
    pub(in crate::recording) fn pictured_note(&self) -> Option<String> {
        let video = &self.pictured.as_ref()?.video;
        let shape = self.pictured_shape(self.path())?;
        let asked = (video.size.width, video.size.height);
        let less = shape.encoded != asked || video.frame_rate.exceeds(shape.frame_rate);
        less.then(|| MADE_SMALLER.to_owned())
    }
}

/// How many bits `rate` takes on `path`: the quality recordings have, or an
/// average with half as much again at most where the encoder has one.
fn rate_control(
    path: VideoPath,
    rate: SourceRate,
    controls: Option<&EncoderControls>,
) -> RateControlMode {
    let SourceRate::Kbps(kbps) = rate else {
        return path.rate_control(ProgramRate::Recording);
    };
    let varies = |controls: &EncoderControls| controls.offers(RateControlModeKind::Vbr);
    if controls.is_none_or(varies) {
        RateControlMode::VariableBitrate {
            average_kbps: kbps,
            max_kbps: kbps.saturating_add(kbps / 2),
        }
    } else {
        RateControlMode::ConstantBitrate {
            bitrate_kbps: kbps,
            buffer_ms: 1_000,
        }
    }
}

/// What a recording encoded as `video` runs on, from what the program does:
/// the same device, and the encoder it asks for.
fn prepared_for(main: &Prepared, video: &SourceVideo) -> Result<Prepared, String> {
    let device = main.composes_on().ok_or(NOT_COMPOSED)?.clone();
    let on = |path, encoder| Prepared {
        path,
        device: (path != VideoPath::SoftwareAv1).then(|| device.clone()),
        display: main.display,
        encoder,
        passed: Vec::new(),
        scene_device: device.clone(),
    };
    let same = || on(main.path, main.encoder.clone());
    let on_card = matches!(
        main.path,
        VideoPath::NvencH264 | VideoPath::SystemH264 { hardware: true }
    );
    match (video.codec, video.encoder) {
        (StreamCodec::H264, EncoderPlace::Automatic) if main.path != VideoPath::SoftwareAv1 => {
            Ok(same())
        }
        (StreamCodec::H264, _) => {
            let made = device.get().ok_or(NOT_COMPOSED)?;
            let controls = system_encoder::microsofts_controls(&made).ok_or(CODEC_MISSING)?;
            Ok(on(
                VideoPath::SystemH264 { hardware: false },
                Some(controls),
            ))
        }
        (StreamCodec::Hevc, _) => {
            let makes = main
                .encoder
                .as_ref()
                .is_some_and(|controls| controls.descriptor.supports_video_codec(VideoCodec::Hevc));
            if on_card && makes {
                Ok(same())
            } else {
                Err(CODEC_MISSING.to_owned())
            }
        }
        (StreamCodec::Av1, EncoderPlace::Automatic) if main.encodes_av1() => Ok(same()),
        (StreamCodec::Av1, _) => Ok(on(VideoPath::SoftwareAv1, None)),
    }
}
