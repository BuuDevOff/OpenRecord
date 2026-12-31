//! The canvases composed beside the program (TASK.md 5.5, 5.6 and 5.8;
//! ADR-0276).
//!
//! The program composes the first enabled canvas of the set. Each other
//! enabled canvas gets a [`SystemProgram`] of its own made *beside* it
//! ([`launchers_beside`]): the same device, so its sources are
//! captured, composed and encoded where the program's are, the same scene
//! source and audio engine, the canvas's own size, frame rate and colour,
//! and the Program studio mode puts on air on the studio canvas of its
//! mode (the Mobile Program for a Mobile canvas, ADR-0273). A canvas
//! beside the program never falls
//! back to capturing the primary display: with no scene on air on it, it
//! does not start, and says so.
//!
//! The program and every canvas beside it open their display and window
//! captures through one [`CanvasCapture`] ([`SystemProgram::sharing_captures`]):
//! a source both canvases show is captured once, at the rate of the
//! fastest enabled canvas, and so is a region of a display.
//!
//! Without an H.264 encoder the canvases are composed the same way, each
//! encoded by a rav1e of its own at the size that encoder keeps up with (ADR-0321).
//!
//! Nothing here probes the hardware or opens anything when it is built:
//! the program is probed at the first start that asks for a canvas.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::multi_canvas::canvas_capture::fastest_enabled;
use openrecord_application::services::multi_canvas::canvas_capture::FastestRate;
use openrecord_application::services::multi_canvas::{
    CanvasCapturePort, CanvasRegionPort, LauncherFactory, RecordingLaunchers,
};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_domain::canvas::{CanvasSet, CanvasSettings, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::scene::LayerOutput;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::MediaClock;
use tracing::info;

use super::super::plan::VideoPath;
use super::{DisplayBackend, Prepared, SceneShape, SystemProgram};
use crate::recording::graphics::{Device, DeviceId};

/// Why a canvas beside the program does not start: it never captures
/// the display instead.
pub const NO_SCENE_BESIDE: &str = "No scene is on air on this canvas: add a scene first.";

/// What a canvas captures its displays and windows through.
#[derive(Clone)]
pub(super) struct Captures {
    /// Whole displays, and windows.
    pub(super) video: Arc<dyn VideoCapturePort>,
    /// The region a display source keeps (ADR-0196).
    pub(super) regions: Arc<dyn RegionCapturePort>,
}

/// The capture ports the program and the canvases beside it share, made
/// on the program's device at the first start that composes a scene, and
/// again when a start has a new device (the last one was lost).
pub struct CanvasCapture {
    fastest: FastestRate,
    ports: Mutex<Option<(DeviceId, Captures)>>,
}

impl std::fmt::Debug for CanvasCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasCapture")
            .field("made", &self.is_made())
            .finish_non_exhaustive()
    }
}

impl CanvasCapture {
    fn new(fastest: FastestRate) -> Self {
        Self {
            fastest,
            ports: Mutex::new(None),
        }
    }

    /// Whether a port was made.
    fn is_made(&self) -> bool {
        self.ports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The shared ports: `display`'s on `device`, every open raised to the
    /// fastest enabled canvas's rate and shared by every canvas.
    pub(super) fn ports(
        &self,
        display: DisplayBackend,
        clock: &Arc<dyn MediaClock>,
        device: &Arc<Device>,
    ) -> Captures {
        let mut kept = self.ports.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((made_on, ports)) = kept.as_ref() {
            if *made_on == device.id() {
                return ports.clone();
            }
        }
        let inner: Arc<dyn VideoCapturePort> = Arc::from(display.port(clock, Some(device)));
        let ports = Captures {
            video: Arc::new(CanvasCapturePort::new(inner, Arc::clone(&self.fastest))),
            regions: Arc::new(CanvasRegionPort::new(
                display.region_port(clock, Some(device)),
                Arc::clone(&self.fastest),
            )),
        };
        *kept = Some((device.id(), ports.clone()));
        ports
    }
}

impl SystemProgram {
    /// Open the display and window captures of this program, and of every
    /// canvas made beside it, through one port: a source both show is
    /// captured once, at the rate of the fastest enabled canvas of the set
    /// `preferences` keep (ADR-0276).
    #[must_use]
    pub fn sharing_captures(mut self, preferences: Arc<dyn PreferencesStore>) -> Self {
        let fastest = self.rates.with(fastest_enabled(preferences));
        self.shared_capture = Some(Arc::new(CanvasCapture::new(fastest)));
        self
    }

    /// A program composing `canvas` beside this one, following the
    /// Program this one follows on the studio canvas of `canvas`'s mode;
    /// `None` when this computer composes no scene. Probes the hardware
    /// once, as a start does.
    pub(super) fn beside(&self, canvas: &ConfiguredCanvas) -> Option<Self> {
        if !self.prepared().composes() {
            return None;
        }
        let mut beside = Self::new(self.choice, self.sound.clone(), Arc::clone(&self.clock));
        // One slot for both: after a lost device they start on the same
        // new one.
        beside.prepared.clone_from(&self.prepared);
        beside.probe.clone_from(&self.probe);
        beside.scene.clone_from(&self.scene);
        beside.canvases.clone_from(&self.canvases);
        beside.program.clone_from(&self.program);
        beside.canvas_id = Some(canvas.id());
        beside.shared_capture.clone_from(&self.shared_capture);
        beside.vp9.clone_from(&self.vp9);
        beside.layers_of = self.layers_of;
        info!(
            canvas = canvas.id().get(),
            "a canvas is composed beside the program"
        );
        Some(beside)
    }
}

impl SystemProgram {
    /// The capture ports of a start composing a scene on `device`: those
    /// shared with the canvases beside the program when it shares them,
    /// ports of its own otherwise.
    pub(super) fn captures(&self, display: DisplayBackend, device: &Arc<Device>) -> Captures {
        match &self.shared_capture {
            Some(shared) => shared.ports(display, &self.clock, device),
            None => Captures {
                video: Arc::from(display.port(&self.clock, Some(device))),
                regions: display.region_port(&self.clock, Some(device)),
            },
        }
    }

