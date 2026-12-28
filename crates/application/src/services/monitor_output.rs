//! The owner of the buses played on a device: the routing's Monitor bus
//! on its monitoring device while the user monitors an input (ADR-0254),
//! and each device output on the device chosen for it while it hears an
//! input (ADR-0323). It keeps feedback off them (ADR-0113, ADR-0199).
//! The monitoring bus plays on several devices at once when the user
//! chose them, a headset each (ADR-0361). What is said of the monitor
//! below holds for each device of each bus, one apart from the other.
//!
//! - **Guard.** Every plan the routing service sends goes through a
//!   [`MonitorGuard`] first ([`AudioRoutingService::set_plan_guard`]):
//!   a loopback of the monitoring device, or a microphone of the same
//!   physical device, is muted on the Monitor bus, for the routing's
//!   monitoring device and for the device the output plays on now.
//! - **When.** The output is open only while the routing has a
//!   monitoring bus and that bus hears at least one input: the user
//!   turned monitoring on from a mixer strip or the routing matrix
//!   (ADR-0154). Otherwise no playback device is opened.
//! - **Reopen.** A watcher thread follows the routing's revision and the
//!   backend's device events. The output is closed, the plan guarded
//!   again and the output reopened when the monitoring device changes,
//!   when the device a default selector names changes, or when the
//!   stream ends on its own (device lost). Order: close, guard, open.
//!   The plan is also guarded again when the engine records another
//!   device than it did, which can come well after the device event.
//! - **Refusals.** An open the engine refuses for feedback is not tried
//!   again before the routing or the devices change; any other failure
//!   is tried again every [`RETRY`].
//! - **Stop.** [`MonitorOutputs::stop`] ends the watcher and closes the
//!   output; call it before the engine shuts down.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, never, select, Receiver, Sender};
use openrecord_domain::audio_routing::BusId;
use tracing::{error, info, warn};

use crate::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointId, EndpointSelector,
};
use crate::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, MonitorOutputHandle, MonitorOutputRequest,
};
use crate::services::audio_plan::monitoring::output_requests;
use crate::services::audio_routing::{AudioRoutingError, AudioRoutingService};

mod devices;
mod guard;

pub use devices::BackendPlaybackDevices;
pub use guard::MonitorGuard;

/// How often the watcher looks at the routing and the open output.
pub const TICK: Duration = Duration::from_millis(200);

/// How long a failed open waits before it is tried again, when nothing
/// changed. A refusal for feedback waits for a change instead.
pub const RETRY: Duration = Duration::from_secs(2);

/// What the output of a bus is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorOutputState {
    /// The bus hears nothing, has no device, or the owner stopped: no
    /// device is open.
    Off,
    /// The bus plays on this endpoint.
    Playing(AudioEndpointId),
    /// The output is wanted but could not open.
    Failed(MonitorFailure),
}

/// Why an output is not playing while it is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorFailure {
    /// Its device is not there.
    NoDevice,
    /// The engine refused: the bus would feed back into the device.
    Feedback,
    /// The engine refused the guarded plan.
    Plan,
    /// Another output of the bus plays on that device already: twice
    /// there would be twice as loud.
    AlreadyPlaying,
    /// The engine or the device could not open the output.
    Open,
}

impl MonitorFailure {
    fn of(error: &AudioEngineError) -> Self {
        match error {
            AudioEngineError::Feedback(_) => Self::Feedback,
            AudioEngineError::Device(
                AudioDeviceError::NotFound
                | AudioDeviceError::NoDefaultEndpoint(_)
                | AudioDeviceError::DeviceLost,
            ) => Self::NoDevice,
            _ => Self::Open,
        }
    }

    /// Short name, for logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoDevice => "no-device",
            Self::Feedback => "feedback",
            Self::Plan => "plan",
            Self::AlreadyPlaying => "already-playing",
            Self::Open => "open",
        }
    }
}

struct Open {
    request: MonitorOutputRequest,
    handle: Box<dyn MonitorOutputHandle>,
}

struct Failed {
    request: MonitorOutputRequest,
    failure: MonitorFailure,
    at: Instant,
}

