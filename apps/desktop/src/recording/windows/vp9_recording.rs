//! VP9 for a recording alone (ADR-0343): the program's picture, or that of
//! a canvas beside it, on a pipeline of its own with Microsoft's software
//! VP9 encoder.
//!
//! That encoder keeps real time at 1280×720 and 30 frames per second with
//! its fastest preset, not at a 1080p canvas nor with a slower one
//! (`crates/encoding/tests/mf_vp9_speed.rs`), so a larger canvas is made
//! smaller and a faster one gives one picture of every few, as for the
//! software AV1 encoder (ADR-0321). The rate of Settings > Output is kept;
//! its preset and its B-frames, which VP9 does not have, are not.
//!
//! Nothing lists the encoders before a recording asks for VP9 or Settings
//! shows the choice, and listing opens none ([`Listing`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::encoding::{QualityPreset, VideoCodec, VideoEncoderConfig};
use openrecord_application::ports::recorder::{LaunchError, RecordingLauncher};
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputVideoSettings,
};
use openrecord_application::services::program_output::ProgramRate;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_encoding::media_foundation::controls;
use openrecord_encoding::{MediaFoundationBackend, MF_SOFTWARE_BACKEND_ID};
use openrecord_media_core::MediaClock;
use tracing::{info, warn};

use super::super::launch::{AvLauncher, VideoParts, VideoSide};
use super::super::plan::{plan, within_pixels, VideoPath};
use super::output_settings::{saved, settle, SETTING_REFUSED};
use super::prepared::SceneDevice;
use super::{assemble, fps_text, Prepared, SceneShape, WindowsProgram};

/// The path that composes the picture and reads it back for Microsoft's
/// software encoders.
const READ_BACK: VideoPath = VideoPath::MediaFoundationH264 { hardware: false };

/// The most pixels of an encoded picture: 1280×720.
const MOST_PIXELS: (u32, u32) = READ_BACK.size();

/// What finds the VP9 encoder of this computer.
type Find = fn() -> Option<EncoderControls>;

/// Whether this computer has a VP9 encoder, as last listed.
#[derive(Debug, Clone)]
pub(super) struct Listing(Arc<Listed>);

#[derive(Debug)]
struct Listed {
    find: Find,
    known: Mutex<Option<bool>>,
    asked: AtomicBool,
}

impl Default for Listing {
    fn default() -> Self {
        Self::of(microsofts)
    }
}

impl Listing {
    /// What `find` finds, not asked yet.
    pub(super) fn of(find: Find) -> Self {
        Self(Arc::new(Listed {
            find,
            known: Mutex::new(None),
            asked: AtomicBool::new(false),
        }))
    }

    /// What was found last; `None` before anything asked.
    pub(super) fn known(&self) -> Option<bool> {
        *self.0.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// List the encoders now, for a start.
    pub(super) fn look(&self) -> Option<EncoderControls> {
        let found = (self.0.find)();
        *self.0.known.lock().unwrap_or_else(PoisonError::into_inner) = Some(found.is_some());
        found
    }

    /// What was found, for a page being drawn: the first call lists on a
    /// thread of its own and a later one is answered.
    pub(super) fn ask(&self) -> Option<bool> {
        let known = self.known();
        if known.is_none() && !self.0.asked.swap(true, Ordering::AcqRel) {
            let listing = self.clone();
            let spawned = std::thread::Builder::new()
                .name("openrecord-vp9-listing".to_owned())
                .spawn(move || {
                    listing.look();
                });
            if let Err(error) = spawned {
                warn!(%error, "the VP9 encoder was not looked for");
                self.0.asked.store(false, Ordering::Release);
            }
        }
        known
    }
}

/// Microsoft's software encoder, when it encodes VP9 here: Windows gets it
/// with the VP9 Video Extensions.
fn microsofts() -> Option<EncoderControls> {
    let backend = MediaFoundationBackend::new();
    let entries = backend
        .inventory()
        .inspect_err(|error| info!(%error, "Media Foundation does not list its encoders"))
        .ok()?;
    backend
        .descriptors(&entries)
        .into_iter()
        .find(|found| {
            found.id.as_str() == MF_SOFTWARE_BACKEND_ID
                && found.supports_video_codec(VideoCodec::Vp9)
        })
        .map(controls)
}

/// `shape`, a canvas as the software encoders take it, at the size VP9 is
/// encoded.
fn small(shape: SceneShape) -> SceneShape {
    SceneShape {
        encoded: within_pixels((shape.canvas.width, shape.canvas.height), MOST_PIXELS),
        ..shape
    }
}

/// `config` in VP9 at the rate of `saved`, with the only preset that keeps
/// real time and no B-frames.
pub(super) fn vp9(
    mut config: VideoEncoderConfig,
    controls: &EncoderControls,
    saved: Option<OutputVideoSettings>,
) -> Result<VideoEncoderConfig, LaunchError> {
    config.codec = VideoCodec::Vp9;
    config.preset = QualityPreset::UltraFast;
    let saved = saved.map(|saved| OutputVideoSettings {
        b_frames: 0,
        preset: QualityPreset::UltraFast,
        ..saved
    });
    settle(config, Some(controls), saved, ProgramRate::Recording).map_err(|error| {
        warn!(%error, "the VP9 encoder refuses a saved setting");
        LaunchError::Failed(SETTING_REFUSED.to_owned())
    })
}

/// The picture of `program` in VP9, on a pipeline of its own.
struct Vp9Video {
    program: Arc<WindowsProgram>,
    controls: EncoderControls,
}

impl VideoSide for Vp9Video {
    fn setup(&self) -> Result<String, String> {
        self.program.vp9_setup()
    }

