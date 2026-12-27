//! The Settings > Output encoder settings in the Windows launchers
//! (`TASK.md` 7.3, ADR-0245, ADR-0263).
//!
//! Each start of Record or Go Live reads the saved settings and opens its
//! encoder with them: H.264 on the program pipeline, rav1e on the
//! program or on Record's own pipeline. With nothing saved an output
//! keeps the settings it always had (constant quality for a recording, a
//! constant bitrate for a stream). Saved settings are fitted to the
//! encoder in use, the fields the fit changed are logged by name, and a
//! config the encoder's own check still refuses is not opened: the log
//! names each refused setting and Record or Go Live says
//! [`SETTING_REFUSED`].
//!
//! [`ProgramEncoder`] names the encoder to the Output page once the
//! program knows it. It never probes at startup: the first page that
//! asks before Record or Go Live did starts the probe on a thread of its
//! own and is answered at a later look.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use openrecord_application::ports::encoding::{EncoderError, RateControlMode, VideoEncoderConfig};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::LaunchError;
use openrecord_application::services::encoder_settings::encoder_choice::EncoderChoice;
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputEncoder, OutputVideoSettings,
};
use openrecord_application::services::encoder_settings::output_plan::{
    rate_control_for, OutputEncoderSource,
};
use openrecord_application::services::encoder_settings::program_facts::ProgramFacts;
use openrecord_application::services::encoder_settings::refusal_error;
use openrecord_application::services::program_output::{ProgramPlan, ProgramRate};
use openrecord_application::services::recording::RecordingPlan;
use openrecord_application::services::software_encoding::SoftwareEncoding;
use openrecord_encoding::Rav1eBackend;
use openrecord_media_core::FrameRate;
use tracing::warn;

use super::super::plan::{VideoPath, FRAME_RATE};
use super::{Prepared, WgcVideo, WindowsProgram};

/// What Record and Go Live say when the encoder refuses a saved setting;
/// the log names which. Within the 31 characters a launch failure has.
pub const SETTING_REFUSED: &str = "The encoder refuses a setting.";

/// Where an output reads the saved settings at each start: the
/// preferences, or nowhere (the encoder keeps its own).
#[derive(Clone, Default)]
pub(super) struct SavedSettings(Option<Arc<dyn PreferencesStore>>);

impl SavedSettings {
    /// The settings kept now.
    fn read(&self) -> Option<OutputVideoSettings> {
        saved(self.0.as_deref())
    }
}

impl std::fmt::Debug for SavedSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SavedSettings")
            .field(&self.0.is_some())
            .finish()
    }
}

/// The controls of the encoder `path` opens: what was read of an H.264
/// encoder when it was chosen (`chosen`, `None` when it was not kept),
/// rav1e's own.
pub(super) fn path_controls(
    path: VideoPath,
    chosen: Option<&EncoderControls>,
) -> Option<EncoderControls> {
    match path {
        VideoPath::NvencH264 | VideoPath::MediaFoundationH264 { .. } => chosen.cloned(),
        VideoPath::SoftwareAv1 => Some(Rav1eBackend::controls()),
    }
}

/// The settings kept in `preferences`; `None` when none are, there is no
/// store, or they cannot be read (said in the log).
pub(super) fn saved(preferences: Option<&dyn PreferencesStore>) -> Option<OutputVideoSettings> {
    match preferences?.output_video() {
        Ok(saved) => saved,
        Err(error) => {
            warn!(%error, "the output encoder settings could not be read; the encoder keeps its own");
            None
        }
    }
}

/// `config`, built for an output started at `rate`, with `saved` on the
/// encoder of `controls`. Unchanged when nothing is saved or the
/// encoder's controls are not known.
///
/// # Errors
///
/// The refusal naming every setting the encoder refuses in the result,
/// which is then not opened.
pub(super) fn settle(
    config: VideoEncoderConfig,
    controls: Option<&EncoderControls>,
    saved: Option<OutputVideoSettings>,
    rate: ProgramRate,
) -> Result<VideoEncoderConfig, EncoderError> {
    let (Some(controls), Some(saved)) = (controls, saved) else {
        return Ok(config);
    };
    let encoder = OutputEncoder {
        controls: controls.clone(),
        frame_rate: config.frame_rate,
    };
    let (settings, changed) = encoder.fitted(saved);
    if !changed.is_empty() {
        warn!(
            fields = ?changed,
            backend = %controls.descriptor.id,
            "the saved encoder settings were brought within what the encoder takes"
        );
    }
    let settled = encoder.config(&settings, &config, rate);
    let refusals = encoder.refusals(&settled);
    if refusals.is_empty() {
        Ok(settled)
    } else {
        Err(refusal_error(&controls.descriptor.id, &refusals))
    }
}

/// The rate control a running encoder of `controls` switches to for
/// `rate` (ADR-0090): the saved settings' when there are some,
/// `fallback` otherwise.
pub(super) fn switched_rate(
    controls: Option<&EncoderControls>,
    saved: Option<OutputVideoSettings>,
    rate: ProgramRate,
    fallback: RateControlMode,
) -> RateControlMode {
    let (Some(controls), Some(saved)) = (controls, saved) else {
        return fallback;
    };
    let encoder = OutputEncoder {
        controls: controls.clone(),
        frame_rate: FRAME_RATE,
    };
    let (settings, _) = encoder.fitted(saved);
    rate_control_for(&settings, controls, rate)
}

