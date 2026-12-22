//! The owner of the monitor output (ADR-0254): plays the routing's
//! Monitor bus on its monitoring device while the user monitors an
//! input, and keeps feedback off it (ADR-0113, ADR-0199).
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
use openrecord_domain::audio_routing::NodeRef;
use tracing::{info, warn};

use crate::ports::audio::{AudioDeviceBackend, AudioDeviceError, AudioEndpointId};
use crate::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, MonitorOutputHandle, MonitorOutputRequest,
};
use crate::services::audio_plan::monitoring::monitor_output_request;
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

/// What the monitor output is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorOutputState {
    /// Nothing is monitored, or the owner stopped: no device is open.
    Off,
    /// The Monitor bus plays on this endpoint.
    Playing(AudioEndpointId),
    /// Monitoring is on but the output could not open.
    Failed(MonitorFailure),
}

/// Why the monitor output is not playing while monitoring is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorFailure {
    /// The monitoring device is not there.
    NoDevice,
    /// The engine refused: the bus would feed back into the device.
    Feedback,
    /// The engine refused the guarded plan.
    Plan,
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

#[derive(Default)]
struct State {
    /// The output the routing asks for while monitoring is on.
    wanted: Option<MonitorOutputRequest>,
    /// Whether the routing has a monitoring bus at all.
    has_bus: bool,
    open: Option<Open>,
    failed: Option<Failed>,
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

    /// The output the routing asks for, when its monitoring bus hears an
    /// input; and whether it has a monitoring bus.
    fn wanted(&self) -> (Option<MonitorOutputRequest>, bool) {
        let Some(request) = monitor_output_request(&self.routing.document()) else {
            return (None, false);
        };
        let hears_input = self
            .routing
            .heard_on_monitor()
            .iter()
            .any(|node| matches!(node, NodeRef::Input(_)));
        (hears_input.then_some(request), true)
    }

    /// Bring the output in line with the routing and the devices.
    fn reconcile(&self, changes: Changes) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        if changes.routing {
            (state.wanted, state.has_bus) = self.wanted();
        }
        if changes.devices {
            self.guard.invalidate();
        }
        if let Some(open) = &state.open {
            let ended = open.handle.has_ended();
            let unwanted = state.wanted.as_ref() != Some(&open.request);
            let moved = changes.devices
                && !matches!(
                    self.guard.resolve(&open.request.device),
                    Ok(now) if now.endpoint.id == *open.handle.endpoint()
                );
            if ended || unwanted || moved {
                self.close(&mut state);
            }
        }
        if state.open.is_none() {
            match state.wanted.clone() {
                Some(request) => {
                    let retry = state.failed.as_ref().is_none_or(|failed| {
                        failed.request != request
                            || changes.routing
                            || changes.devices
                            || (failed.failure != MonitorFailure::Feedback
                                && failed.at.elapsed() >= RETRY)
                    });
                    if retry {
                        // Opening guards the plan for its device first.
                        self.open(&mut state, request);
                        return;
                    }
                }
                None => state.failed = None,
            }
        }
        let rerecorded = state.open.is_some() && self.guard.recording_changed();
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
    /// then open the output there.
    fn open(&self, state: &mut State, request: MonitorOutputRequest) {
        let fail = |state: &mut State, request: MonitorOutputRequest, failure: MonitorFailure| {
            self.guard.set_playing(None);
            if state.failed.as_ref().is_none_or(|f| f.failure != failure) {
                warn!(reason = failure.name(), "the monitor output is not playing");
            }
            state.failed = Some(Failed {
                request,
                failure,
                at: Instant::now(),
            });
        };
        let Ok(output) = self.guard.resolve(&request.device) else {
            return fail(state, request, MonitorFailure::NoDevice);
        };
        let endpoint = output.endpoint.id.clone();
        self.guard.set_playing(Some(output));
        if self.routing.resend().is_err() {
            return fail(state, request, MonitorFailure::Plan);
        }
        match self.engine.open_monitor_output(request.clone()) {
            Ok(handle) if *handle.endpoint() == endpoint => {
                info!("monitor output playing");
                state.failed = None;
                state.open = Some(Open { request, handle });
            }
            Ok(handle) => {
                // The device moved between the guard and the open: the
                // plan was not guarded for this one.
                handle.stop();
                fail(state, request, MonitorFailure::NoDevice);
            }
            Err(error) => fail(state, request, MonitorFailure::of(&error)),
        }
    }

    fn close(&self, state: &mut State) {
        if let Some(open) = state.open.take() {
            open.handle.stop();
            self.guard.set_playing(None);
            info!("monitor output closed");
        }
    }

    fn state(&self) -> MonitorOutputState {
        let state = self.lock();
        match (&state.open, &state.failed) {
            (Some(open), _) => MonitorOutputState::Playing(open.handle.endpoint().clone()),
            (None, Some(failed)) if state.wanted.is_some() => {
                MonitorOutputState::Failed(failed.failure)
            }
            _ => MonitorOutputState::Off,
        }
    }

    fn stop(&self) {
        let mut state = self.lock();
        self.close(&mut state);
        state.stopped = true;
        state.wanted = None;
    }
}

fn error_kind(error: &AudioRoutingError) -> &'static str {
    match error {
        AudioRoutingError::Engine(AudioEngineError::Feedback(_)) => "feedback",
        AudioRoutingError::Engine(_) => "engine",
        _ => "routing",
    }
}

/// The monitor output of one routing and one engine (see the module).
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

    /// What the output is doing now.
    #[must_use]
    pub fn state(&self) -> MonitorOutputState {
        self.owner.state()
    }

    /// End the watcher and close the output, once; later calls do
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
                warn!("the monitor output's watcher panicked");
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