/// One bus played on one device: the monitoring bus on one of its
/// devices, or a device output.
struct Output {
    bus: BusId,
    /// The device asked for: a bus played on several has an output for
    /// each.
    device: EndpointSelector,
    /// What the routing asks for while the bus hears an input.
    wanted: Option<MonitorOutputRequest>,
    open: Option<Open>,
    failed: Option<Failed>,
}

impl Output {
    fn state(&self) -> MonitorOutputState {
        match (&self.open, &self.failed) {
            (Some(open), _) => MonitorOutputState::Playing(open.handle.endpoint().clone()),
            (None, Some(failed)) if self.wanted.is_some() => {
                MonitorOutputState::Failed(failed.failure)
            }
            _ => MonitorOutputState::Off,
        }
    }
}

#[derive(Default)]
struct State {
    /// The buses the routing plays on a device, and those still open that
    /// it does not any more.
    outputs: Vec<Output>,
    /// Whether the routing plays any bus on a device.
    has_bus: bool,
    stopped: bool,
}

/// What changed since the watcher last looked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Changes {
    routing: bool,
    devices: bool,
}

struct Owner {
    routing: Arc<AudioRoutingService>,
    engine: Arc<dyn AudioEnginePort>,
    backend: Arc<dyn AudioDeviceBackend>,
    guard: Arc<MonitorGuard>,
    state: Mutex<State>,
}

