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
//!   encoder. The destinations of a canvas share its encoder, whatever
//!   their number;
//! - the ones of any canvas whose profile asks for what its shared encoder
//!   does not make ([`StreamEncode`]: another codec, bitrate, frame rate
//!   or audio) are streamed from a pipeline of that canvas with an encoder
//!   of its own, one per different demand (ADR-0321), when this build makes
//!   some ([`CanvasOutputs::stream_codecs`]);
//! - a WHIP destination turned on since a recording started, whose
//!   pipeline makes no Opus sound for it (ADR-0312), is streamed from an
//!   encoder of its own the same way: that pipeline opens now, with it.
//!   When it cannot, that destination alone fails, on its canvas's shared
//!   encoder;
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
use openrecord_domain::stream::Protocol;
use tracing::{info, warn};

use super::encode::{sessions, Asking, StreamEncode};
use super::pipelines::{CanvasOutputs, CanvasRefusal};
use super::plan::{
    plan, CanvasDemand, CanvasPlan, CanvasRun, EncoderSession, OutputId, OutputRoute, RefusalReason,
};
use crate::ports::encoding::AudioCodec;
use crate::ports::streaming::{DestinationStatus, StreamLayout, StreamStatusPort};
use crate::services::destinations::{
    DestinationError, PublishTarget, ResolvedTarget, StreamProfiles,
};
use crate::services::live::{platform_gate, RESUME_FIRST};
use crate::services::program_output::{OutputError, ProgramOutputs, StreamHealth, StreamLife};
use crate::services::streaming::StreamingService;

/// Room of the subscription [`CanvasStatuses::subscribe`] returns.
const SUBSCRIPTION_CAPACITY: usize = 64;

/// Streams that may run beside the primary one: every other canvas of a
/// set, and as many more with an encode of their own (ADR-0321).
pub const MAX_STREAMS_BESIDE: usize = 2 * MAX_CANVASES;