    /// The Program a canvas beside the program composes: the one this
    /// program follows, on the studio canvas of the mode of canvas `id`
    /// of the set kept in its preferences; on the PC canvas when that
    /// canvas cannot be read.
    pub(super) fn followed_beside(&self, id: CanvasId) -> Option<FollowedProgram> {
        let program = self.program.as_ref()?;
        let studio = settings_of(self.canvases.as_deref(), id)
            .map_or(StudioCanvas::Pc, |settings| {
                StudioCanvas::of_mode(settings.mode)
            });
        Some(program.on(studio))
    }

    /// A canvas beside the program composes its scene or nothing: never
    /// the primary display the program falls back to.
    ///
    /// # Errors
    ///
    /// [`NO_SCENE_BESIDE`] for a canvas beside the program with no scene
    /// on air on it.
    pub(super) fn refuses_display(&self, prepared: &Prepared) -> Result<(), String> {
        if let Some(refused) = self.refuses_empty(prepared) {
            return refused;
        }
        let Some(id) = self.canvas_id else {
            return Ok(());
        };
        // A stream or a recording of the program's own canvas shows what
        // the program does (ADR-0321, ADR-0464).
        let own = (self.encode.is_some() || self.layers_of == LayerOutput::Recording)
            && self.is_primary(id);
        if !own && self.scene_in_use(prepared).is_none() {
            return Err(NO_SCENE_BESIDE.to_owned());
        }
        Ok(())
    }

    /// Whether canvas `id` is the one the program composes: the first
    /// enabled canvas of the set kept in its preferences.
    fn is_primary(&self, id: CanvasId) -> bool {
        saved_set(self.canvases.as_deref())
            .and_then(|set| set.enabled().next().map(ConfiguredCanvas::id))
            == Some(id)
    }
}

impl SceneShape {
    /// The shape of canvas `id` of the set kept in `preferences` (the
    /// standard set when none is saved); the first enabled canvas's when
    /// it is gone or turned off, as [`SceneShape::read`] gives it.
    pub(super) fn of_canvas(
        path: VideoPath,
        preferences: Option<&dyn PreferencesStore>,
        id: CanvasId,
    ) -> Self {
        settings_of(preferences, id).map_or_else(
            || Self::read(path, preferences),
            |settings| Self::of_settings(path, settings),
        )
    }
}

/// The settings of enabled canvas `id` of the set kept in `preferences`,
/// the standard set when none is saved; `None` when it is gone, turned
/// off or cannot be read.
fn settings_of(preferences: Option<&dyn PreferencesStore>, id: CanvasId) -> Option<CanvasSettings> {
    let set = saved_set(preferences)?;
    let canvas = set.get(id).filter(|canvas| canvas.enabled())?;
    Some(canvas.settings())
}

/// The set kept in `preferences`, the standard one when none is saved;
/// `None` without a store or when it cannot be read.
pub(super) fn saved_set(preferences: Option<&dyn PreferencesStore>) -> Option<CanvasSet> {
    let set = preferences?.canvas_set().ok()?;
    Some(set.unwrap_or_else(CanvasSet::standard))
}

impl SystemProgram {
    /// Whether the recording and the stream of `canvas` have different
    /// layers over the scenes (ADR-0464), in the scenes on air or in those
    /// of the Preview, which may go on air during the recording.
    fn outputs_differ(&self, canvas: &ConfiguredCanvas) -> bool {
        let Some(scene) = &self.scene else {
            return false;
        };
        let canvas = StudioCanvas::of_mode(canvas.settings().mode);
        let on_air = self
            .program
            .as_ref()
            .and_then(|program| program.on(canvas).scenes());
        on_air
            .into_iter()
            .chain([scene.scenes.snapshot()])
            .any(|scenes| scenes.outputs_differ(canvas))
    }
}

/// Makes, for the recording of a canvas whose layers over the scenes are not
/// the stream's, a program beside `program` that shows the recording's.
#[must_use]
pub fn recording_launchers(program: Arc<SystemProgram>) -> RecordingLaunchers<SystemProgram> {
    let differing = Arc::clone(&program);
    RecordingLaunchers {
        differ: Arc::new(move |canvas| differing.outputs_differ(canvas)),
        make: Arc::new(move |canvas: &ConfiguredCanvas| {
            let mut recording = program.beside(canvas)?;
            recording.layers_of = LayerOutput::Recording;
            Some(Arc::new(recording))
        }),
    }
}

/// Makes, for each canvas other than the primary one, a program beside
/// `program`.
#[must_use]
pub fn launchers_beside(program: Arc<SystemProgram>) -> LauncherFactory<SystemProgram> {
    Arc::new(move |canvas: &ConfiguredCanvas| program.beside(canvas).map(Arc::new))
}
