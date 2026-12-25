//! The feedback guard on every plan the routing sends (ADR-0254,
//! ADR-0113): for each bus played on a device, the monitoring bus or a
//! device output, what would feed back into the device the routing gives
//! it, or into the one it plays on now, is muted on that bus before the
//! engine runs the plan. So is what would come back through the device of
//! another such bus (ADR-0323). A source counts on the device it
//! names and on the one the engine records for it now: they differ while
//! a switch fails and the engine keeps the former stream.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::audio_routing::{BusId, RoutingDocument};
use tracing::{info, warn};

use crate::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointId, AudioFlow, EndpointSelector, StreamMode,
};
use crate::ports::audio_engine::{
    AudioEnginePort, MixPlan, MonitorOutputRequest, NodeKey, SourceKey, SourcePlan,
};
use crate::services::audio_plan::monitoring::{
    feedback_loops, feedback_risks_recording, guard_monitor_bus, output_requests, FeedbackRisk,
    MonitorOutput,
};
use crate::services::audio_routing::PlanGuard;

/// What the guard found for one set of outputs and sources.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// The sources that record a device each bus plays on.
    Risks(Vec<(BusId, Vec<FeedbackRisk>)>),
    /// The devices could not be read: mute every feed into every bus
    /// played on a device, since none can be shown to be safe.
    Blocked,
}

/// What a verdict was computed for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    /// Each bus, the device the routing gives it (`None`: none any more)
    /// and the one it plays on.
    outputs: Vec<(BusId, Option<EndpointSelector>, Option<AudioEndpointId>)>,
    sources: Vec<(SourceKey, EndpointSelector, StreamMode)>,
    /// The endpoint the engine records for each of them.
    recording: Vec<(SourceKey, AudioEndpointId)>,
}

impl Key {
    fn of(
        requests: Vec<MonitorOutputRequest>,
        playing: &[Played],
        sources: &[SourcePlan],
        recording: Vec<(SourceKey, AudioEndpointId)>,
    ) -> Self {
        let asked: Vec<(BusId, EndpointSelector)> = requests
            .iter()
            .map(|request| (request.bus, request.device.clone()))
            .collect();
        let left = playing
            .iter()
            .filter(|played| !asked.iter().any(|(bus, device)| played.is_of(*bus, device)));
        Self {
            outputs: requests
                .into_iter()
                .map(|request| {
                    let on = playing_on(playing, request.bus, &request.device);
                    let on = on.map(|output| output.endpoint.id.clone());
                    (request.bus, Some(request.device), on)
                })
                // An output whose device was taken away plays on until its
                // owner closes it.
                .chain(left.map(|played| (played.bus, None, Some(played.output.endpoint.id.clone()))))
                .collect(),
            sources: sources
                .iter()
                .map(|source| (source.key, source.endpoint.clone(), source.mode))
                .collect(),
            recording,
        }
    }
}

/// A device a bus plays on, while that output is open.
#[derive(Debug)]
struct Played {
    bus: BusId,
    /// The device asked for, which tells apart the outputs of a bus
    /// played on several.
    device: EndpointSelector,
    output: MonitorOutput,
}

impl Played {
    fn is_of(&self, bus: BusId, device: &EndpointSelector) -> bool {
        self.bus == bus && self.device == *device
    }
}

/// The endpoint `bus` plays on for `device`, while that output is open.
fn playing_on<'a>(
    playing: &'a [Played],
    bus: BusId,
    device: &EndpointSelector,
) -> Option<&'a MonitorOutput> {
    playing
        .iter()
        .find(|played| played.is_of(bus, device))
        .map(|played| &played.output)
}

#[derive(Debug, Default)]
struct State {
    /// The devices the buses play on, while their outputs are open.
    playing: Vec<Played>,
    /// The last verdict, until the devices change.
    cached: Option<(Key, Verdict)>,
    /// Feeds muted on the last guarded plan, to log changes only.
    muted: usize,
}

