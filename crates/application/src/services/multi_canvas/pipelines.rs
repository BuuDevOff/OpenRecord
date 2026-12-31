//! One program pipeline per running canvas (TASK.md 5.5, 5.6 and 5.8;
//! ADR-0276, after ADR-0130).
//!
//! The program the app always ran composes the first enabled canvas of
//! the set: it is the *primary* canvas, and its [`ProgramOutputs`] are
//! the ones Record and Go Live were built over. [`CanvasPipelines`] keeps
//! that pipeline and gives every other enabled canvas outputs of its own,
//! over a launcher made for that canvas by the composition root: its own
//! scene, size, frame rate and encoder. A canvas's outputs are made the
//! first time an output asks for them and launch nothing until a
//! recording or a stream starts on them, so a canvas that nothing reads
//! draws, captures and encodes nothing.
//!
//! A pipeline composes the canvas it was launched for until it stops,
//! whatever the user turns on or off meanwhile: while the program runs,
//! the primary canvas stays the one it was launched with, and every other
//! enabled canvas, the first one too, runs beside it.
//!
//! A canvas that is not in the set or is turned off is refused
//! ([`CanvasRefusal`]), never swapped for another one. When the launcher
//! factory makes nothing for a canvas, this build composes one canvas
//! only: the caller keeps its outputs on the primary program, as before
//! this module.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use openrecord_domain::canvas::{CanvasMode, CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;
use thiserror::Error;
use tracing::{info, warn};

use super::encode::StreamEncode;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::MuxingPort;
use crate::ports::preferences::PreferencesStore;
use crate::services::program_output::{PipelineReports, ProgramLauncher, ProgramOutputs};

/// Why a canvas has no pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CanvasRefusal {
    /// The canvas is not in the set.
    #[error("the chosen canvas no longer exists")]
    Unknown,
    /// The canvas is turned off.
    #[error("the chosen canvas is turned off in Settings > Video")]
    Disabled,
    /// This build composes the primary canvas only.
    #[error("this build composes one canvas only")]
    NotComposed,
    /// The canvases could not be read.
    #[error("the canvases could not be read")]
    Unreadable,
}

/// A canvas's launcher and the outputs over it.
pub struct CanvasPipeline<L> {
    /// The canvas.
    pub canvas: CanvasId,
    /// What launches its pipeline.
    pub launcher: Arc<L>,
    /// Its recording and stream.
    pub outputs: Arc<ProgramOutputs>,
}

impl<L> Clone for CanvasPipeline<L> {
    fn clone(&self) -> Self {
        Self {
            canvas: self.canvas,
            launcher: Arc::clone(&self.launcher),
            outputs: Arc::clone(&self.outputs),
        }
    }
}

impl<L> fmt::Debug for CanvasPipeline<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasPipeline")
            .field("canvas", &self.canvas)
            .finish_non_exhaustive()
    }
}

/// Makes the launcher of a canvas other than the primary one, or nothing
/// when this build cannot compose it. Called when an output first asks
/// for the canvas, at a start, and again when its mode changed: it may
/// read what the primary program probed, but opens nothing.
pub type LauncherFactory<L> = Arc<dyn Fn(&ConfiguredCanvas) -> Option<Arc<L>> + Send + Sync>;

/// Makes the launcher of a stream that has an encode of its own on a
/// canvas, the primary one included (ADR-0321), or nothing when this build
/// cannot compose it. Called at a start; it opens nothing.
pub type StreamLauncherFactory<L> =
    Arc<dyn Fn(&ConfiguredCanvas, &StreamEncode) -> Option<Arc<L>> + Send + Sync>;

/// What gives a recording a pipeline of its own when a canvas's recording
/// and stream have different layers over the scenes (ADR-0464).
pub struct RecordingLaunchers<L> {
    /// Whether they are different on this canvas now. Read at each start.
    pub differ: Arc<dyn Fn(&ConfiguredCanvas) -> bool + Send + Sync>,
    /// Makes the launcher of the recording's picture of a canvas, the
    /// primary one included, or nothing when this build cannot compose it.
    pub make: LauncherFactory<L>,
}

impl<L> fmt::Debug for RecordingLaunchers<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordingLaunchers").finish_non_exhaustive()
    }
}

