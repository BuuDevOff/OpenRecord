//! What runs on which canvas (ADR-0130).

use openrecord_domain::canvas::{CanvasSet, CanvasSettings};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::scene::{RenderList, SceneCollection};
use openrecord_media_core::FrameRate;

use super::captures::CaptureKey;

/// An output that reads a canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OutputId {
    /// The recording.
    Recording,
    /// The replay buffer.
    ReplayBuffer,
    /// The virtual camera.
    VirtualCamera,
    /// A streaming destination.
    Destination(DestinationId),
}

/// An output, the canvas it reads and the encoder profile it needs.
///
/// `P` is whatever the caller compares encoder settings with: outputs of
/// one canvas with equal profiles share one encoder session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRoute<P> {
    /// The output.
    pub output: OutputId,
    /// The canvas it reads.
    pub canvas: CanvasId,
    /// Its encoder profile.
    pub profile: P,
}

/// What the canvases are asked for.
#[derive(Debug, Clone, Copy)]
pub struct CanvasDemand<'a, P> {
    /// The canvases.
    pub canvases: &'a CanvasSet,
    /// The outputs that run, each routed to a canvas.
    pub outputs: &'a [OutputRoute<P>],
    /// The canvases whose preview can be seen.
    pub previews: &'a [CanvasId],
}

/// One encoder session of a running canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderSession<P> {
    /// The profile every output of the session shares.
    pub profile: P,
    /// The outputs it feeds, in the order they were routed.
    pub outputs: Vec<OutputId>,
}

/// A canvas that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasRun<P> {
    /// The canvas.
    pub canvas: CanvasId,
    /// Its settings: each canvas paces, draws and encodes at its own.
    pub settings: CanvasSettings,
    /// Whether it draws a preview.
    pub preview: bool,
    /// Its encoder sessions; empty when it only previews.
    pub sessions: Vec<EncoderSession<P>>,
}

impl<P> CanvasRun<P> {
    /// Whether the canvas encodes anything.
    #[must_use]
    pub fn encodes(&self) -> bool {
        !self.sessions.is_empty()
    }
}

/// Why an output gets no canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefusalReason {
    /// The canvas does not exist.
    UnknownCanvas,
    /// The canvas is disabled.
    CanvasDisabled,
    /// The output was routed once already; the first route stands.
    AlreadyRouted,
}

/// An output the plan does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefusedOutput {
    /// The output.
    pub output: OutputId,
    /// The canvas it was routed to.
    pub canvas: CanvasId,
    /// Why it does not run.
    pub reason: RefusalReason,
}

/// A capture the running canvases need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureNeed {
    /// What to capture.
    pub key: CaptureKey,
    /// Rate of the fastest canvas reading it.
    pub frame_rate: FrameRate,
    /// The canvases reading it, in set order.
    pub canvases: Vec<CanvasId>,
}

/// The canvases that run and what they need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasPlan<P> {
    /// Canvases that run, in set order.
    pub runs: Vec<CanvasRun<P>>,
    /// Enabled canvases that nothing needs: they draw and encode nothing.
    pub idle: Vec<CanvasId>,
    /// Disabled canvases.
    pub disabled: Vec<CanvasId>,
    /// Outputs that do not run.
    pub refused: Vec<RefusedOutput>,
    /// Captures of the running canvases, one per key, sorted by key.
    pub captures: Vec<CaptureNeed>,
}

impl<P> CanvasPlan<P> {
    /// The run of `canvas`, if it runs.
    #[must_use]
    pub fn run(&self, canvas: CanvasId) -> Option<&CanvasRun<P>> {
        self.runs.iter().find(|run| run.canvas == canvas)
    }

    /// Number of encoder sessions over every canvas.
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.runs.iter().map(|run| run.sessions.len()).sum()
    }
}

/// Decide what runs. `captures_of` lists the captures a canvas draws
/// (see [`captures_in`]); it is asked only for canvases that run.
pub fn plan<P: Clone + Eq>(
    demand: &CanvasDemand<'_, P>,
    captures_of: &dyn Fn(CanvasId) -> Vec<CaptureKey>,
) -> CanvasPlan<P> {
    let set = demand.canvases;
    let mut refused = Vec::new();
    let mut routed: Vec<OutputId> = Vec::new();
    let mut accepted: Vec<&OutputRoute<P>> = Vec::new();
    for route in demand.outputs {
        let reason = if routed.contains(&route.output) {
            Some(RefusalReason::AlreadyRouted)
        } else {
            match set.get(route.canvas) {
                None => Some(RefusalReason::UnknownCanvas),
                Some(canvas) if !canvas.enabled() => Some(RefusalReason::CanvasDisabled),
                Some(_) => None,
            }
        };
        if let Some(reason) = reason {
            refused.push(RefusedOutput {
                output: route.output,
                canvas: route.canvas,
                reason,
            });
            continue;
        }
        routed.push(route.output);
        accepted.push(route);
    }

    let mut runs = Vec::new();
    let mut idle = Vec::new();
    let mut disabled = Vec::new();
    for canvas in set.canvases() {
        let id = canvas.id();
        if !canvas.enabled() {
            disabled.push(id);
            continue;
        }
        let mut sessions: Vec<EncoderSession<P>> = Vec::new();
        for route in accepted.iter().filter(|route| route.canvas == id) {
            match sessions
                .iter_mut()
                .find(|session| session.profile == route.profile)
            {
                Some(session) => session.outputs.push(route.output),
                None => sessions.push(EncoderSession {
                    profile: route.profile.clone(),
                    outputs: vec![route.output],
                }),
            }
        }
        let preview = demand.previews.contains(&id);
        if sessions.is_empty() && !preview {
            idle.push(id);
            continue;
        }
        runs.push(CanvasRun {
            canvas: id,
            settings: canvas.settings(),
            preview,
            sessions,
        });
    }

    let mut captures: Vec<CaptureNeed> = Vec::new();
    for run in &runs {
        let rate = run.settings.frame_rate;
        for key in captures_of(run.canvas) {
            match captures.iter_mut().find(|need| need.key == key) {
                Some(need) => {
                    if !need.canvases.contains(&run.canvas) {
                        need.canvases.push(run.canvas);
                    }
                    if rate.exceeds(need.frame_rate) {
                        need.frame_rate = rate;
                    }
                }
                None => captures.push(CaptureNeed {
                    key,
                    frame_rate: rate,
                    canvases: vec![run.canvas],
                }),
            }
        }
    }
    captures.sort_by(|a, b| a.key.cmp(&b.key));

    CanvasPlan {
        runs,
        idle,
        disabled,
        refused,
        captures,
    }
}

/// The captures a canvas draws: the capture sources of `list` (the
/// canvas's render list, built at its own size), once each: the drawn
/// ones in draw order, then the ones not sized yet. Sources without a chosen target and kinds that capture
/// nothing are left out; hidden items are already out of the list.
#[must_use]
pub fn captures_in(collection: &SceneCollection, list: &RenderList) -> Vec<CaptureKey> {
    let mut keys = Vec::new();
    let sources = list
        .layers
        .iter()
        .map(|layer| layer.source)
        .chain(list.unsized_sources.iter().copied());
    for source in sources {
        let Some(key) = collection
            .source(source)
            .and_then(|found| CaptureKey::of(&found.kind))
        else {
            continue;
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}
