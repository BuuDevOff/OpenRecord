//! Device notifications.
//!
//! The server says that something about a device changed, not what. The
//! watching thread therefore lists the endpoints again and reports the
//! difference, which also covers a server that stopped (every endpoint
//! is removed) and one that starts later (they are added): the thread
//! looks for it again every two seconds.
//!
//! A new format is not reported: the server converts for the streams
//! already open, so none has to be opened again.

use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Sender, TrySendError};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription, AudioEndpointId,
    AudioEndpointInfo, AudioFlow, DeviceRole,
};
use pulseaudio::protocol::{Command, SubscriptionMask};
use rustix::event::{PollFd, PollFlags};

use super::connection::{Connection, Failure};
use super::devices;
use super::thread::backend_error;
use super::wake::Wake;
use super::wire;

/// Time between two attempts to reach a server that is not there.
const RETRY: Duration = Duration::from_secs(2);

/// Time given to the changes that come together (a card brings outputs,
/// inputs and new defaults) before the endpoints are listed.
const SETTLE: Duration = Duration::from_millis(50);

/// Longest wait for a change. Nothing happens then.
const IDLE: Duration = Duration::from_secs(3600);

/// A running notification thread; dropping it ends it.
#[derive(Debug)]
pub(super) struct Subscription {
    stop: Arc<Wake>,
    missed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioDeviceSubscription for Subscription {
    fn take_missed_events(&self) -> bool {
        self.missed.swap(false, Ordering::Relaxed)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.stop.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Report changes on `events`, from now on. A server that is not running
/// is no error: its devices are reported when it is.
pub(super) fn subscribe(
    events: Sender<AudioDeviceEvent>,
) -> Result<Subscription, AudioDeviceError> {
    let stop = Arc::new(
        Wake::new().map_err(|error| backend_error(format!("create the stop event: {error}")))?,
    );
    let missed = Arc::new(AtomicBool::new(false));
    // What is there now is the start of the comparison, read before the
    // caller goes on so that nothing changes unseen in between.
    let first = Watched::open().ok();
    let watcher = Watcher {
        known: first
            .as_ref()
            .map_or_default(|watched| watched.endpoints.clone()),
        events,
        missed: Arc::clone(&missed),
        stop: Arc::clone(&stop),
    };
    let thread = std::thread::Builder::new()
        .name("or-pulse-notify".into())
        .spawn(move || watcher.run(first))
        .map_err(|error| backend_error(format!("cannot spawn the notification thread: {error}")))?;
    Ok(Subscription {
        stop,
        missed,
        thread: Some(thread),
    })
}

/// A connection told of changes, and the endpoints it had when opened.
struct Watched {
    connection: Connection,
    endpoints: Vec<AudioEndpointInfo>,
}

impl Watched {
    fn open() -> Result<Self, Failure> {
        let mut connection = Connection::open()?;
        connection.acknowledge(&Command::Subscribe(
            SubscriptionMask::SINK
                | SubscriptionMask::SOURCE
                | SubscriptionMask::SERVER
                | SubscriptionMask::CARD,
        ))?;
        let endpoints = devices::list(&mut connection)?;
        Ok(Self {
            connection,
            endpoints,
        })
    }
}

struct Watcher {
    known: Vec<AudioEndpointInfo>,
    events: Sender<AudioDeviceEvent>,
    missed: Arc<AtomicBool>,
    stop: Arc<Wake>,
}

impl Watcher {
    fn run(mut self, first: Option<Watched>) {
        let mut watched = first;
        loop {
            if let Some(mut current) = watched.take() {
                self.update(std::mem::take(&mut current.endpoints));
                if self.follow(&mut current.connection).is_ok() {
                    return;
                }
                tracing::debug!("the sound server went away");
                self.update(Vec::new());
            }
            if self.stopped_within(RETRY) {
                return;
            }
            watched = Watched::open().ok();
        }
    }

    /// Report changes until stopped (`Ok`) or until the server is gone.
    fn follow(&mut self, connection: &mut Connection) -> Result<(), Failure> {
        loop {
            // Changes may have come with the answer to a list.
            if !connection.take_changed() {
                let mut descriptors = [
                    PollFd::new(&connection.socket, PollFlags::IN),
                    PollFd::from_borrowed_fd(self.stop.as_fd(), PollFlags::IN),
                ];
                wire::wait(&mut descriptors, IDLE)?;
                if !descriptors[1].revents().is_empty() {
                    return Ok(());
                }
                connection.receive_events()?;
                if !connection.take_changed() {
                    continue;
                }
            }
            if self.stopped_within(SETTLE) {
                return Ok(());
            }
            connection.receive_events()?;
            connection.take_changed();
            let endpoints = devices::list(connection)?;
            self.update(endpoints);
        }
    }

    fn stopped_within(&self, timeout: Duration) -> bool {
        let mut stop = [PollFd::from_borrowed_fd(self.stop.as_fd(), PollFlags::IN)];
        wire::wait(&mut stop, timeout).unwrap_or(false)
    }

    fn update(&mut self, endpoints: Vec<AudioEndpointInfo>) {
        for event in changes(&self.known, &endpoints) {
            // Never blocks; a full channel makes the engine rescan.
            if let Err(TrySendError::Full(_)) = self.events.try_send(event) {
                self.missed.store(true, Ordering::Relaxed);
            }
        }
        self.known = endpoints;
    }
}

fn default_of(endpoints: &[AudioEndpointInfo], flow: AudioFlow) -> Option<&AudioEndpointId> {
    endpoints
        .iter()
        .find(|endpoint| endpoint.flow == flow && endpoint.is_default_console)
        .map(|endpoint| &endpoint.id)
}

/// What happened between two lists: endpoints added, states, defaults,
/// then endpoints removed, so a new default is known before the old one
/// goes.
fn changes(before: &[AudioEndpointInfo], after: &[AudioEndpointInfo]) -> Vec<AudioDeviceEvent> {
    let mut events = Vec::new();
    for endpoint in after {
        match before.iter().find(|known| known.id == endpoint.id) {
            None => events.push(AudioDeviceEvent::Added(endpoint.id.clone())),
            Some(known) if known.state != endpoint.state => {
                events.push(AudioDeviceEvent::StateChanged {
                    id: endpoint.id.clone(),
                    state: endpoint.state,
                });
            }
            Some(_) => {}
        }
    }
    for flow in [AudioFlow::Render, AudioFlow::Capture] {
        let id = default_of(after, flow);
        if id != default_of(before, flow) {
            // The server has one default per direction, for every role.
            for role in [
                DeviceRole::Console,
                DeviceRole::Multimedia,
                DeviceRole::Communications,
            ] {
                events.push(AudioDeviceEvent::DefaultChanged {
                    flow,
                    role,
                    id: id.cloned(),
                });
            }
        }
    }
    for endpoint in before {
        if !after.iter().any(|kept| kept.id == endpoint.id) {
            events.push(AudioDeviceEvent::Removed(endpoint.id.clone()));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio::EndpointState;

    use super::*;

    fn endpoint(id: &str, flow: AudioFlow, default: bool) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: AudioEndpointId::new(id),
            name: id.into(),
            flow,
            state: EndpointState::Active,
            is_default_console: default,
            is_default_communications: default,
            device_format: None,
        }
    }

    #[test]
    fn the_difference_of_two_lists_is_reported() {
        let speakers = endpoint("speakers", AudioFlow::Render, true);
        let mic = endpoint("mic", AudioFlow::Capture, true);
        let before = [speakers.clone(), mic.clone()];
        assert_eq!(changes(&before, &before), []);

        let mut idle = speakers.clone();
        idle.is_default_console = false;
        let mut unplugged = mic.clone();
        unplugged.state = EndpointState::Unplugged;
        let headset = endpoint("headset", AudioFlow::Render, true);
        let after = [idle, headset.clone(), unplugged];
        let events = changes(&before, &after);
        assert_eq!(events[0], AudioDeviceEvent::Added(headset.id.clone()));
        assert_eq!(
            events[1],
            AudioDeviceEvent::StateChanged {
                id: mic.id.clone(),
                state: EndpointState::Unplugged
            }
        );
        assert_eq!(
            events[2],
            AudioDeviceEvent::DefaultChanged {
                flow: AudioFlow::Render,
                role: DeviceRole::Console,
                id: Some(headset.id)
            }
        );
        assert_eq!(events.len(), 5, "one default per role");
    }

    #[test]
    fn a_server_that_stops_removes_everything() {
        let before = [endpoint("speakers", AudioFlow::Render, true)];
        let events = changes(&before, &[]);
        assert_eq!(events.len(), 4);
        assert_eq!(
            events[0],
            AudioDeviceEvent::DefaultChanged {
                flow: AudioFlow::Render,
                role: DeviceRole::Console,
                id: None
            }
        );
        assert_eq!(
            events[3],
            AudioDeviceEvent::Removed(AudioEndpointId::new("speakers"))
        );
    }
}