/// The outputs of each canvas, for the services that route outputs to
/// canvases without knowing the launchers' type.
pub trait CanvasOutputs: Send + Sync {
    /// The canvas set as saved, the standard set when none is saved;
    /// `None` when it cannot be read.
    fn canvas_set(&self) -> Option<CanvasSet>;

    /// The canvas the primary program composes: the one it runs with, or
    /// the first enabled one while it is idle. Waits while a start or a
    /// stop holds the program's outputs.
    fn primary(&self) -> Option<CanvasId>;

    /// The outputs of `canvas`.
    ///
    /// # Errors
    ///
    /// Why the canvas has none.
    fn outputs(&self, canvas: CanvasId) -> Result<Arc<ProgramOutputs>, CanvasRefusal>;

    /// The outputs made so far beside the primary program, for the Stats
    /// panel to read (ADR-0267). Makes none.
    fn beside(&self) -> Vec<Arc<ProgramOutputs>> {
        Vec::new()
    }

    /// Hand the report of every pipeline that stops beside the primary
    /// program to `hook`, once each, as
    /// [`ProgramOutputs::on_pipeline_stopped`] does for one. Only the
    /// first hook is kept: returns whether this one was.
    fn on_pipelines_stopped(&self, _hook: Arc<PipelineReports>) -> bool {
        false
    }

    /// The video codecs a stream of `canvas` can have, its shared
    /// encoder's first (ADR-0321); `None` when this build makes no encode
    /// of its own for a stream: every destination of a canvas then shares
    /// its encoder.
    fn stream_codecs(&self, canvas: CanvasId) -> Option<Vec<VideoCodec>> {
        let _ = canvas;
        None
    }

    /// The outputs of a stream of `canvas` with `encode`, on a pipeline of
    /// their own.
    ///
    /// # Errors
    ///
    /// Why there are none.
    fn stream_outputs(
        &self,
        canvas: CanvasId,
        encode: &StreamEncode,
    ) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        let _ = (canvas, encode);
        Err(CanvasRefusal::NotComposed)
    }
}

/// A canvas's pipeline, kept with the mode it was made for.
struct Kept<L> {
    mode: CanvasMode,
    pipeline: CanvasPipeline<L>,
}

/// The pipelines of the canvases; see the module documentation.
pub struct CanvasPipelines<L> {
    preferences: Arc<dyn PreferencesStore>,
    primary_launcher: Arc<L>,
    primary_outputs: Arc<ProgramOutputs>,
    muxing: Arc<dyn MuxingPort>,
    make: LauncherFactory<L>,
    make_stream: Option<StreamLauncherFactory<L>>,
    /// Makes the launcher of a recording whose picture is not the stream's.
    make_recording: Option<RecordingLaunchers<L>>,
    others: Mutex<BTreeMap<CanvasId, Kept<L>>>,
    /// The pipelines of those recordings (ADR-0464).
    recordings: Mutex<BTreeMap<CanvasId, Kept<L>>>,
    /// The canvas the primary program was last launched with.
    launched: Arc<Mutex<Option<CanvasId>>>,
    /// The outputs of the streams with an encode of their own, while a
    /// stream holds them.
    apart: Mutex<Vec<Weak<ProgramOutputs>>>,
    /// Where the reports of the pipelines beside the primary go.
    stopped: OnceLock<Arc<PipelineReports>>,
}

impl<L> fmt::Debug for CanvasPipelines<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasPipelines")
            .field("others", &lock(&self.others).len())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `outputs` record or stream now.
fn busy(outputs: &ProgramOutputs) -> bool {
    outputs.is_recording() || outputs.is_streaming()
}

