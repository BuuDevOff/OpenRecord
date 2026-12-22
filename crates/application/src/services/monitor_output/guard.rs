//! The feedback guard on every plan the routing sends (ADR-0254,
//! ADR-0113): what would feed back into the monitoring device, or into
//! the device the monitor output plays on now, is muted on the Monitor
//! bus before the engine runs the plan. A source counts on the device it
//! names and on the one the engine records for it now: they differ while
//! a switch fails and the engine keeps the former stream.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::audio_routing::{BusId, RoutingDocument};
use tracing::{info, warn};

use crate::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointId, AudioFlow, EndpointSelector, StreamMode,
};
use crate::ports::audio_engine::{AudioEnginePort, MixPlan, NodeKey, SourceKey, SourcePlan};
use crate::services::audio_plan::monitoring::{
    feedback_risks_recording, guard_monitor_bus, monitoring_device, FeedbackRisk, MonitorOutput,
};
use crate::services::audio_routing::PlanGuard;

/// What the guard decided for one routing device, one playing device
/// and one set of sources.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// Mute the feeds of these sources into the Monitor bus.
    Risks(Vec<FeedbackRisk>),
    /// The devices could not be read: mute every feed into the Monitor
    /// bus, since none can be shown to be safe.
    Blocked,
}

/// What a verdict was computed for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    device: EndpointSelector,
    playing: Option<AudioEndpointId>,
    sources: Vec<(SourceKey, EndpointSelector, StreamMode)>,
    /// The endpoint the engine records for each of them.
    recording: Vec<(SourceKey, AudioEndpointId)>,
}

impl Key {
    fn of(
        device: EndpointSelector,
        playing: Option<&MonitorOutput>,
        sources: &[SourcePlan],
        recording: Vec<(SourceKey, AudioEndpointId)>,
    ) -> Self {
        Self {
            device,
            playing: playing.map(|output| output.endpoint.id.clone()),
            sources: sources
                .iter()
                .map(|source| (source.key, source.endpoint.clone(), source.mode))
                .collect(),
            recording,
        }
    }
}

#[derive(Debug, Default)]
struct State {
    /// The device the monitor output plays on, while it is open.
    playing: Option<MonitorOutput>,
    /// The last verdict, until the devices change.
    cached: Option<(Key, Verdict)>,
    /// Feeds muted on the last guarded plan, to log changes only.
    muted: usize,
}

/// Mutes on the Monitor bus what would feed back (see the module).
///
/// The verdict is kept until the plan's sources, the devices the engine
/// records for them, the monitoring device or the playing device change, or [`invalidate`](Self::invalidate)
/// says the devices did: a fader drag does not list the devices again.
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

    /// Whether the engine records other devices than when the last plan
    /// was guarded: that plan is then guarded for the wrong ones.
    pub(super) fn recording_changed(&self) -> bool {
        self.lock().cached.as_ref().is_some_and(|(key, _)| {
            let planned = |source| key.sources.iter().any(|(planned, ..)| *planned == source);
            self.recording(planned) != key.recording
        })
    }

    /// The device the monitor output plays on now (`None`: it is
    /// closed). Plans are guarded for it as well as for the routing's
    /// monitoring device, so a plan sent while the output still plays on
    /// its former device cannot feed back into that one either.
    pub fn set_playing(&self, output: Option<MonitorOutput>) {
        let mut state = self.lock();
        state.playing = output;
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

    fn verdict(&self, key: &Key, playing: Option<&MonitorOutput>, plan: &MixPlan) -> Verdict {
        let backend = self.backend.as_ref();
        let mut risks: Vec<FeedbackRisk> = Vec::new();
        match resolve(backend, &key.device) {
            Ok(output) => {
                match feedback_risks_recording(backend, &plan.sources, &key.recording, &output) {
                    Ok(found) => risks.extend(found),
                    Err(_) => return Verdict::Blocked,
                }
            }
            // The monitoring device is not there: nothing plays on it.
            Err(
                AudioDeviceError::NotFound
                | AudioDeviceError::NoDefaultEndpoint(_)
                | AudioDeviceError::WrongFlow { .. },
            ) => {}
            Err(_) => return Verdict::Blocked,
        }
        if let Some(playing) = playing {
            match feedback_risks_recording(backend, &plan.sources, &key.recording, playing) {
                Ok(found) => {
                    for risk in found {
                        if !risks.contains(&risk) {
                            risks.push(risk);
                        }
                    }
                }
                Err(_) => return Verdict::Blocked,
            }
        }
        Verdict::Risks(risks)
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
        let Some(bus) = document.monitoring_bus().map(|bus| bus.id) else {
            return;
        };
        let mut state = self.lock();
        let key = Key::of(
            monitoring_device(document),
            state.playing.as_ref(),
            &plan.sources,
            self.recording(|key| plan.sources.iter().any(|source| source.key == key)),
        );
        let verdict = match &state.cached {
            Some((cached, verdict)) if *cached == key => verdict.clone(),
            _ => {
                let verdict = self.verdict(&key, state.playing.as_ref(), plan);
                state.cached = Some((key, verdict.clone()));
                verdict
            }
        };
        let muted = match &verdict {
            Verdict::Risks(risks) => guard_monitor_bus(plan, bus, risks).len(),
            Verdict::Blocked => mute_every_feed(plan, bus),
        };
        if muted != state.muted {
            state.muted = muted;
            // Counts only: labels and devices stay out of the log.
            if verdict == Verdict::Blocked {
                warn!(
                    muted,
                    "the audio devices could not be read: the monitor hears nothing"
                );
            } else {
                info!(muted, "monitor feeds muted to prevent feedback");
            }
        }
    }
}