/// Mutes what would feed back on the buses played on a device (see the
/// module).
///
/// What it read of the devices is kept until the plan's sources, the
/// devices the engine records for them, the devices of the buses or those
/// they play on change, or [`invalidate`](Self::invalidate) says the
/// devices did: a fader drag does not list the devices again.
pub struct MonitorGuard {
    backend: Arc<dyn AudioDeviceBackend>,
    engine: Arc<dyn AudioEnginePort>,
    state: Mutex<State>,
}

impl std::fmt::Debug for MonitorGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MonitorGuard")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl MonitorGuard {
    /// A guard reading the devices of `backend`, for the plans `engine`
    /// runs.
    #[must_use]
    pub fn new(backend: Arc<dyn AudioDeviceBackend>, engine: Arc<dyn AudioEnginePort>) -> Self {
        Self {
            backend,
            engine,
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The devices changed (a default device, an endpoint added or
    /// removed): the next plan is checked against them again.
    pub fn invalidate(&self) {
        self.lock().cached = None;
    }

    /// The endpoints the engine records now for the sources `wanted`
    /// accepts.
    fn recording(&self, wanted: impl Fn(SourceKey) -> bool) -> Vec<(SourceKey, AudioEndpointId)> {
        self.engine
            .metrics()
            .sources
            .into_iter()
            .filter(|source| wanted(source.key))
            .filter_map(|source| Some((source.key, source.endpoint?)))
            .collect()
    }

    /// Whether the last plan was guarded for other devices than those the
    /// engine records or the buses play on now.
    pub(super) fn recording_changed(&self) -> bool {
        self.lock().cached.as_ref().is_none_or(|(key, _)| {
            let planned = |source| key.sources.iter().any(|(planned, ..)| *planned == source);
            self.recording(planned) != key.recording
        })
    }

    /// The endpoint `bus` plays on now for `device`, one of the devices it
    /// is asked to play on (`None`: that output is closed).
    /// Plans are guarded for it as well as for the device the routing
    /// gives the bus, so a plan sent while the output still plays on its
    /// former device cannot feed back into that one either.
    pub fn set_playing(
        &self,
        bus: BusId,
        device: &EndpointSelector,
        output: Option<MonitorOutput>,
    ) {
        let mut state = self.lock();
        if output.is_none() && playing_on(&state.playing, bus, device).is_none() {
            return;
        }
        state.playing.retain(|played| !played.is_of(bus, device));
        state.playing.extend(output.map(|output| Played {
            bus,
            device: device.clone(),
            output,
        }));
        state.cached = None;
    }

    /// The device `selector` resolves to now, as the engine resolves it
    /// when it opens the output: a render endpoint and its physical
    /// device.
    ///
    /// # Errors
    ///
    /// The backend's error, [`AudioDeviceError::WrongFlow`] for a
    /// capture endpoint.
    pub fn resolve(&self, selector: &EndpointSelector) -> Result<MonitorOutput, AudioDeviceError> {
        resolve(self.backend.as_ref(), selector)
    }

    fn verdict(&self, key: &Key, playing: &[Played], plan: &MixPlan) -> Verdict {
        let mut found: Vec<(BusId, Vec<FeedbackRisk>)> = Vec::with_capacity(key.outputs.len());
        for (bus, device, endpoint) in &key.outputs {
            let on = playing
                .iter()
                .filter(|played| played.bus == *bus)
                .map(|played| &played.output)
                .find(|output| Some(&output.endpoint.id) == endpoint.as_ref());
            let Some(risks) = self.risks(key, device.as_ref(), on, plan) else {
                return Verdict::Blocked;
            };
            // What feeds back into one device of a bus is kept off the
            // bus, so off its other devices too: they play one mix.
            match found.iter_mut().find(|(known, _)| known == bus) {
                Some((_, known)) => {
                    known.extend(
                        risks
                            .into_iter()
                            .filter(|r| !known.contains(r))
                            .collect::<Vec<_>>(),
                    );
                }
                None => found.push((*bus, risks)),
            }
        }
        Verdict::Risks(found)
    }

    /// The sources that record `device` or the one played on now; `None`
    /// when the devices could not be read.
    fn risks(
        &self,
        key: &Key,
        device: Option<&EndpointSelector>,
        playing: Option<&MonitorOutput>,
        plan: &MixPlan,
    ) -> Option<Vec<FeedbackRisk>> {
        let backend = self.backend.as_ref();
        let recording = |output: &MonitorOutput| {
            feedback_risks_recording(backend, &plan.sources, &key.recording, output).ok()
        };
        let resolved = device.map(|device| resolve(backend, device));
        let mut risks = match resolved.transpose() {
            Ok(output) => output.map_or(Some(Vec::new()), |output| recording(&output))?,
            // The device is not there: nothing plays on it.
            Err(
                AudioDeviceError::NotFound
                | AudioDeviceError::NoDefaultEndpoint(_)
                | AudioDeviceError::WrongFlow { .. },
            ) => Vec::new(),
            Err(_) => return None,
        };
        if let Some(playing) = playing {
            for risk in recording(playing)? {
                if !risks.contains(&risk) {
                    risks.push(risk);
                }
            }
        }
        Some(risks)
    }
}

/// [`MonitorGuard::resolve`].
pub(super) fn resolve(
    backend: &dyn AudioDeviceBackend,
    selector: &EndpointSelector,
) -> Result<MonitorOutput, AudioDeviceError> {
    let resolved = backend.resolve(selector)?;
    if resolved.info.flow != AudioFlow::Render {
        return Err(AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: resolved.info.flow,
        });
    }
    let physical_device = backend
        .endpoint_details(&resolved.info.id)
        .ok()
        .and_then(|details| details.physical_device);
    Ok(MonitorOutput {
        endpoint: resolved.info,
        matched_by_name: resolved.matched_by_name,
        buffer: None,
        physical_device,
    })
}

/// Mute every connection into the bus `monitor`.
fn mute_every_feed(plan: &mut MixPlan, monitor: BusId) -> usize {
    let key = NodeKey::Bus(monitor);
    let mut graph = plan.effective_graph().into_owned();
    let mut muted = 0;
    for connection in graph.connections.iter_mut().filter(|c| c.to == key) {
        connection.muted = true;
        muted += 1;
    }
    if muted > 0 {
        plan.graph = Some(graph);
    }
    muted
}

impl PlanGuard for MonitorGuard {
    fn guard(&self, document: &RoutingDocument, plan: &mut MixPlan) {
        let requests = output_requests(document);
        let mut state = self.lock();
        if requests.is_empty() && state.playing.is_empty() {
            return;
        }
        let key = Key::of(
            requests,
            &state.playing,
            &plan.sources,
            self.recording(|key| plan.sources.iter().any(|source| source.key == key)),
        );
        let mut buses: Vec<BusId> = key.outputs.iter().map(|(bus, ..)| *bus).collect();
        buses.sort_unstable();
        buses.dedup();
        let verdict = match &state.cached {
            Some((cached, verdict)) if *cached == key => verdict.clone(),
            _ => {
                let verdict = self.verdict(&key, &state.playing, plan);
                state.cached = Some((key, verdict.clone()));
                verdict
            }
        };
        let muted: usize = match &verdict {
            Verdict::Risks(risks) => {
                let loops = feedback_loops(&plan.effective_graph(), risks);
                loops
                    .iter()
                    .map(|(bus, risks)| guard_monitor_bus(plan, *bus, risks).len())
                    .sum()
            }
            Verdict::Blocked => buses.iter().map(|bus| mute_every_feed(plan, *bus)).sum(),
        };
        if muted != state.muted {
            state.muted = muted;
            // Counts only: labels and devices stay out of the log.
            if verdict == Verdict::Blocked {
                warn!(
                    muted,
                    "the audio devices could not be read: no bus plays on a device"
                );
            } else {
                info!(muted, "feeds muted to prevent feedback");
            }
        }
    }
}
