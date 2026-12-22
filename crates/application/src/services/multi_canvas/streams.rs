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
//!   canvas, by a retry either ([`CanvasStreams::connect_again`]);
//! - a destination that did not resolve, one without its key for
//!   instance, waits on its own canvas when that canvas streams, so that
//!   a retry gives it its picture; otherwise it fails with the caller's;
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
use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas, MAX_CANVASES};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform;
use openrecord_domain::stream::profile::{automatic_canvas, CanvasChoice, ProfileError};
use tracing::{info, warn};

use super::pipelines::{CanvasOutputs, CanvasRefusal};
use super::plan::{plan, CanvasDemand, OutputId, OutputRoute, RefusalReason};
use crate::ports::streaming::{DestinationStatus, StreamLayout, StreamStatusPort};
use crate::services::destinations::{
    DestinationError, PublishTarget, ResolvedTarget, StreamProfiles,
};
use crate::services::live::platform_gate;
use crate::services::program_output::{OutputError, ProgramOutputs, StreamLife};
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

/// What the last start split its destinations by.
struct SplitBy {
    set: CanvasSet,
    primary: CanvasId,
    /// Canvases this build does not compose: the program streams their
    /// destinations.
    on_program: Vec<CanvasId>,
}

#[derive(Default)]
struct State {
    running: Vec<Running>,
    /// `None` when the canvases were not read: every destination streams
    /// the program.
    split: Option<SplitBy>,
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
            mut waiting,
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
        let mut on_program = Vec::new();
        for run in &planned.runs {
            let mut ids: Vec<DestinationId> = run
                .sessions
                .iter()
                .flat_map(|session| session.outputs.iter())
                .filter_map(|output| match output {
                    OutputId::Destination(id) => Some(*id),
                    _ => None,
                })
                .collect();
            let mut placed = take_in_order(&mut targets, &ids);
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
                    on_program.push(run.canvas);
                    continue;
                }
                Err(refusal) => {
                    stop_all(&mut state);
                    return Err(format!("The {name} canvas cannot stream: {refusal}."));
                }
            };
            let joining = take_waiting(&mut waiting, run.canvas);
            ids.extend(joining.iter().map(|(_, (id, _))| *id));
            placed.extend(joining);
            placed.sort_by_key(|(at, _)| *at);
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
        here.extend(waiting.into_iter().map(|(_, entry)| entry));
        here.sort_by_key(|(at, _)| *at);
        let here = here.into_iter().map(|(_, entry)| entry).collect();
        state.split = Some(SplitBy {
            set,
            primary,
            on_program,
        });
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

    /// Whether the stream of each of the other canvases still gets its
    /// pipeline's packets.
    #[must_use]
    pub fn lives(&self) -> Vec<StreamLife> {
        self.lock()
            .running
            .iter()
            .map(|running| running.outputs.stream_life())
            .collect()
    }

    /// End the streams of the canvases whose pipeline ended on its own;
    /// their destinations read as failed and the other canvases go on.
    pub fn fail_ended(&self) {
        let ended: Vec<Running> = {
            let mut state = self.lock();
            let (ended, running) = std::mem::take(&mut state.running)
                .into_iter()
                .partition(|running| running.outputs.stream_life() == StreamLife::Ended);
            state.running = running;
            ended
        };
        for running in ended {
            warn!(
                canvas = running.canvas.get(),
                "a canvas's pipeline ended on its own: its stream ends"
            );
            if let Err(error) = running.outputs.fail_stream() {
                warn!(%error, "a canvas's stream did not stop cleanly");
            }
        }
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

    /// What `destination` of the running stream connects to again, with
    /// `target` and `profiles` read again: `target` when the canvas that
    /// streams it is still the one its profile takes on the set the
    /// stream started with, an error when that canvas is gone or turned
    /// off. `None` when it takes another canvas than the one streaming
    /// it: it can join at the next start only, as it is never moved.
    #[must_use]
    pub fn connect_again(
        &self,
        destination: DestinationId,
        target: Result<PublishTarget, DestinationError>,
        profiles: &StreamProfiles,
    ) -> Option<Result<PublishTarget, DestinationError>> {
        let taken = {
            let state = self.lock();
            let Some(split) = state.split.as_ref().filter(|_| target.is_ok()) else {
                return Some(target);
            };
            let streaming = state
                .running
                .iter()
                .find(|running| running.destinations.contains(&destination))
                .map_or(split.primary, |running| running.canvas);
            canvas_of(&target, destination, profiles, &split.set).map(|canvas| {
                canvas.is_none_or(|canvas| {
                    canvas == streaming
                        || (streaming == split.primary && split.on_program.contains(&canvas))
                })
            })
        };
        match taken {
            Ok(true) => Some(target),
            Ok(false) => None,
            Err(error) => {
                // Turned on since the start: it streams from the next one.
                let on_now = self
                    .canvases
                    .canvas_set()
                    .is_some_and(|set| canvas_of(&target, destination, profiles, &set).is_ok());
                (!on_now).then_some(Err(error))
            }
        }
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
    /// The destinations of another canvas that did not resolve, with the
    /// canvas each takes: they alone never start it.
    waiting: Vec<(CanvasId, (usize, ResolvedTarget))>,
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
        waiting: Vec::new(),
    };
    for (at, (destination, target)) in resolved.into_iter().enumerate() {
        match canvas_of(&target, destination, profiles, set) {
            Ok(Some(canvas)) if canvas != primary && target.is_err() => {
                routed.waiting.push((canvas, (at, (destination, target))));
            }
            Ok(Some(canvas)) if canvas != primary => {
                routed.routes.push(OutputRoute {
                    output: OutputId::Destination(destination),
                    canvas,
                    profile: (),
                });
                routed.targets.push((at, (destination, target)));
            }
            Ok(_) => routed.here.push((at, (destination, target))),
            // It keeps why it did not resolve.
            Err(_) if target.is_err() => routed.here.push((at, (destination, target))),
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
/// `None` when its platform is not known (it then fails as it always
/// did). A profile naming a canvas that is gone or turned off is refused;
/// its other rules are the profile check's, which the caller ran.
fn canvas_of(
    target: &Result<PublishTarget, DestinationError>,
    destination: DestinationId,
    profiles: &StreamProfiles,
    set: &CanvasSet,
) -> Result<Option<CanvasId>, DestinationError> {
    let platform = match target {
        Ok(target) => Some(&target.platform),
        Err(_) => profiles.platform_of(destination),
    };
    let Some(info) = platform.and_then(platform::find) else {
        return Ok(None);
    };
    let canvas = match profiles.of(destination).canvas {
        CanvasChoice::Automatic => automatic_canvas(info, set),
        CanvasChoice::Canvas(canvas) => canvas,
    };
    if set.get(canvas).is_some_and(ConfiguredCanvas::enabled) {
        Ok(Some(canvas))
    } else {
        Err(refusal_error(set, canvas, RefusalReason::CanvasDisabled))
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

/// The entries of `waiting` that take `canvas`, taken out of it.
fn take_waiting(
    waiting: &mut Vec<(CanvasId, (usize, ResolvedTarget))>,
    canvas: CanvasId,
) -> Vec<(usize, ResolvedTarget)> {
    let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(waiting)
        .into_iter()
        .partition(|(takes, _)| *takes == canvas);
    *waiting = kept;
    taken.into_iter().map(|(_, entry)| entry).collect()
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