impl Owner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read what the routing asks for: each bus it plays on a device,
    /// wanted while the bus hears an input.
    fn read_routing(&self, state: &mut State) {
        let requests = output_requests(&self.routing.document());
        state.has_bus = !requests.is_empty();
        for output in &mut state.outputs {
            output.wanted = None;
        }
        for request in requests {
            let (bus, device) = (request.bus, request.device.clone());
            let wanted = self.routing.hears_input(bus).then_some(request);
            let same = |o: &&mut Output| o.bus == bus && o.device == device;
            match state.outputs.iter_mut().find(same) {
                Some(output) => output.wanted = wanted,
                None => state.outputs.push(Output {
                    bus,
                    device,
                    wanted,
                    open: None,
                    failed: None,
                }),
            }
        }
    }

    /// Bring the outputs in line with the routing and the devices.
    fn reconcile(&self, changes: Changes) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        if changes.routing {
            self.read_routing(&mut state);
        }
        if changes.devices {
            self.guard.invalidate();
        }
        for output in &mut state.outputs {
            if let Some(open) = &output.open {
                let ended = open.handle.has_ended();
                let unwanted = output.wanted.as_ref() != Some(&open.request);
                let moved = changes.devices
                    && !matches!(
                        self.guard.resolve(&open.request.device),
                        Ok(now) if now.endpoint.id == *open.handle.endpoint()
                    );
                if ended || unwanted || moved {
                    self.close(output);
                }
            }
        }
        let mut resent = false;
        for index in 0..state.outputs.len() {
            if state.outputs[index].open.is_some() {
                continue;
            }
            let taken: Vec<AudioEndpointId> = state
                .outputs
                .iter()
                .filter(|other| other.bus == state.outputs[index].bus)
                .filter_map(|other| Some(other.open.as_ref()?.handle.endpoint().clone()))
                .collect();
            let output = &mut state.outputs[index];
            let Some(request) = output.wanted.clone() else {
                output.failed = None;
                continue;
            };
            let retry = output.failed.as_ref().is_none_or(|failed| {
                failed.request != request
                    || changes.routing
                    || changes.devices
                    || (failed.failure != MonitorFailure::Feedback && failed.at.elapsed() >= RETRY)
            });
            if retry {
                // Opening guards the plan for its device first.
                resent |= self.open(output, request, &taken);
            }
        }
        state
            .outputs
            .retain(|output| output.wanted.is_some() || output.open.is_some());
        if resent {
            return;
        }
        let playing = state.outputs.iter().any(|output| output.open.is_some());
        let rerecorded = playing && self.guard.recording_changed();
        if (changes.devices || rerecorded) && state.has_bus {
            // What feeds back depends on the devices selectors resolve
            // to, and on those the engine records: guard the running
            // plan for them again.
            if let Err(error) = self.routing.resend() {
                warn!(
                    error = error_kind(&error),
                    "the guarded audio plan was refused"
                );
            }
        }
    }

    /// Guard the running plan for the device `request` resolves to,
    /// then open the output there, unless it is one of `taken`, which the
    /// bus plays on already. Whether the plan was sent again.
    fn open(
        &self,
        output: &mut Output,
        request: MonitorOutputRequest,
        taken: &[AudioEndpointId],
    ) -> bool {
        let bus = request.bus;
        let fail = |output: &mut Output, request: MonitorOutputRequest, failure: MonitorFailure| {
            self.guard.set_playing(bus, &request.device, None);
            if output.failed.as_ref().is_none_or(|f| f.failure != failure) {
                warn!(
                    bus = bus.get(),
                    reason = failure.name(),
                    "a bus is not playing on its device"
                );
            }
            output.failed = Some(Failed {
                request,
                failure,
                at: Instant::now(),
            });
        };
        let Ok(device) = self.guard.resolve(&request.device) else {
            fail(output, request, MonitorFailure::NoDevice);
            return false;
        };
        let endpoint = device.endpoint.id.clone();
        if taken.contains(&endpoint) {
            fail(output, request, MonitorFailure::AlreadyPlaying);
            return false;
        }
        self.guard.set_playing(bus, &request.device, Some(device));
        if self.routing.resend().is_err() {
            fail(output, request, MonitorFailure::Plan);
            return false;
        }
        match self.engine.open_monitor_output(request.clone()) {
            Ok(handle) if *handle.endpoint() == endpoint => {
                info!(bus = bus.get(), "a bus plays on its device");
                output.failed = None;
                output.open = Some(Open { request, handle });
            }
            Ok(handle) => {
                // The device moved between the guard and the open: the
                // plan was not guarded for this one.
                handle.stop();
                fail(output, request, MonitorFailure::NoDevice);
            }
            Err(error) => fail(output, request, MonitorFailure::of(&error)),
        }
        true
    }

    fn close(&self, output: &mut Output) {
        if let Some(open) = output.open.take() {
            open.handle.stop();
            self.guard
                .set_playing(output.bus, &open.request.device, None);
            info!(
                bus = output.bus.get(),
                "a bus stopped playing on its device"
            );
        }
    }

    /// What the output of `bus` is doing, the first that plays when it
    /// has several.
    fn state_of(&self, bus: BusId) -> MonitorOutputState {
        let state = self.lock();
        let mut states = state.outputs.iter().filter(|o| o.bus == bus);
        let first = states.next().map_or(MonitorOutputState::Off, Output::state);
        match first {
            MonitorOutputState::Playing(_) => first,
            _ => states
                .map(Output::state)
                .find(|state| matches!(state, MonitorOutputState::Playing(_)))
                .unwrap_or(first),
        }
    }

    /// What the output of `bus` on `device` is doing.
    fn state_on(&self, bus: BusId, device: &EndpointSelector) -> MonitorOutputState {
        let state = self.lock();
        let output = state
            .outputs
            .iter()
            .find(|output| output.bus == bus && output.device == *device);
        output.map_or(MonitorOutputState::Off, Output::state)
    }

    fn state(&self) -> MonitorOutputState {
        let bus = self.routing.document().monitoring_bus().map(|bus| bus.id);
        bus.map_or(MonitorOutputState::Off, |bus| self.state_of(bus))
    }

    fn stop(&self) {
        let mut state = self.lock();
        for output in &mut state.outputs {
            self.close(output);
        }
        state.stopped = true;
        state.outputs.clear();
    }
}

fn error_kind(error: &AudioRoutingError) -> &'static str {
    match error {
        AudioRoutingError::Engine(AudioEngineError::Feedback(_)) => "feedback",
        AudioRoutingError::Engine(_) => "engine",
        _ => "routing",
    }
}

/// The outputs of one routing and one engine (see the module).
pub struct MonitorOutputs {
    owner: Arc<Owner>,
    watcher: Mutex<Option<(Sender<()>, JoinHandle<()>)>>,
}

