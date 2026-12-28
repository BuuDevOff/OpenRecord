//! One capture session per source for the views of studio mode (TASK.md
//! 5.7a, ADR-0194).
//!
//! In studio mode the Production tab draws two previews: the Preview, the
//! active scene the user edits, and the Program, the scene on air. Each
//! is a [`ProgramPreviewService`] with captures of its own, so a display
//! both scenes show would be captured twice. [`SharedCapturePort`] sits
//! between the previews and the capture port: every open of the same
//! source, with the same cursor setting and frame rate, reads one session
//! of the port under it. That session starts with the first reader that
//! starts and stops when the last reader stops or is dropped.
//!
//! A reader gets every frame of the session from the moment it starts,
//! and the newest frame the session had delivered before that, so a view
//! that joins a still display is not left without a picture. A reader
//! whose queue is full loses that frame, as a capture's own queue does.
//! The session's events reach every reader; once the source is closed or
//! its device lost, the next open of that source opens a new session.
//!
//! [`SharedRegionPort`] does the same for the regions of the displays
//! (ADR-0196): one session for each region read, whoever reads it.
//!
//! Opens are made one at a time, so two previews opening the same source
//! together still open it once. Listing sources and asking permissions
//! go to the port under it unchanged. Nothing here logs a source's name.
//!
//! [`ProgramPreviewService`]: crate::services::program_preview::ProgramPreviewService

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use openrecord_media_core::FrameRate;
use tracing::warn;

use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureEvent, CaptureRegion, CapturedVideoFrame, DisplayLayout, PermissionKind,
    PermissionState, RegionCapturePort, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor,
};

/// How often the thread handing frames out checks that its session is
/// still read when no frame comes.
const IDLE_CHECK: Duration = Duration::from_millis(250);

/// What makes two opens read one session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    /// The port's opaque source key; never logged.
    source: String,
    cursor: bool,
    frame_rate: FrameRate,
    /// The part of the source delivered; `None`: all of it.
    region: Option<CaptureRegion>,
}

impl Key {
    fn of(
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
    ) -> Self {
        Self {
            source: source.id.as_str().to_owned(),
            cursor: config.capture_cursor,
            frame_rate: config.frame_rate,
            region,
        }
    }
}

/// The sessions open, by what they capture. The lock is held across an
/// open of the port under them, so opens of one source never race.
#[derive(Default)]
struct Hubs(futures::lock::Mutex<HashMap<Key, Weak<Hub>>>);

impl Hubs {
    /// A reader of the session of `region` of `source`, which `open` opens
    /// when none is shared yet.
    async fn read(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: Option<CaptureRegion>,
        open: impl Future<Output = Result<VideoCaptureOpenResult, CaptureError>> + Send,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let key = Key::of(source, &config, region);
        let mut hubs = self.0.lock().await;
        hubs.retain(|_, hub| hub.strong_count() > 0);
        let joined = hubs
            .get(&key)
            .and_then(Weak::upgrade)
            .and_then(|hub| Hub::join(&hub, source, &config));
        if let Some(joined) = joined {
            return Ok(joined);
        }
        let hub = Arc::new(Hub::new(open.await?));
        hubs.insert(key, Arc::downgrade(&hub));
        Hub::join(&hub, source, &config).ok_or_else(|| {
            CaptureError::InitializationFailed("the shared capture ended as it opened".into())
        })
    }
}

/// A capture port whose sessions are shared by every open of the same
/// source. See the module documentation.
pub struct SharedCapturePort {
    inner: Arc<dyn VideoCapturePort>,
    hubs: Hubs,
}

impl std::fmt::Debug for SharedCapturePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedCapturePort").finish_non_exhaustive()
    }
}

impl SharedCapturePort {
    /// Share the sessions of `inner`.
    #[must_use]
    pub fn new(inner: Arc<dyn VideoCapturePort>) -> Self {
        Self {
            inner,
            hubs: Hubs::default(),
        }
    }
}

#[async_trait]
impl VideoCapturePort for SharedCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.inner.enumerate().await
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.inner.permission_state(kind).await
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let open = self.inner.open(source, config.clone());
        self.hubs.read(source, config, None, open).await
    }
}

