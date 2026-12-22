//! Each destination streamed from its own canvas (TASK.md 5.6 and 9.4b;
//! ADR-0276).
//!
//! A destination's stream profile names the canvas it takes, or leaves
//! it automatic: the Mobile canvas for a vertical platform, the PC canvas
//! otherwise ([`automatic_canvas`]). At a Go Live start,
//! [`CanvasStreams::start`] reads each destination's canvas on the saved
//! canvas set and splits the destinations:
//!
//! - the ones of the primary canvas stay with the caller, which streams
//!   them from the primary program as before;
//! - the ones of each other enabled canvas are streamed from that
//!   canvas's own pipeline ([`CanvasOutputs`]), through a streaming
//!   service of their own, at the lowest bitrate those destinations ask
//!   for, with each destination's codec checked against that canvas's
//!   encoder. Every canvas encodes once, whatever the number of its
//!   destinations (one encoder session per running canvas, ADR-0130);
//! - a destination whose profile names a canvas that is gone or turned
//!   off fails alone as not configured: it is never moved to another
//!   canvas;
//! - when this build composes one canvas only, every destination stays
//!   with the caller, as before.
//!
//! A canvas whose pipeline cannot start fails the whole start, with a
//! sentence naming the canvas, and the streams already started are
//! stopped: a Go Live start is all or nothing for its pipelines, and a
//! destination fails alone only for its own reasons.
//!
//! The statuses of every canvas's destinations are read together through
//! [`CanvasStatuses`]. Nothing here starts a thread or opens anything
//! until a start.
//!
//! [`automatic_canvas`]: openrecord_domain::stream::profile::automatic_canvas

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::{bounded, Receiver, Select, TrySendError};
use openrecord_domain::canvas::{CanvasSet, MAX_CANVASES};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform;
use openrecord_domain::stream::profile::ProfileError;
use tracing::{info, warn};

use super::pipelines::{CanvasOutputs, CanvasRefusal};
use super::plan::{plan, CanvasDemand, OutputId, OutputRoute, RefusalReason};
use crate::ports::streaming::{DestinationStatus, StreamLayout, StreamStatusPort};
use crate::services::destinations::{
    DestinationError, PublishTarget, ResolvedTarget, StreamProfiles,
};
use crate::services::live::platform_gate;
use crate::services::program_output::{OutputError, ProgramOutputs};
use crate::services::streaming::StreamingService;

/// Room of the subscription [`CanvasStatuses::subscribe`] returns.
const SUBSCRIPTION_CAPACITY: usize = 64;

/// Why a canvas's stream did not start, when its outputs give no
/// sentence of their own.
pub const CANVAS_STREAM_FAILED: &str = "its stream could not start";

/// What [`CanvasStreams::start`] leaves to the caller.
#[derive(Debug)]
pub struct CanvasSplit {
    /// The destinations the primary program streams, in the user's
    /// order; a destination refused here carries its error.
    pub here: Vec<ResolvedTarget>,
    /// Destinations streamed from other canvases.
    pub elsewhere: usize,
}

/// A stream running on a canvas other than the primary one.
struct Running {
    canvas: CanvasId,
    /// The streaming service it runs through.
    slot: usize,
    outputs: Arc<ProgramOutputs>,
    destinations: Vec<DestinationId>,
}

#[derive(Default)]
struct State {
    running: Vec<Running>,
    /// The services whose destinations the statuses show: those of the
    /// last start.
    shown: Vec<usize>,
}

/// The streams of the canvases other than the primary one; see the
/// module documentation.
pub struct CanvasStreams {
    canvases: Arc<dyn CanvasOutputs>,
    /// One streaming service per canvas that may run beside the primary
    /// one.
    services: Vec<Arc<StreamingService>>,
    state: Mutex<State>,
}

impl fmt::Debug for CanvasStreams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasStreams")
            .field("running", &self.lock().running.len())
            .finish_non_exhaustive()
    }
}