impl std::fmt::Debug for MonitorOutputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MonitorOutputs")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl MonitorOutputs {
    /// Guard every plan `routing` sends, attach `engine` to it, and
    /// start watching: the output opens on the devices of `backend` once
    /// the user monitors an input. Nothing is opened before then.
    ///
    /// # Errors
    ///
    /// What [`AudioRoutingService::attach_engine`] returns; nothing is
    /// watched then.
    pub fn attach(
        routing: Arc<AudioRoutingService>,
        engine: Arc<dyn AudioEnginePort>,
        backend: Arc<dyn AudioDeviceBackend>,
    ) -> Result<Self, AudioRoutingError> {
        let outputs = Self::attached(routing, engine, backend)?;
        outputs.watch();
        Ok(outputs)
    }

    /// [`attach`](Self::attach) without the watcher.
    fn attached(
        routing: Arc<AudioRoutingService>,
        engine: Arc<dyn AudioEnginePort>,
        backend: Arc<dyn AudioDeviceBackend>,
    ) -> Result<Self, AudioRoutingError> {
        let guard = Arc::new(MonitorGuard::new(Arc::clone(&backend), Arc::clone(&engine)));
        routing.set_plan_guard(Arc::clone(&guard) as _);
        routing.attach_engine(Arc::clone(&engine))?;
        Ok(Self {
            owner: Arc::new(Owner {
                routing,
                engine,
                backend,
                guard,
                state: Mutex::default(),
            }),
            watcher: Mutex::new(None),
        })
    }

    fn watch(&self) {
        let (stop, stopped) = bounded::<()>(0);
        let owner = Arc::clone(&self.owner);
        match std::thread::Builder::new()
            .name("openrecord-monitor-output".into())
            .spawn(move || run(&owner, &stopped))
        {
            Ok(handle) => {
                *self.watcher.lock().unwrap_or_else(PoisonError::into_inner) = Some((stop, handle));
            }
            Err(error) => warn!(%error, "the monitor output's watcher did not start"),
        }
    }

    /// What the output of `bus` is doing now: the monitoring bus or a
    /// device output.
    #[must_use]
    pub fn state_of(&self, bus: BusId) -> MonitorOutputState {
        self.owner.state_of(bus)
    }

    /// What the output of the monitoring bus is doing now on each of its
    /// devices, in the order of
    /// [`Monitoring::devices`](openrecord_domain::audio_routing::Monitoring::devices).
    #[must_use]
    pub fn monitor_states(&self) -> Vec<MonitorOutputState> {
        let document = self.owner.routing.document();
        let Some(bus) = document.monitoring_bus().map(|bus| bus.id) else {
            let devices = document.routes.monitoring.devices();
            return devices.map(|_| MonitorOutputState::Off).collect();
        };
        output_requests(&document)
            .iter()
            .filter(|request| request.bus == bus)
            .map(|request| self.owner.state_on(bus, &request.device))
            .collect()
    }

    /// What the monitor output is doing now, on the first of its devices
    /// that plays.
    #[must_use]
    pub fn state(&self) -> MonitorOutputState {
        self.owner.state()
    }

    /// End the watcher and close every output, once; later calls do
    /// nothing. Call it before the engine shuts down.
    pub fn stop(&self) {
        let watcher = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some((stop, handle)) = watcher {
            drop(stop);
            if handle.join().is_err() {
                error!("the monitor output's watcher panicked");
            }
        }
        self.owner.stop();
    }
}

impl Drop for MonitorOutputs {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The watcher: follow the routing and the devices until `stopped`
/// disconnects.
fn run(owner: &Owner, stopped: &Receiver<()>) {
    let (events, mut received) = bounded(64);
    // Registering for notifications opens no device.
    let subscription = owner.backend.subscribe(events).ok();
    if subscription.is_none() {
        warn!("no audio device notifications: the monitor output follows no device change");
    }
    let mut seen = owner.routing.revision();
    owner.reconcile(Changes {
        routing: true,
        devices: false,
    });
    loop {
        let mut changes = Changes::default();
        select! {
            recv(stopped) -> _ => return,
            recv(received) -> event => {
                if event.is_ok() {
                    changes.devices = true;
                    while received.try_recv().is_ok() {}
                } else {
                    // The backend dropped its end: no more events.
                    received = never();
                }
            }
            default(TICK) => {}
        }
        if subscription
            .as_ref()
            .is_some_and(|subscription| subscription.take_missed_events())
        {
            changes.devices = true;
        }
        let revision = owner.routing.revision();
        changes.routing = revision != seen;
        seen = revision;
        owner.reconcile(changes);
    }
}

#[cfg(test)]
mod tests;