/// A region capture port whose sessions are shared by every open of the
/// same region of the same display. See the module documentation.
pub struct SharedRegionPort {
    inner: Arc<dyn RegionCapturePort>,
    hubs: Hubs,
}

impl std::fmt::Debug for SharedRegionPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedRegionPort").finish_non_exhaustive()
    }
}

impl SharedRegionPort {
    /// Share the sessions of `inner`.
    #[must_use]
    pub fn new(inner: Arc<dyn RegionCapturePort>) -> Self {
        Self {
            inner,
            hubs: Hubs::default(),
        }
    }
}

#[async_trait]
impl RegionCapturePort for SharedRegionPort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        self.inner.display_layout().await
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let open = self.inner.open_region(source, config.clone(), region);
        self.hubs.read(source, config, Some(region), open).await
    }
}

/// One reader of a shared session.
struct Reader {
    id: u64,
    frames: Sender<CapturedVideoFrame>,
    events: Sender<CaptureEvent>,
    /// Whether it started: only started readers get frames.
    started: bool,
    delivered: u64,
    dropped: u64,
}

struct HubState {
    /// Readers opened and not stopped.
    readers: Vec<Reader>,
    next_id: u64,
    /// Whether the session under it was started.
    started: bool,
    /// Whether the session stopped, or its source went away: it takes no
    /// new reader.
    ended: bool,
    /// Whether the last reader left, so the session was stopped.
    closed: bool,
    /// The newest frame, for a reader that starts later.
    last: Option<CapturedVideoFrame>,
    /// The receivers of the session, until the thread handing them out
    /// takes them.
    receivers: Option<(Receiver<CapturedVideoFrame>, Receiver<CaptureEvent>)>,
}

/// One session of the port under [`SharedCapturePort`] and its readers.
struct Hub {
    session: Mutex<Box<dyn VideoCaptureSession>>,
    state: Mutex<HubState>,
}