    fn name(&self) -> &'static str {
        "media-foundation-vp9-software"
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        let program = &self.program;
        let prepared = program.for_start();
        program
            .refuses_display(&prepared)
            .map_err(LaunchError::Failed)?;
        let read_back = Prepared {
            path: READ_BACK,
            device: prepared.composer().cloned(),
            display: prepared.display,
            encoder: None,
            passed: Vec::new(),
            scene_device: SceneDevice::default(),
        };
        let composed = program.compose_at(&read_back, || program.vp9_shape());
        let (parts, canvas, shape) = match composed {
            Some((parts, canvas, shape)) => (parts, Some(canvas), shape),
            None => (
                assemble(&read_back, clock)
                    .map_err(|reason| LaunchError::Failed(reason.to_owned()))?,
                None,
                SceneShape::of_path(READ_BACK),
            ),
        };
        let mut plan = plan(READ_BACK, session, parts.source);
        shape.apply_to(&mut plan.capture, &mut plan.encoder);
        plan.encoder = vp9(
            plan.encoder,
            &self.controls,
            saved(program.canvases.as_deref()),
        )?;
        Ok(VideoParts {
            plan,
            capture: parts.capture,
            encoding: parts.encoding,
            converter: parts.converter,
            canvas,
        })
    }
}

impl WindowsProgram {
    /// The shape its scene is recorded in VP9 at: the canvas laid out in
    /// its own pixels, encoded at 1280×720's pixels and 30 frames per
    /// second at most.
    fn vp9_shape(&self) -> SceneShape {
        // Composed as for the other software encoder that takes it small.
        small(self.scene_shape(VideoPath::SoftwareAv1))
    }

    /// What starts a recording of this program's picture in VP9, its files
    /// written through `valve`; `None` when this computer has no VP9
    /// encoder.
    pub(in crate::recording) fn records_in_vp9(
        self: Arc<Self>,
        valve: Option<SpaceValve>,
    ) -> Option<Arc<dyn RecordingLauncher>> {
        let controls = self.vp9.look()?;
        let (sound, clock) = (self.sound.clone(), Arc::clone(&self.clock));
        let video = Vp9Video {
            program: self,
            controls,
        };
        let launcher = AvLauncher::new(video, sound, clock);
        Some(match valve {
            Some(valve) => Arc::new(launcher.with_valve(valve)),
            None => Arc::new(launcher),
        })
    }

    /// Whether this computer has a VP9 encoder, for a page being drawn;
    /// `None` while it is looked for.
    pub(super) fn vp9_offered(&self) -> Option<bool> {
        self.vp9.ask()
    }

    /// Whether a start found no VP9 encoder; looks for none.
    pub(in crate::recording) fn lacks_vp9(&self) -> bool {
        self.vp9.known() == Some(false)
    }

    /// What a recording in VP9 captures, in one sentence for the user.
    pub(in crate::recording) fn vp9_setup(&self) -> Result<String, String> {
        let prepared = self.prepared();
        self.refuses_display(&prepared)?;
        let (picture, shape) = if self.scene_in_use(&prepared).is_some() {
            ("The active scene", self.vp9_shape())
        } else {
            ("Primary display", SceneShape::of_path(READ_BACK))
        };
        let ((width, height), fps) = (shape.encoded, fps_text(shape.frame_rate));
        Ok(format!(
            "{picture}, {width}×{height} at {fps} fps, VP9 (software)."
        ))
    }
}