/// Why one more stream does not start.
const TOO_MANY_STREAMS: &str =
    "too many different stream settings at once; give some channels the same ones";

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
    /// One streaming service per stream that may run beside the primary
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
            services: (0..MAX_STREAMS_BESIDE).map(|_| Arc::new(make())).collect(),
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
        } = route(resolved, profiles, &set, primary, self.canvases.as_ref());
        let demand = CanvasDemand {
            canvases: &set,
            outputs: &routes,
            previews: &[],
        };
        let planned = plan(&demand, &|_| Vec::new());
        here.extend(take_refused(&set, &planned, &mut targets));
        let mut elsewhere = 0;
        let mut state = State::default();
        let mut on_program = Vec::new();
        for (run, session) in streams_of(&planned) {
            let mut ids = destinations_of(session);
            let mut placed = take_in_order(&mut targets, &ids);
            let name = set.get(run.canvas).map_or("", |canvas| canvas.name());
            // Its canvas's shared encoder can take its destinations: the
            // program's, or the session after it.
            let spare = for_sound(session) && (run.canvas == primary || has_shared(run));
            let outputs = match self.outputs_of(run.canvas, session.profile.as_ref()) {
                Ok(outputs) => outputs,
                Err(_) if spare => {
                    leave_on_shared(run.canvas, primary, placed, &mut here, &mut waiting);
                    continue;
                }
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
            // One of the primary canvas waits on the program instead, and
            // one of a canvas with a shared encoder on that one.
            if !spare {
                let joining = take_waiting(&mut waiting, run.canvas);
                ids.extend(joining.iter().map(|(_, (id, _))| *id));
                placed.extend(joining);
                placed.sort_by_key(|(at, _)| *at);
            }
            let (order, mut group): (Vec<usize>, Vec<ResolvedTarget>) = placed.into_iter().unzip();
            let count = group.len();
            let slot = state.running.len();
            if let Err(reason) = self.start_canvas(slot, &outputs, &mut group, profiles) {
                if spare && !group.is_empty() {
                    let placed = order.into_iter().zip(group).collect();
                    leave_on_shared(run.canvas, primary, placed, &mut here, &mut waiting);
                    continue;
                }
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

    /// The outputs of a stream of `canvas` with `encode`, the canvas's
    /// shared ones without it. A canvas recorded by an encoder that
    /// cannot change its rate streams from an encoder of its own instead.
    fn outputs_of(
        &self,
        canvas: CanvasId,
        encode: Option<&StreamEncode>,
    ) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        if let Some(encode) = encode {
            return self.canvases.stream_outputs(canvas, encode);
        }
        let shared = self.canvases.outputs(canvas)?;
        if shared.takes_a_stream() || self.canvases.stream_codecs(canvas).is_none() {
            return Ok(shared);
        }
        self.canvases
            .stream_outputs(canvas, &StreamEncode::default())
    }

    /// Stream `group` from `outputs` through the service of `slot`, at
    /// the lowest bitrate the group asks for, each destination's codec
    /// checked against the canvas's encoder. The group is emptied, unless
    /// the pipeline did not open for it.
    fn start_canvas(
        &self,
        slot: usize,
        outputs: &ProgramOutputs,
        group: &mut Vec<ResolvedTarget>,
        profiles: &StreamProfiles,
    ) -> Result<(), String> {
        let streaming = self
            .services
            .get(slot)
            .ok_or_else(|| TOO_MANY_STREAMS.to_owned())?;
        let max_kbps = profiles.bitrate_cap(group);
        let gate = |target: &PublishTarget, layout: &StreamLayout| {
            profiles.codec_gate(target, layout)?;
            platform_gate(target, layout)
        };
        outputs
            .start_stream_routed(max_kbps, |layout, audio| {
                streaming.start_routed(std::mem::take(group), layout, &audio, &gate)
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

    /// What each of these streams lost or left out on this computer.
    #[must_use]
    pub fn healths(&self) -> Vec<StreamHealth> {
        self.lock()
            .running
            .iter()
            .filter_map(|running| running.outputs.stream_health())
            .collect()
    }

    /// The canvas other than the program's that each of `destinations`
    /// takes with `profiles` on the saved set; `None` for the program's.
    #[must_use]
    pub fn beside(
        &self,
        destinations: &[DestinationId],
        profiles: &StreamProfiles,
    ) -> Vec<Option<CanvasId>> {
        let (set, primary) = (self.canvases.canvas_set(), self.canvases.primary());
        let unresolved = |id| Err(DestinationError::NotFound(id));
        destinations
            .iter()
            .map(|&id| {
                canvas_of(&unresolved(id), id, profiles, set.as_ref()?)
                    .ok()?
                    .filter(|canvas| Some(*canvas) != primary)
            })
            .collect()
    }

    /// The video bitrate of the encoder the destinations of `canvas` share
    /// at `max_kbps` at most, when it is known before it starts.
    #[must_use]
    pub fn shared_kbps(&self, canvas: CanvasId, max_kbps: Option<u32>) -> Option<u32> {
        let outputs = self.canvases.outputs(canvas).ok()?;
        let planned = outputs.planned_stream(max_kbps).video_kbps;
        planned.or_else(|| outputs.start_kbps(max_kbps))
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

    /// The status of every destination of the canvases' streams shown.
    #[must_use]
    pub fn statuses(&self) -> Vec<DestinationStatus> {
        self.shown()
            .iter()
            .flat_map(|service| service.statuses())
            .collect()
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

/// A destination with its place in the user's order.
type Placed = (usize, ResolvedTarget);

/// Destinations split by canvas, each with its place in the user's
/// order.
struct Routed {
    /// The ones the primary program streams, and the refused ones.
    here: Vec<(usize, ResolvedTarget)>,
    /// A route per destination streamed elsewhere, with the encode of its
    /// own it asks for, if any.
    routes: Vec<OutputRoute<Option<StreamEncode>>>,
    /// The destinations of `routes`.
    targets: Vec<(usize, ResolvedTarget)>,
    /// The destinations of another canvas that did not resolve, with the
    /// canvas each takes: they alone never start it.
    waiting: Vec<(CanvasId, (usize, ResolvedTarget))>,
}

/// Split `resolved` by the canvas each destination's profile takes on
/// `set`, and the ones of each canvas by the encode they ask for, where
/// `canvases` make encodes of their own for them.
fn route(
    resolved: Vec<ResolvedTarget>,
    profiles: &StreamProfiles,
    set: &CanvasSet,
    primary: CanvasId,
    canvases: &dyn CanvasOutputs,
) -> Routed {
    let mut placed: Vec<(CanvasId, usize, ResolvedTarget)> = Vec::new();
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
            Ok(Some(canvas)) if target.is_ok() => {
                placed.push((canvas, at, (destination, target)));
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
    let encodes = encodes_of(&placed, profiles, set, primary, canvases);
    for ((canvas, at, target), encode) in placed.into_iter().zip(encodes) {
        if canvas == primary && encode.is_none() {
            routed.here.push((at, target));
            continue;
        }
        routed.routes.push(OutputRoute {
            output: OutputId::Destination(target.0),
            canvas,
            profile: encode,
        });
        routed.targets.push((at, target));
    }
    routed
}

/// The encode of its own each of `placed` streams, `None` for its
/// canvas's shared one ([`sessions`]), in their order.
fn encodes_of(
    placed: &[(CanvasId, usize, ResolvedTarget)],
    profiles: &StreamProfiles,
    set: &CanvasSet,
    primary: CanvasId,
    canvases: &dyn CanvasOutputs,
) -> Vec<Option<StreamEncode>> {
    let mut encodes = vec![None; placed.len()];
    for canvas in set.enabled().map(ConfiguredCanvas::id) {
        let members: Vec<usize> = (0..placed.len())
            .filter(|at| placed[*at].0 == canvas)
            .collect();
        if members.is_empty() {
            continue;
        }
        let Some(codecs) = canvases.stream_codecs(canvas) else {
            continue;
        };
        let asking: Vec<Asking> = members
            .iter()
            .map(|at| {
                let (destination, target) = &placed[*at].2;
                let platform = target.as_ref().ok().map(|target| &target.platform);
                Asking {
                    encode: StreamEncode::asked(
                        &profiles.of(*destination),
                        platform,
                        set,
                        canvas,
                        &codecs,
                    ),
                    cap_kbps: platform
                        .and_then(platform::find)
                        .and_then(|info| info.limits)
                        .map(|limits| limits.max_video_kbps),
                }
            })
            .collect();
        let shared = canvases.outputs(canvas).ok();
        let shared_kbps = shared
            .as_ref()
            .and_then(|outputs| outputs.planned_stream(None).video_kbps);
        for (at, encode) in members.into_iter().zip(sessions(&asking, shared_kbps)) {
            // Not where a stream joins no recording ([`CanvasStreams::outputs_of`]):
            // the pipeline opened beside it has the sound.
            let no_sound = encode.is_none()
                && shared.as_ref().is_some_and(|outputs| {
                    needs_opus(&placed[at].2, outputs)
                        && (canvas == primary || outputs.takes_a_stream())
                });
            encodes[at] = encode.or_else(|| no_sound.then(StreamEncode::default));
        }
    }
    encodes
}

/// Whether `resolved` takes Opus only, and the pipeline `outputs` run was
/// opened without it.
fn needs_opus((destination, target): &ResolvedTarget, outputs: &ProgramOutputs) -> bool {
    target
        .as_ref()
        .is_ok_and(|target| target.protocol == Protocol::Whip)
        && outputs.lacks_sound_in(AudioCodec::Opus, *destination)
}

/// Whether `session` differs from its canvas's shared encoder by nothing: it
/// is there for its sound.
fn for_sound(session: &OwnSession) -> bool {
    session
        .profile
        .as_ref()
        .is_some_and(StreamEncode::is_shared)
}

/// Whether the shared encoder of `run`'s canvas has destinations.
fn has_shared(run: &CanvasRun<OwnEncode>) -> bool {
    run.sessions.iter().any(|session| session.profile.is_none())
}

/// The encode of its own a stream asks for; `None` is its canvas's shared
/// one.
type OwnEncode = Option<StreamEncode>;

/// The destinations of one such encode.
type OwnSession = EncoderSession<OwnEncode>;

/// The streams of `planned`: every canvas's sessions, its shared encoder
/// first, so that a destination waiting for its key waits there, but for a
/// session there for its sound, whose destinations it takes when that one
/// cannot start.
fn streams_of(planned: &CanvasPlan<OwnEncode>) -> Vec<(&CanvasRun<OwnEncode>, &OwnSession)> {
    let mut streams = Vec::new();
    for run in &planned.runs {
        let mut sessions: Vec<_> = run.sessions.iter().collect();
        sessions.sort_by_key(|session| (!for_sound(session), session.profile.is_some()));
        streams.extend(sessions.into_iter().map(|session| (run, session)));
    }
    streams
}

/// The destinations `session` feeds, in order.
fn destinations_of<P>(session: &EncoderSession<P>) -> Vec<DestinationId> {
    session
        .outputs
        .iter()
        .filter_map(|output| match output {
            OutputId::Destination(id) => Some(*id),
            _ => None,
        })
        .collect()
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

/// The destinations `planned` refuses, taken out of `targets`, each with
/// the reason as its error.
fn take_refused(
    set: &CanvasSet,
    planned: &CanvasPlan<OwnEncode>,
    targets: &mut Vec<Placed>,
) -> Vec<Placed> {
    let mut taken = Vec::new();
    for refused in &planned.refused {
        let OutputId::Destination(destination) = refused.output else {
            continue;
        };
        for (at, (id, _)) in take_in_order(targets, &[destination]) {
            let error = refusal_error(set, refused.canvas, refused.reason);
            taken.push((at, (id, Err(error))));
        }
    }
    taken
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

/// Leave `placed` to the shared encoder of `canvas`: with the program's
/// destinations `here` on the `primary` one, else `waiting` for the
/// session after it.
fn leave_on_shared(
    canvas: CanvasId,
    primary: CanvasId,
    placed: Vec<Placed>,
    here: &mut Vec<Placed>,
    waiting: &mut Vec<(CanvasId, Placed)>,
) {
    warn!(
        canvas = canvas.get(),
        destinations = placed.len(),
        "no encoder of their own, with their sound: they stay on the shared one"
    );
    if canvas == primary {
        here.extend(placed);
    } else {
        waiting.extend(placed.into_iter().map(|entry| (canvas, entry)));
    }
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
        // The canvas's recording: as the program's refuses (ADR-0090).
        OutputError::RateSwitch(reason) => reason.trim_end_matches('.').to_owned(),
        OutputError::Paused => RESUME_FIRST.trim_end_matches('.').to_owned(),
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
        statuses.extend(self.streams.statuses());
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