impl Hub {
    fn new(opened: VideoCaptureOpenResult) -> Self {
        Self {
            session: Mutex::new(opened.session),
            state: Mutex::new(HubState {
                readers: Vec::new(),
                next_id: 0,
                started: false,
                ended: false,
                closed: false,
                last: None,
                receivers: Some((opened.frames, opened.events)),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn session(&self) -> MutexGuard<'_, Box<dyn VideoCaptureSession>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new reader of `hub`, or `None` when its session ended.
    fn join(
        hub: &Arc<Self>,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
    ) -> Option<VideoCaptureOpenResult> {
        let mut state = hub.state();
        if state.ended {
            return None;
        }
        let (frames_tx, frames) = bounded(config.frame_queue_capacity.max(1));
        let (events_tx, events) = bounded(config.event_queue_capacity.max(1));
        let id = state.next_id;
        state.next_id += 1;
        state.readers.push(Reader {
            id,
            frames: frames_tx,
            events: events_tx,
            started: false,
            delivered: 0,
            dropped: 0,
        });
        drop(state);
        Some(VideoCaptureOpenResult {
            session: Box::new(SharedSession {
                hub: Arc::clone(hub),
                id,
                descriptor: source.clone(),
                stopped: false,
            }),
            frames,
            events,
        })
    }

    /// Reader `id` starts: the session starts with the first one, and
    /// the reader gets the newest frame at once.
    fn start(self: &Arc<Self>, id: u64) -> Result<(), CaptureError> {
        let mut state = self.state();
        if state.ended {
            return Err(CaptureError::SourceClosed);
        }
        if !state.started {
            self.session().start()?;
            state.started = true;
            if let Some((frames, events)) = state.receivers.take() {
                let hub = Arc::downgrade(self);
                let spawned = std::thread::Builder::new()
                    .name("openrecord-shared-capture".into())
                    .spawn(move || hand_out(&hub, &frames, &events));
                if let Err(error) = spawned {
                    warn!(%error, "could not start the shared capture's thread");
                    state.ended = true;
                    let _ = self.session().stop();
                    return Err(CaptureError::InitializationFailed(
                        "the shared capture could not start".into(),
                    ));
                }
            }
        }
        let last = state.last.clone();
        if let Some(reader) = state.readers.iter_mut().find(|reader| reader.id == id) {
            reader.started = true;
            if let Some(last) = last {
                send(reader, last);
            }
        }
        Ok(())
    }

    /// Reader `id` leaves: its queues close, and the session stops with
    /// the last reader.
    fn leave(&self, id: u64) -> Result<(), CaptureError> {
        let mut state = self.state();
        state.readers.retain(|reader| reader.id != id);
        if !state.readers.is_empty() || state.closed {
            return Ok(());
        }
        state.closed = true;
        state.ended = true;
        state.last = None;
        let started = state.started;
        drop(state);
        if started {
            self.session().stop()
        } else {
            Ok(())
        }
    }

    /// Hand `frame` to every started reader.
    fn deliver(&self, frame: &CapturedVideoFrame) {
        let mut state = self.state();
        for reader in state.readers.iter_mut().filter(|reader| reader.started) {
            send(reader, frame.clone());
        }
        state.last = Some(frame.clone());
    }

    /// Hand `event` to every reader; a closed source or a lost device
    /// takes no new reader.
    fn announce(&self, event: CaptureEvent) {
        let mut state = self.state();
        if matches!(event, CaptureEvent::SourceClosed | CaptureEvent::DeviceLost) {
            state.ended = true;
        }
        for reader in &state.readers {
            let _ = reader.events.try_send(event);
        }
    }

    fn metrics(&self, id: u64) -> VideoCaptureMetricsSnapshot {
        let counts = self
            .state()
            .readers
            .iter()
            .find(|reader| reader.id == id)
            .map(|reader| (reader.delivered, reader.dropped));
        let (frames_delivered, frames_dropped) = counts.unwrap_or_default();
        VideoCaptureMetricsSnapshot {
            frames_delivered,
            frames_dropped,
            signal_losses: self.session().metrics().signal_losses,
        }
    }
}

/// Queue `frame` for `reader`, counting it delivered or dropped.
fn send(reader: &mut Reader, frame: CapturedVideoFrame) {
    match reader.frames.try_send(frame) {
        Ok(()) => reader.delivered += 1,
        Err(TrySendError::Full(_)) => reader.dropped += 1,
        Err(TrySendError::Disconnected(_)) => {}
    }
}

/// The thread of a shared session: hand each frame and event to the
/// readers until the session's frames end or no reader is left.
fn hand_out(
    hub: &Weak<Hub>,
    frames: &Receiver<CapturedVideoFrame>,
    events: &Receiver<CaptureEvent>,
) {
    let mut events_open = true;
    loop {
        let never = crossbeam_channel::never();
        let events = if events_open { events } else { &never };
        crossbeam_channel::select! {
            recv(frames) -> frame => match (frame, hub.upgrade()) {
                (Ok(frame), Some(hub)) => hub.deliver(&frame),
                _ => break,
            },
            recv(events) -> event => match (event, hub.upgrade()) {
                (Ok(event), Some(hub)) => hub.announce(event),
                (Err(_), Some(_)) => events_open = false,
                (_, None) => break,
            },
            default(IDLE_CHECK) => {
                if hub.upgrade().is_none_or(|hub| hub.state().ended) {
                    break;
                }
            }
        }
    }
}

/// A reader's session: starting and stopping it starts and stops the
/// shared session only for the first and the last reader.
struct SharedSession {
    hub: Arc<Hub>,
    id: u64,
    descriptor: VideoCaptureSourceDescriptor,
    stopped: bool,
}

impl std::fmt::Debug for SharedSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedSession")
            .field("reader", &self.id)
            .field("stopped", &self.stopped)
            .finish_non_exhaustive()
    }
}

impl VideoCaptureSession for SharedSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.stopped {
            return Err(CaptureError::SourceClosed);
        }
        self.hub.start(self.id)
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if std::mem::replace(&mut self.stopped, true) {
            return Ok(());
        }
        self.hub.leave(self.id)
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        self.hub.metrics(self.id)
    }

    fn is_device_lost(&self) -> bool {
        self.hub.session().is_device_lost()
    }
}

impl Drop for SharedSession {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            warn!(%error, "a shared capture did not stop cleanly");
        }
    }
}