impl CanvasStreams {
    /// Streams of the canvases `canvases` keep, each through a service
    /// `make` makes (the same transport and settings as the primary
    /// stream's). The services are made now; they start nothing.
    #[must_use]
    pub fn new(canvases: Arc<dyn CanvasOutputs>, make: impl Fn() -> StreamingService) -> Self {
        Self {
            canvases,
            services: (1..MAX_CANVASES).map(|_| Arc::new(make())).collect(),
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Split `resolved` by canvas and start the streams of the canvases
    /// other than the primary one; see the module documentation.
    /// `profiles` are the destinations' saved profiles.
    ///
    /// # Errors
    ///
    /// A sentence naming the canvas whose stream could not start; nothing
    /// is left running then.
    pub fn start(
        &self,
        resolved: Vec<ResolvedTarget>,
        profiles: &StreamProfiles,
    ) -> Result<CanvasSplit, String> {
        self.leave_out();
        let (Some(set), Some(primary)) = (self.canvases.canvas_set(), self.canvases.primary())
        else {
            return Ok(CanvasSplit {
                here: resolved,
                elsewhere: 0,
            });
        };
        let Routed {
            mut here,
            routes,
            mut targets,
        } = route(resolved, profiles, &set, primary);
        let demand = CanvasDemand {
            canvases: &set,
            outputs: &routes,
            previews: &[],
        };
        let planned = plan(&demand, &|_| Vec::new());
        for refused in &planned.refused {
            let OutputId::Destination(destination) = refused.output else {
                continue;
            };
            for (at, (id, _)) in take_in_order(&mut targets, &[destination]) {
                let error = refusal_error(&set, refused.canvas, refused.reason);
                here.push((at, (id, Err(error))));
            }
        }
        let mut elsewhere = 0;
        let mut state = State::default();
        for run in &planned.runs {
            let ids: Vec<DestinationId> = run
                .sessions
                .iter()
                .flat_map(|session| session.outputs.iter())
                .filter_map(|output| match output {
                    OutputId::Destination(id) => Some(*id),
                    _ => None,
                })
                .collect();
            let placed = take_in_order(&mut targets, &ids);
            let name = set.get(run.canvas).map_or("", |canvas| canvas.name());
            let outputs = match self.canvases.outputs(run.canvas) {
                Ok(outputs) => outputs,
                Err(CanvasRefusal::NotComposed) => {
                    info!(
                        canvas = run.canvas.get(),
                        destinations = placed.len(),
                        "this build composes one canvas: these destinations stream the program"
                    );
                    here.extend(placed);
                    continue;
                }
                Err(refusal) => {
                    stop_all(&mut state);
                    return Err(format!("The {name} canvas cannot stream: {refusal}."));
                }
            };
            let group: Vec<ResolvedTarget> = placed.into_iter().map(|(_, entry)| entry).collect();
            let count = group.len();
            let slot = state.running.len();
            if let Err(reason) = self.start_canvas(slot, &outputs, group, profiles) {
                stop_all(&mut state);
                return Err(format!("The {name} canvas cannot stream: {reason}."));
            }
            info!(
                canvas = run.canvas.get(),
                destinations = count,
                "a canvas streams to its destinations"
            );
            elsewhere += count;
            state.shown.push(slot);
            state.running.push(Running {
                canvas: run.canvas,
                slot,
                outputs,
                destinations: ids,
            });
        }
        // Every route is refused or run above; none is left.
        here.extend(targets);
        here.sort_by_key(|(at, _)| *at);
        let here = here.into_iter().map(|(_, entry)| entry).collect();
        *self.lock() = state;
        Ok(CanvasSplit { here, elsewhere })
    }

    /// Stream `group` from `outputs` through the service of `slot`, at
    /// the lowest bitrate the group asks for, each destination's codec
    /// checked against the canvas's encoder.
    fn start_canvas(
        &self,
        slot: usize,
        outputs: &ProgramOutputs,
        group: Vec<ResolvedTarget>,
        profiles: &StreamProfiles,
    ) -> Result<(), String> {
        let streaming = self
            .services
            .get(slot)
            .ok_or_else(|| "too many canvases".to_owned())?;
        let max_kbps = profiles.bitrate_cap(&group);
        let gate = |target: &PublishTarget, layout: &StreamLayout| {
            profiles.codec_gate(target, layout)?;
            platform_gate(target, layout)
        };
        outputs
            .start_stream_routed(max_kbps, |layout, audio| {
                streaming.start_routed(group, layout, &audio, &gate)
            })
            .map(|_| ())
            .map_err(|error| {
                warn!(%error, slot, "a canvas's stream could not start");
                failure_sentence(&error)
            })
    }

    /// Stop every stream of the canvases other than the primary one.
    /// Returns how many there were.
    pub fn stop(&self) -> usize {
        let mut state = self.lock();
        let count = state.running.len();
        stop_all(&mut state);
        count
    }

    /// A stream starts without the other canvases: stop what runs on
    /// them and show none of their statuses any more, as those are of an
    /// earlier stream.
    pub fn leave_out(&self) {
        self.stop();
        *self.lock() = State::default();
    }

    /// Whether a stream of another canvas holds `destination`.
    #[must_use]
    pub fn holds(&self, destination: DestinationId) -> bool {
        self.lock()
            .running
            .iter()
            .any(|running| running.destinations.contains(&destination))
    }

    /// The canvas whose stream holds `destination`.
    #[must_use]
    pub fn canvas_of(&self, destination: DestinationId) -> Option<CanvasId> {
        self.lock()
            .running
            .iter()
            .find(|running| running.destinations.contains(&destination))
            .map(|running| running.canvas)
    }

    /// The outputs streaming `destination`: those of the canvas whose
    /// stream holds it, `primary` otherwise. A retry, a stop or a start of
    /// one destination goes to them.
    #[must_use]
    pub fn outputs_for(
        &self,
        destination: DestinationId,
        primary: &Arc<ProgramOutputs>,
    ) -> Arc<ProgramOutputs> {
        self.lock()
            .running
            .iter()
            .find(|running| running.destinations.contains(&destination))
            .map_or_else(
                || Arc::clone(primary),
                |running| Arc::clone(&running.outputs),
            )
    }

    /// The services whose statuses are shown.
    fn shown(&self) -> Vec<Arc<StreamingService>> {
        self.lock()
            .shown
            .iter()
            .filter_map(|slot| self.services.get(*slot).cloned())
            .collect()
    }
}

/// Destinations split by canvas, each with its place in the user's
/// order.
struct Routed {
    /// The primary canvas's, and the refused ones.
    here: Vec<(usize, ResolvedTarget)>,
    /// A route per destination of another canvas.
    routes: Vec<OutputRoute<()>>,
    /// The destinations of `routes`.
    targets: Vec<(usize, ResolvedTarget)>,
}

/// Split `resolved` by the canvas each destination's profile takes on
/// `set`.
fn route(
    resolved: Vec<ResolvedTarget>,
    profiles: &StreamProfiles,
    set: &CanvasSet,
    primary: CanvasId,
) -> Routed {
    let mut routed = Routed {
        here: Vec::new(),
        routes: Vec::new(),
        targets: Vec::new(),
    };
    for (at, (destination, target)) in resolved.into_iter().enumerate() {
        match canvas_of(&target, destination, profiles, set) {
            Ok(Some(canvas)) if canvas != primary => {
                routed.routes.push(OutputRoute {
                    output: OutputId::Destination(destination),
                    canvas,
                    profile: (),
                });
                routed.targets.push((at, (destination, target)));
            }
            Ok(_) => routed.here.push((at, (destination, target))),
            Err(error) => {
                warn!(
                    destination = destination.get(),
                    "a destination's canvas is gone or turned off: it is not streamed"
                );
                routed.here.push((at, (destination, Err(error))));
            }
        }
    }
    routed
}

/// Stop every running stream of `state`.
fn stop_all(state: &mut State) {
    for running in state.running.drain(..) {
        match running.outputs.stop_stream() {
            Ok(report) => info!(
                canvas = running.canvas.get(),
                slot = running.slot,
                destinations = report.destinations.len(),
                "a canvas's stream ended"
            ),
            Err(OutputError::NotStreaming) => {}
            Err(error) => warn!(%error, "a canvas's stream did not stop cleanly"),
        }
    }
}

/// The canvas `destination` takes on `set` with its saved profile;
/// `None` when it did not resolve or its platform is not in the catalog
/// (it then fails as it always did). A profile naming a canvas that is
/// gone or turned off is refused.
fn canvas_of(
    target: &Result<PublishTarget, DestinationError>,
    destination: DestinationId,
    profiles: &StreamProfiles,
    set: &CanvasSet,
) -> Result<Option<CanvasId>, DestinationError> {
    let Ok(target) = target else {
        return Ok(None);
    };
    let Some(info) = platform::find(&target.platform) else {
        return Ok(None);
    };
    match profiles.of(destination).resolve(info, set) {
        Ok(resolved) => Ok(Some(resolved.canvas)),
        Err(error @ (ProfileError::CanvasMissing(_) | ProfileError::CanvasOff { .. })) => {
            Err(DestinationError::InvalidProfile(error))
        }
        // Other rules are the profile check's, which the caller ran.
        Err(_) => Ok(None),
    }
}

/// The error of a destination the canvas plan refused.
fn refusal_error(set: &CanvasSet, canvas: CanvasId, reason: RefusalReason) -> DestinationError {
    let error = match (reason, set.get(canvas)) {
        (RefusalReason::CanvasDisabled, Some(found)) => ProfileError::CanvasOff {
            canvas,
            name: found.name().to_owned(),
        },
        _ => ProfileError::CanvasMissing(canvas),
    };
    DestinationError::InvalidProfile(error)
}

/// The entries of `ids` taken out of `targets`, in `targets`' order.
fn take_in_order(
    targets: &mut Vec<(usize, ResolvedTarget)>,
    ids: &[DestinationId],
) -> Vec<(usize, ResolvedTarget)> {
    let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(targets)
        .into_iter()
        .partition(|(_, (id, _))| ids.contains(id));
    *targets = kept;
    taken
}

/// What to tell the user of a canvas's stream that did not start.
fn failure_sentence(error: &OutputError) -> String {
    match error {
        OutputError::Unavailable(reason) | OutputError::Launch(reason) => {
            reason.trim_end_matches('.').to_owned()
        }
        _ => CANVAS_STREAM_FAILED.to_owned(),
    }
}

/// The statuses of the primary stream's destinations followed by those
/// of the other canvases' streams of the last start: the
/// [`StreamStatusPort`] the interface reads while several canvases
/// stream.
pub struct CanvasStatuses {
    primary: Arc<dyn StreamStatusPort>,
    streams: Arc<CanvasStreams>,
}

impl fmt::Debug for CanvasStatuses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasStatuses").finish_non_exhaustive()
    }
}