impl<L: ProgramLauncher + 'static> CanvasPipelines<L> {
    /// The pipelines of the canvases `preferences` keep: the primary
    /// canvas on `primary_launcher` and its `primary_outputs`, every
    /// other enabled canvas on a launcher `make` makes, its recordings
    /// written by `muxing`.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        primary_launcher: Arc<L>,
        primary_outputs: Arc<ProgramOutputs>,
        muxing: Arc<dyn MuxingPort>,
        make: LauncherFactory<L>,
    ) -> Self {
        let launched: Arc<Mutex<Option<CanvasId>>> = Arc::default();
        let (saved, noted) = (Arc::clone(&preferences), Arc::clone(&launched));
        primary_outputs.note_launches(move || {
            *lock(&noted) = saved_set(saved.as_ref()).as_ref().and_then(primary_of);
        });
        Self {
            preferences,
            primary_launcher,
            primary_outputs,
            muxing,
            make,
            make_stream: None,
            make_recording: None,
            others: Mutex::new(BTreeMap::new()),
            recordings: Mutex::new(BTreeMap::new()),
            launched,
            apart: Mutex::default(),
            stopped: OnceLock::new(),
        }
    }

    /// Give a stream whose destinations ask for an encode of their own a
    /// launcher `make` makes (ADR-0321).
    #[must_use]
    pub fn with_stream_launchers(mut self, make: StreamLauncherFactory<L>) -> Self {
        self.make_stream = Some(make);
        self
    }

    /// Give the recording of a canvas a pipeline of its own while its layers
    /// over the scenes are not the stream's (ADR-0464).
    #[must_use]
    pub fn with_recording_launchers(mut self, recordings: RecordingLaunchers<L>) -> Self {
        self.make_recording = Some(recordings);
        self
    }

    /// The canvas the program composes, with `set` saved now.
    fn primary_on(&self, set: &CanvasSet) -> Option<CanvasId> {
        if busy(&self.primary_outputs) {
            if let Some(launched) = *lock(&self.launched) {
                return Some(launched);
            }
        }
        primary_of(set)
    }

    /// The pipeline of `canvas`: the primary program for the primary
    /// canvas, outputs of its own for another enabled canvas.
    ///
    /// # Errors
    ///
    /// Why the canvas has no pipeline.
    pub fn pipeline(&self, canvas: CanvasId) -> Result<CanvasPipeline<L>, CanvasRefusal> {
        let set = self.canvas_set().ok_or(CanvasRefusal::Unreadable)?;
        let configured = set.get(canvas).ok_or(CanvasRefusal::Unknown)?;
        if !configured.enabled() {
            return Err(CanvasRefusal::Disabled);
        }
        if self.primary_on(&set) == Some(canvas) {
            return Ok(CanvasPipeline {
                canvas,
                launcher: Arc::clone(&self.primary_launcher),
                outputs: Arc::clone(&self.primary_outputs),
            });
        }
        self.kept(&self.others, &set, configured, &self.make)
    }

    /// The pipeline a recording of `canvas`, or of the primary canvas
    /// without one, has for itself, because its layers over the scenes are
    /// not the stream's (ADR-0464); `None` when they are the same, when this
    /// build gives it none, or when the canvas has no pipeline at all: the
    /// recording then goes where every recording does, and is refused there.
    pub fn recording_apart(&self, canvas: Option<CanvasId>) -> Option<CanvasPipeline<L>> {
        let recordings = self.make_recording.as_ref()?;
        let set = self.canvas_set()?;
        let canvas = canvas.or_else(|| self.primary_on(&set))?;
        let configured = set.get(canvas).filter(|canvas| canvas.enabled())?;
        if !(recordings.differ)(configured) {
            return None;
        }
        self.kept(&self.recordings, &set, configured, &recordings.make)
            .ok()
    }

    /// The pipeline of `configured`, one of `set`, among `others`, made with
    /// `make` when there is none yet.
    fn kept(
        &self,
        others: &Mutex<BTreeMap<CanvasId, Kept<L>>>,
        set: &CanvasSet,
        configured: &ConfiguredCanvas,
        make: &LauncherFactory<L>,
    ) -> Result<CanvasPipeline<L>, CanvasRefusal> {
        let canvas = configured.id();
        let mode = configured.settings().mode;
        let mut others = lock(others);
        // Canvases gone from the set, and idle ones whose mode changed,
        // are made again: a launcher follows the scene of its mode.
        others.retain(|id, kept| {
            let current = set.get(*id).map(|found| found.settings().mode);
            busy(&kept.pipeline.outputs) || current == Some(kept.mode)
        });
        if let Some(kept) = others.get(&canvas) {
            return Ok(kept.pipeline.clone());
        }
        let Some(launcher) = make(configured) else {
            return Err(CanvasRefusal::NotComposed);
        };
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&self.muxing),
        ));
        if let Some(hook) = self.stopped.get() {
            outputs.on_pipeline_stopped(Arc::clone(hook));
        }
        info!(canvas = canvas.get(), "a canvas got a pipeline of its own");
        let pipeline = CanvasPipeline {
            canvas,
            launcher,
            outputs,
        };
        others.insert(
            canvas,
            Kept {
                mode,
                pipeline: pipeline.clone(),
            },
        );
        Ok(pipeline)
    }

    /// The canvases other than the primary one whose outputs were made,
    /// in identifier order.
    #[must_use]
    pub fn made(&self) -> Vec<CanvasId> {
        lock(&self.others).keys().copied().collect()
    }
}