/// Log why the saved settings were not opened.
fn log_refusal(error: &EncoderError) {
    warn!(%error, "the encoder refuses a saved setting; the output does not start");
}

impl Prepared {
    /// The controls of the encoder this path opens.
    fn controls(&self) -> Option<EncoderControls> {
        path_controls(self.path, self.encoder.as_ref())
    }
}

impl WgcVideo {
    /// Read the saved encoder settings from `preferences` at each start.
    #[must_use]
    pub fn with_output_settings(mut self, preferences: Option<Arc<dyn PreferencesStore>>) -> Self {
        self.output = SavedSettings(preferences);
        self
    }

    /// `plan` with the saved settings of a recording.
    pub(super) fn settled(
        &self,
        prepared: &Prepared,
        mut plan: RecordingPlan,
    ) -> Result<RecordingPlan, LaunchError> {
        plan.encoder = settle(
            plan.encoder,
            prepared.controls().as_ref(),
            self.output.read(),
            ProgramRate::Recording,
        )
        .map_err(|error| {
            log_refusal(&error);
            LaunchError::Failed(SETTING_REFUSED.to_owned())
        })?;
        Ok(plan)
    }
}

impl WindowsProgram {
    /// Where the saved settings are read from: the store of the canvases.
    #[must_use]
    pub fn preferences(&self) -> Option<Arc<dyn PreferencesStore>> {
        self.canvases.clone()
    }

    /// `plan` with the saved settings of an output started at `rate`.
    pub(super) fn settled(
        &self,
        prepared: &Prepared,
        mut plan: ProgramPlan,
        rate: ProgramRate,
    ) -> Result<ProgramPlan, String> {
        plan.encoder = settle(
            plan.encoder,
            prepared.controls().as_ref(),
            saved(self.canvases.as_deref()),
            rate,
        )
        .map_err(|error| {
            log_refusal(&error);
            SETTING_REFUSED.to_owned()
        })?;
        Ok(plan)
    }

    /// The rate control the running encoder switches to for `rate`.
    pub(super) fn settled_rate(&self, prepared: &Prepared, rate: ProgramRate) -> RateControlMode {
        switched_rate(
            prepared.controls().as_ref(),
            saved(self.canvases.as_deref()),
            rate,
            prepared.path.rate_control(rate),
        )
    }

    /// The encoder Record and Go Live open now, at the frame rate it is
    /// fed, if the program has chosen it; never waits.
    fn output_encoder_now(&self) -> Option<OutputEncoder> {
        let prepared = self.prepared.get()?;
        let controls = prepared.controls()?;
        let frame_rate = if self.scene_in_use(&prepared).is_some() {
            self.scene_shape(prepared.path).frame_rate
        } else {
            FRAME_RATE
        };
        Some(OutputEncoder {
            controls,
            frame_rate,
        })
    }
}

/// The encoder the Output page sets: the program's, once it has chosen
/// one.
pub struct ProgramEncoder {
    program: Arc<WindowsProgram>,
    /// A probe runs on its thread.
    probing: Arc<AtomicBool>,
}

impl ProgramEncoder {
    /// The encoder `program` opens.
    #[must_use]
    pub fn new(program: Arc<WindowsProgram>) -> Self {
        Self {
            program,
            probing: Arc::default(),
        }
    }
}

impl OutputEncoderSource for ProgramEncoder {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        // A card chosen while an output ran is followed once it stopped
        // (ADR-0345): what is kept is not what the next start opens.
        let left = self.program.leaves_its_card();
        if !left {
            if let Some(encoder) = self.program.output_encoder_now() {
                return Some(encoder);
            }
        }
        if (left || self.program.prepared.get().is_none())
            && !self.probing.swap(true, Ordering::AcqRel)
        {
            let program = Arc::clone(&self.program);
            let probing = Arc::clone(&self.probing);
            let spawned = std::thread::Builder::new()
                .name("openrecord-output-encoder".to_owned())
                .spawn(move || {
                    program.follow_card();
                    program.prepared();
                    probing.store(false, Ordering::Release);
                });
            if let Err(error) = spawned {
                warn!(%error, "the output encoder was not probed");
                self.probing.store(false, Ordering::Release);
            }
        }
        None
    }

    fn program_facts(&self) -> Option<ProgramFacts> {
        self.program.facts_now()
    }

    fn encoder_choice(&self) -> Option<EncoderChoice> {
        self.program.choice_now()
    }

    fn software_encoding(&self) -> Option<SoftwareEncoding> {
        self.program.software_encoding_now()
    }

    fn encoded_rate(&self, canvas: FrameRate) -> FrameRate {
        self.program
            .prepared
            .get()
            .map_or(canvas, |prepared| prepared.path.encoded_rate(canvas))
    }

    fn records_vp9(&self) -> Option<bool> {
        self.program.vp9_offered()
    }

    fn records_av1(&self) -> Option<bool> {
        let known = self.program.av1_offered();
        if known.is_none() {
            // Asks for the probe that says so.
            self.output_encoder();
        }
        known
    }
}