impl CanvasStatuses {
    /// The statuses of `primary` and of the streams of `streams`.
    #[must_use]
    pub fn new(primary: Arc<dyn StreamStatusPort>, streams: Arc<CanvasStreams>) -> Self {
        Self { primary, streams }
    }
}

impl StreamStatusPort for CanvasStatuses {
    fn statuses(&self) -> Vec<DestinationStatus> {
        let mut statuses = self.primary.statuses();
        for service in self.streams.shown() {
            statuses.extend(service.statuses());
        }
        statuses
    }

    /// Every status change of the primary stream and of every canvas
    /// service, through one thread that ends once the subscriber is gone
    /// and the next change comes, or once every service is gone.
    fn subscribe(&self) -> Receiver<DestinationStatus> {
        let (sender, receiver) = bounded(SUBSCRIPTION_CAPACITY);
        let mut sources = vec![self.primary.subscribe()];
        sources.extend(
            self.streams
                .services
                .iter()
                .map(|service| service.subscribe()),
        );
        let spawned = std::thread::Builder::new()
            .name("openrecord-canvas-status".into())
            .spawn(move || forward(sources, &sender));
        if let Err(error) = spawned {
            warn!(%error, "the canvases' statuses cannot be followed");
        }
        receiver
    }
}

/// Hand every status of `sources` to `sender` until it is gone.
fn forward(
    mut sources: Vec<Receiver<DestinationStatus>>,
    sender: &crossbeam_channel::Sender<DestinationStatus>,
) {
    while !sources.is_empty() {
        let mut select = Select::new();
        for source in &sources {
            select.recv(source);
        }
        let ready = select.select();
        let index = ready.index();
        match ready.recv(&sources[index]) {
            Ok(status) => match sender.try_send(status) {
                Ok(()) | Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => return,
            },
            Err(_) => {
                sources.swap_remove(index);
            }
        }
    }
}