/// The first enabled canvas of `set`.
fn primary_of(set: &CanvasSet) -> Option<CanvasId> {
    set.enabled().next().map(ConfiguredCanvas::id)
}

/// The set `preferences` keep, the standard one when none is saved.
fn saved_set(preferences: &dyn PreferencesStore) -> Option<CanvasSet> {
    match preferences.canvas_set() {
        Ok(set) => Some(set.unwrap_or_else(CanvasSet::standard)),
        Err(error) => {
            warn!(%error, "the canvases could not be read");
            None
        }
    }
}

impl<L: ProgramLauncher + 'static> CanvasOutputs for CanvasPipelines<L> {
    fn canvas_set(&self) -> Option<CanvasSet> {
        saved_set(self.preferences.as_ref())
    }

    fn primary(&self) -> Option<CanvasId> {
        self.canvas_set().and_then(|set| self.primary_on(&set))
    }

    fn outputs(&self, canvas: CanvasId) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        self.pipeline(canvas).map(|pipeline| pipeline.outputs)
    }

    fn beside(&self) -> Vec<Arc<ProgramOutputs>> {
        let mut beside: Vec<_> = lock(&self.others)
            .values()
            .chain(lock(&self.recordings).values())
            .map(|kept| Arc::clone(&kept.pipeline.outputs))
            .collect();
        beside.extend(lock(&self.apart).iter().filter_map(Weak::upgrade));
        beside
    }

    fn on_pipelines_stopped(&self, hook: Arc<PipelineReports>) -> bool {
        // Held so that no outputs are made between the two.
        let others = lock(&self.others);
        let recordings = lock(&self.recordings);
        let first = self.stopped.set(Arc::clone(&hook)).is_ok();
        if first {
            for kept in others.values().chain(recordings.values()) {
                kept.pipeline.outputs.on_pipeline_stopped(Arc::clone(&hook));
            }
            for outputs in lock(&self.apart).iter().filter_map(Weak::upgrade) {
                outputs.on_pipeline_stopped(Arc::clone(&hook));
            }
        }
        first
    }

    fn stream_codecs(&self, canvas: CanvasId) -> Option<Vec<VideoCodec>> {
        self.make_stream.as_ref()?;
        let outputs = self.outputs(canvas).ok()?;
        Some(outputs.stream_codecs()).filter(|codecs| !codecs.is_empty())
    }

    fn stream_outputs(
        &self,
        canvas: CanvasId,
        encode: &StreamEncode,
    ) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        let make = self
            .make_stream
            .as_ref()
            .ok_or(CanvasRefusal::NotComposed)?;
        let set = self.canvas_set().ok_or(CanvasRefusal::Unreadable)?;
        let configured = set.get(canvas).ok_or(CanvasRefusal::Unknown)?;
        if !configured.enabled() {
            return Err(CanvasRefusal::Disabled);
        }
        let launcher = make(configured, encode).ok_or(CanvasRefusal::NotComposed)?;
        let outputs = Arc::new(ProgramOutputs::new(
            launcher as Arc<dyn ProgramLauncher>,
            Arc::clone(&self.muxing),
        ));
        // Held so that a hook given meanwhile reaches these outputs too.
        let mut apart = lock(&self.apart);
        if let Some(hook) = self.stopped.get() {
            outputs.on_pipeline_stopped(Arc::clone(hook));
        }
        apart.retain(|held| held.strong_count() > 0);
        apart.push(Arc::downgrade(&outputs));
        drop(apart);
        info!(
            canvas = canvas.get(),
            ?encode,
            "a stream got an encode of its own"
        );
        Ok(outputs)
    }
}
