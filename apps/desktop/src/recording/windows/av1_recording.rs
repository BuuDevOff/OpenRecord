//! AV1 for a recording (ADR-0360): the program's picture, or that of a
//! canvas beside it, on a pipeline of its own with the AV1 encoder of the
//! graphics card, NVENC on a GeForce RTX 40 or later.
//!
//! The picture has the canvas's own size and rate, and the settings of
//! Settings > Output but its B-frames, which NVENC's AV1 is not asked for.
//! Whether the card encodes AV1 is known since the program chose its
//! encoder; nothing more is probed. The software AV1 encoder is not used
//! for this: it is too slow for a whole canvas, and a computer without a
//! better encoder records with it already.

use std::sync::Arc;

use openrecord_application::ports::encoding::{VideoCodec, VideoEncoderConfig};
use openrecord_application::ports::recorder::{LaunchError, RecordingLauncher};
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputVideoSettings,
};
use openrecord_application::services::program_output::ProgramRate;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_media_core::MediaClock;
use tracing::warn;

use super::super::launch::{AvLauncher, VideoParts, VideoSide};
use super::super::plan::{plan, VideoPath};
use super::output_settings::{saved, settle, SETTING_REFUSED};
use super::processing::Running;
use super::{assemble, fps_text, Prepared, SceneShape, WindowsProgram};

impl Prepared {
    /// Whether its encoder is NVENC on a card that encodes AV1.
    pub(super) fn encodes_av1(&self) -> bool {
        self.path == VideoPath::NvencH264
            && self
                .encoder
                .as_ref()
                .is_some_and(|found| found.descriptor.supports_video_codec(VideoCodec::Av1))
    }
}

/// `config` in AV1 with the settings of `saved`, without B-frames.
pub(super) fn av1(
    mut config: VideoEncoderConfig,
    controls: Option<&EncoderControls>,
    saved: Option<OutputVideoSettings>,
) -> Result<VideoEncoderConfig, LaunchError> {
    config.codec = VideoCodec::Av1;
    let saved = saved.map(|saved| OutputVideoSettings {
        b_frames: 0,
        ..saved
    });
    settle(config, controls, saved, ProgramRate::Recording).map_err(|error| {
        warn!(%error, "the AV1 encoder refuses a saved setting");
        LaunchError::Failed(SETTING_REFUSED.to_owned())
    })
}

/// The picture of the program in AV1, on a pipeline of its own.
struct Av1Video(Arc<WindowsProgram>);

impl VideoSide for Av1Video {
    fn setup(&self) -> Result<String, String> {
        self.0.av1_sentence(&self.0.prepared())
    }

    fn name(&self) -> &'static str {
        "nvenc-av1"
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        let program = &self.0;
        let prepared = program.for_start();
        program
            .refuses_display(&prepared)
            .map_err(LaunchError::Failed)?;
        let (parts, canvas, shape) = match program.compose(&prepared) {
            Some((parts, canvas, shape)) => (parts, Some(canvas), shape),
            None => (
                assemble(&prepared, clock)
                    .map_err(|reason| LaunchError::Failed(reason.to_owned()))?,
                None,
                SceneShape::of_path(prepared.path),
            ),
        };
        let mut plan = plan(prepared.path, session, parts.source);
        shape.apply_to(&mut plan.capture, &mut plan.encoder);
        plan.encoder = av1(
            plan.encoder,
            prepared.encoder.as_ref(),
            saved(program.canvases.as_deref()),
        )?;
        Ok(VideoParts {
            plan,
            capture: parts.capture,
            encoding: parts.encoding,
            // The card is in use while this runs.
            converter: Box::new(Running::on(&program.prepared, parts.converter)),
            canvas,
        })
    }
}

impl WindowsProgram {
    /// What starts a recording of this program's picture in AV1, its files
    /// written through `valve`; `None` when the encoder in use makes none.
    pub(in crate::recording) fn records_in_av1(
        self: Arc<Self>,
        valve: Option<SpaceValve>,
    ) -> Option<Arc<dyn RecordingLauncher>> {
        if !self.for_start().encodes_av1() {
            return None;
        }
        let (sound, clock) = (self.sound.clone(), Arc::clone(&self.clock));
        let launcher = AvLauncher::new(Av1Video(self), sound, clock);
        Some(match valve {
            Some(valve) => Arc::new(launcher.with_valve(valve)),
            None => Arc::new(launcher),
        })
    }

    /// Whether the encoder in use makes AV1; `None` while the program has
    /// not chosen one. Never waits.
    pub(super) fn av1_offered(&self) -> Option<bool> {
        Some(self.prepared.get()?.encodes_av1())
    }

    /// What a recording in AV1 captures, in one sentence for the user;
    /// `None` when the encoder in use makes none.
    pub(in crate::recording) fn av1_setup(&self) -> Option<Result<String, String>> {
        let prepared = self.prepared();
        prepared.encodes_av1().then(|| self.av1_sentence(&prepared))
    }

    fn av1_sentence(&self, prepared: &Prepared) -> Result<String, String> {
        self.refuses_display(prepared)?;
        let (picture, shape) = if self.scene_in_use(prepared).is_some() {
            ("The active scene", self.scene_shape(prepared.path))
        } else {
            ("Primary display", SceneShape::of_path(prepared.path))
        };
        let ((width, height), fps) = (shape.encoded, fps_text(shape.frame_rate));
        Ok(format!(
            "{picture}, {width}×{height} at {fps} fps, AV1 (NVENC)."
        ))
    }
}
