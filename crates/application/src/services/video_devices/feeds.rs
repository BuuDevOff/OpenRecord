//! Capture sessions of cameras and capture cards, shared by everything
//! that draws a scene (ADR-0271).
//!
//! The preview, the studio's Program view, the recorded program and the
//! virtual camera each keep their own scene inputs, but a camera is one
//! device: Windows may refuse to open it twice. So the inputs subscribe
//! to [`VideoDeviceFeeds`], which runs one session per device and mode
//! asked for, on a thread of its own, and hands every subscriber the
//! latest frame. The session ends when its last subscriber goes; a new
//! session on the same device waits for the old one to let it go.
//!
//! Two subscribers that ask for one device in two formats have two
//! sessions, but only one of them holds the device ([`Holders`],
//! ADR-0296): the other never opens it beside the first, and its views
//! are lent the pictures of the first, with the format they come in,
//! until the device is free. The format on air wins (ADR-0314): what is
//! on air subscribes through [`VideoDeviceFeeds::on_air`], and a session
//! only previews show passes the device to it.
//!
//! A session follows its device with a [`VideoDeviceLink`] fed by a
//! [`VideoDeviceWatch`] (ADR-0108, ADR-0164): it negotiates the mode from
//! the source's choice, opens the device through the
//! [`VideoDeviceCapture`] port, and when the device is unplugged it waits
//! for the same device to come back and opens it again. A device held by
//! another application, refused by the privacy settings or without a
//! usable mode is said in words ([`DeviceProblem`]). A device that sends
//! no picture for a while without failing is closed and opened again,
//! until it sends one or the last subscriber goes.
//!
//! Nothing runs before a subscription: building the feeds opens no
//! device and starts no thread.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::{select, Receiver, RecvTimeoutError, Sender, TryRecvError};
use openrecord_media_core::VideoFrame;
use tracing::{debug, warn};

use crate::ports::video_devices::capture::{VideoDeviceCapture, VideoDeviceStream};
use crate::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceEvent, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};

use super::feed::{lock, DeviceFeed, Published, RunningFormat, Session};
use super::holders::{Claim, Holder, Holders, OnAir};
use super::link::{LinkAction, LinkProblem, LinkState, VideoDeviceLink};
use super::picker::{request_for, ModeChoice};
use super::watch::{follow_poll, DevicePoll, VideoDeviceWatch};

/// How often a session without a running stream lists the devices.
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// How long a running device may send no picture before it is opened
/// again; one just opened gets twice that for its first picture.
const DEFAULT_SILENCE: Duration = Duration::from_secs(5);

/// How long a new session waits for the ended session that held the
/// device, in whatever mode, to let it go.
const PREVIOUS_SESSION_WAIT: Duration = Duration::from_secs(3);

/// How long a session that was lent pictures leaves the device free after
/// the session that held it ended. A Reconnect closes a source and opens
/// it again at once: the device goes back to it, not to a view that
/// waited in another format.
const HANDOVER_GRACE: Duration = Duration::from_millis(250);

/// Pause after a read that brought no frame, so a stream that never
/// blocks cannot spin.
const EMPTY_READ_PAUSE: Duration = Duration::from_millis(5);

/// Failed attempts to read the modes of a device not followed yet before
/// the session waits for the device to be plugged in again or for a
/// Reconnect.
const MAX_FIRST_TRIES: u32 = 5;

/// How long after it gave up on a device that would not open a session
/// tries again by itself: a camera the program before still held, or one
/// another application let go, comes back without a Reconnect.
const DEFAULT_SECOND_WIND: Duration = Duration::from_secs(10);

/// Why a camera or capture card source shows no frame, in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceProblem {
    /// The device is not connected; the session waits for it.
    NotConnected,
    /// Another application holds the device.
    Busy,
    /// The system's privacy settings refuse camera access.
    AccessDenied,
    /// The device offers no mode in a format Open Record reads.
    NoCompatibleMode,
    /// Opening failed several times in a row.
    TooManyFailures,
    /// The device's stream stopped; the session opens it again.
    Stopped,
    /// The devices could not be listed or the device not opened.
    Failed,
}

impl DeviceProblem {
    /// Every problem, for the status of a source.
    pub const ALL: [Self; 7] = [
        Self::NotConnected,
        Self::Busy,
        Self::AccessDenied,
        Self::NoCompatibleMode,
        Self::TooManyFailures,
        Self::Stopped,
        Self::Failed,
    ];

    /// The sentence shown for the problem.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NotConnected => "The camera or capture card is not connected.",
            Self::Busy => "Another application is using the camera or capture card.",
            Self::AccessDenied => "Camera access is turned off in the system's privacy settings.",
            Self::NoCompatibleMode => "The device offers no format the source can use.",
            Self::TooManyFailures => "The device could not be opened after several tries.",
            Self::Stopped => "The camera or capture card stopped; it is being opened again.",
            Self::Failed => "The camera or capture card could not be opened.",
        }
    }

    /// The problem whose sentence is `reason`, if any.
    #[must_use]
    pub fn of_reason(reason: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|problem| problem.reason() == reason)
    }

    /// The problem a backend error means.
    fn of_error(error: &VideoDeviceError) -> Self {
        match error {
            VideoDeviceError::NotFound => Self::NotConnected,
            VideoDeviceError::Busy => Self::Busy,
            VideoDeviceError::AccessDenied => Self::AccessDenied,
            VideoDeviceError::Unsupported | VideoDeviceError::Backend { .. } => Self::Failed,
        }
    }
}

/// The device and mode a session runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FeedKey {
    device: VideoDeviceId,
    choice: Option<ModeChoice>,
}

/// A session in the table, and how to know its thread ended.
struct Entry {
    session: Weak<Session>,
    /// Disconnected once the session's thread ended.
    finished: Receiver<()>,
}

/// The capture sessions of video devices. See the module documentation.
pub struct VideoDeviceFeeds {
    catalog: Arc<dyn VideoDeviceCatalog>,
    capture: Arc<dyn VideoDeviceCapture>,
    poll_interval: Duration,
    silence: Duration,
    second_wind: Duration,
    sessions: Arc<Mutex<HashMap<FeedKey, Entry>>>,
    /// Which session holds each device.
    holders: Arc<Holders>,
    /// Whether the views that subscribe here are on air.
    on_air: bool,
}

impl std::fmt::Debug for VideoDeviceFeeds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoDeviceFeeds")
            .field("catalog", &self.catalog.backend_id())
            .field("capture", &self.capture.backend_id())
            .field("open_sessions", &self.open_sessions())
            .finish_non_exhaustive()
    }
}

impl VideoDeviceFeeds {
    /// Feeds listing devices through `catalog` and opening them through
    /// `capture`. Nothing is opened until a subscription.
    #[must_use]
    pub fn new(catalog: Arc<dyn VideoDeviceCatalog>, capture: Arc<dyn VideoDeviceCapture>) -> Self {
        Self {
            catalog,
            capture,
            poll_interval: DEFAULT_POLL_INTERVAL,
            silence: DEFAULT_SILENCE,
            second_wind: DEFAULT_SECOND_WIND,
            sessions: Arc::default(),
            holders: Arc::default(),
            on_air: false,
        }
    }

    /// The same sessions, for what is on air: the recorded and streamed
    /// program, the virtual camera, the studio's Program view. When one
    /// device is asked for in two formats, theirs wins, and a preview shows
    /// their picture (ADR-0314).
    #[must_use]
    pub fn on_air(&self) -> Self {
        Self {
            catalog: Arc::clone(&self.catalog),
            capture: Arc::clone(&self.capture),
            poll_interval: self.poll_interval,
            silence: self.silence,
            second_wind: self.second_wind,
            sessions: Arc::clone(&self.sessions),
            holders: Arc::clone(&self.holders),
            on_air: true,
        }
    }

    /// The same feeds, listing the devices every `interval` while a
    /// session has no stream (at least a millisecond).
    #[must_use]
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval.max(Duration::from_millis(1));
        self
    }

    /// The same feeds, opening again a device that sent no picture for
    /// `silence`, or for twice that since it was opened.
    #[must_use]
    pub fn with_silence_limit(mut self, silence: Duration) -> Self {
        self.silence = silence;
        self
    }

    /// The same feeds, trying again a device that would not open `after`
    /// they gave up on it.
    #[must_use]
    pub fn with_second_wind(mut self, after: Duration) -> Self {
        self.second_wind = after;
        self
    }

    /// The backend that opens the devices.
    #[must_use]
    pub fn capture_backend(&self) -> &'static str {
        self.capture.backend_id()
    }

    /// How many sessions have subscribers now, those lent another
    /// session's pictures included.
    #[must_use]
    pub fn open_sessions(&self) -> usize {
        self.table()
            .values()
            .filter(|entry| entry.session.strong_count() > 0)
            .count()
    }

    fn table(&self) -> MutexGuard<'_, HashMap<FeedKey, Entry>> {
        lock(&self.sessions)
    }

    /// Follow `device` in the mode `choice` asks for (Automatic when
    /// `None`): the session already running for them, or a new one.
    /// Dropping the returned feed unsubscribes.
    #[must_use]
    pub fn subscribe(&self, device: VideoDeviceId, choice: Option<ModeChoice>) -> DeviceFeed {
        let key = FeedKey { device, choice };
        let mut table = self.table();
        table.retain(|_, entry| {
            entry.session.strong_count() > 0
                || matches!(entry.finished.try_recv(), Err(TryRecvError::Empty))
        });
        if let Some(session) = table.get(&key).and_then(|entry| entry.session.upgrade()) {
            session.retry.store(true, Ordering::Release);
            let on_air = self.on_air.then(|| session.on_air.mark());
            // It may take the device now, or ask for it.
            let _ = session.wake.try_send(());
            return DeviceFeed::new(session, choice).marked(on_air);
        }
        let (stop_tx, stop) = crossbeam_channel::bounded(0);
        let (finished_tx, finished) = crossbeam_channel::bounded(0);
        let (wake, woken) = crossbeam_channel::bounded(1);
        let on_air = OnAir::default();
        let mark = self.on_air.then(|| on_air.mark());
        let session = Arc::new(Session {
            published: Arc::new(Mutex::new(Published::default())),
            retry: Arc::new(AtomicBool::new(false)),
            on_air: on_air.clone(),
            wake: wake.clone(),
            _stop: stop_tx,
        });
        let me = Holder {
            session: Arc::downgrade(&session),
            published: Arc::clone(&session.published),
            finished: finished.clone(),
            gave_up: false,
            on_air,
            wake,
        };
        // Asked for here rather than on the thread: a source that
        // reconnects holds its device again before a view that waits in
        // another format can.
        let (previous, lender) = match self.holders.claim(&key.device, &me, true, true) {
            Claim::Held { previous } => (previous, None),
            Claim::Lent(holder) => (None, Some(holder)),
            // Never the answer to a session that is ready.
            Claim::Closing(_) => (None, None),
        };
        if let Some(holder) = &lender {
            let mut published = lock(&session.published);
            published.sequence += 1;
            published.lender = Some(Arc::clone(&holder.published));
        }
        let runner = Runner {
            catalog: Arc::clone(&self.catalog),
            capture: Arc::clone(&self.capture),
            device: key.device.clone(),
            choice: key.choice,
            holders: Arc::clone(&self.holders),
            me,
            lender,
            waited: false,
            gave_up: false,
            gave_up_at: None,
            second_wind: self.second_wind,
            modes: Arc::from([]),
            link: VideoDeviceLink::new(request_for(key.choice)),
            watch: VideoDeviceWatch::new(),
            stream: None,
            last_error: None,
            first_failures: 0,
            pictured: false,
            silent: None,
            heard: Instant::now(),
            silence: self.silence,
            poll_interval: self.poll_interval,
            published: Arc::clone(&session.published),
            retry: Arc::clone(&session.retry),
            stop,
            woken,
            _finished: finished_tx,
        };
        let spawned = std::thread::Builder::new()
            .name("openrecord-video-device".to_owned())
            .spawn(move || runner.run(previous.as_ref()));
        if let Err(error) = spawned {
            warn!(%error, "could not start a video device session thread");
            let mut published = lock(&session.published);
            published.sequence += 1;
            published.problem = Some(DeviceProblem::Failed);
        }
        table.insert(
            key,
            Entry {
                session: Arc::downgrade(&session),
                finished,
            },
        );
        DeviceFeed::new(session, choice).marked(mark)
    }
}

/// The devices as the settings of a source read them. A device that a
/// session has open is not opened again to list its modes, which the
/// device may refuse as held by another application: the session read
/// them already.
impl VideoDeviceCatalog for VideoDeviceFeeds {
    fn backend_id(&self) -> &'static str {
        self.catalog.backend_id()
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        self.catalog.devices()
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        match self.holders.modes(id) {
            Some(modes) => Ok(modes.to_vec()),
            None => self.catalog.modes(id),
        }
    }

    fn known_modes(&self, id: &VideoDeviceId) -> Option<Vec<VideoDeviceMode>> {
        self.holders.modes(id).map(|modes| modes.to_vec())
    }
}

/// A catalog that remembers the modes last read through it: a device may
/// come back with others than it had.
#[derive(Debug)]
struct Remembering {
    catalog: Arc<dyn VideoDeviceCatalog>,
    read: Mutex<Option<Arc<[VideoDeviceMode]>>>,
}

impl VideoDeviceCatalog for Remembering {
    fn backend_id(&self) -> &'static str {
        self.catalog.backend_id()
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        self.catalog.devices()
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        let modes = self.catalog.modes(id)?;
        *lock(&self.read) = Some(Arc::from(modes.as_slice()));
        Ok(modes)
    }
}

/// The thread of one session.
struct Runner {
    catalog: Arc<dyn VideoDeviceCatalog>,
    capture: Arc<dyn VideoDeviceCapture>,
    device: VideoDeviceId,
    /// The mode this session was asked for.
    choice: Option<ModeChoice>,
    holders: Arc<Holders>,
    /// This session, as the holder of the device.
    me: Holder,
    /// The session that holds the device instead of this one.
    lender: Option<Holder>,
    /// Whether the device was left free for a moment since its session
    /// ended ([`HANDOVER_GRACE`]).
    waited: bool,
    /// Whether this session stopped trying to open the device.
    gave_up: bool,
    /// Since when, while the device may still open later.
    gave_up_at: Option<Instant>,
    /// How long it then waits before it tries again.
    second_wind: Duration,
    /// The modes last read of the device.
    modes: Arc<[VideoDeviceMode]>,
    link: VideoDeviceLink,
    watch: VideoDeviceWatch,
    stream: Option<Box<dyn VideoDeviceStream>>,
    /// The last error of the backend, to say why the device is lost.
    last_error: Option<VideoDeviceError>,
    /// Failed tries to start following the device, before the link has
    /// it.
    first_failures: u32,
    /// Whether the running stream delivered a frame.
    pictured: bool,
    /// The problem to show when the device was last closed for sending no
    /// picture, and has sent none since.
    silent: Option<DeviceProblem>,
    /// When the running stream last delivered a frame, or was opened.
    heard: Instant,
    /// How long a running stream may deliver nothing.
    silence: Duration,
    poll_interval: Duration,
    published: Arc<Mutex<Published>>,
    retry: Arc<AtomicBool>,
    stop: Receiver<()>,
    /// Woken while it waits for the device.
    woken: Receiver<()>,
    /// Dropped as the thread ends: the next session may open the device.
    _finished: Sender<()>,
}

impl Runner {
    fn run(mut self, previous: Option<&Receiver<()>>) {
        if let Some(previous) = previous {
            // Disconnected as soon as the previous thread let go.
            let _ = previous.recv_timeout(PREVIOUS_SESSION_WAIT);
        }
        let mut due = true;
        loop {
            if self.stopped() {
                break;
            }
            if self.retry.swap(false, Ordering::AcqRel) {
                self.retry_link();
            }
            if let Some(on_air) = self.holders.wanted_from(&self.device, &self.me) {
                self.pass_on(&on_air);
            }
            if self.stream.is_some() {
                self.read();
                continue;
            }
            if let Some(holder) = self.borrow_from() {
                due = true;
                if self.await_holder(&holder) {
                    break;
                }
                continue;
            }
            if self.gave_up && self.may_open_later() {
                let since = *self.gave_up_at.get_or_insert_with(Instant::now);
                if since.elapsed() >= self.second_wind {
                    self.gave_up_at = None;
                    self.retry_link();
                    due = true;
                }
            } else {
                self.gave_up_at = None;
            }
            if !due && self.sleep() {
                break;
            }
            due = false;
            self.poll();
        }
        // Closes the device before the next session may open it.
        self.stream = None;
        self.holders.release(&self.device, &self.me);
        debug!("a video device session ended");
    }

    /// Close the device for `on_air`, a session shown on air in another
    /// format, and give it the device. This one's views are lent its
    /// picture from then on; the link is told the device went, so the
    /// first poll after it comes back opens it again.
    fn pass_on(&mut self, on_air: &Holder) {
        debug!("a video device goes to the format on air");
        let gone = VideoDeviceEvent::Removed(self.device.clone());
        let action = self.link.on_device_event(&gone);
        self.act(action);
        self.stream = None;
        self.pictured = false;
        self.holders.pass_on(&self.device, &self.me, on_air);
    }

    /// Whether `holder` runs the device in a format this session would not
    /// run it in; not before it opened it.
    fn differs_from(&self, holder: &Holder) -> bool {
        let format = lock(&holder.published).format.clone();
        format.is_some_and(|format| format.other_than(self.choice).is_some())
    }

    /// The session that holds the device, whose pictures this one's views
    /// are lent; `None` once this one holds it.
    fn borrow_from(&mut self) -> Option<Holder> {
        let ready = self.lender.is_none() || self.waited;
        match self
            .holders
            .claim(&self.device, &self.me, !self.gave_up, ready)
        {
            Claim::Lent(holder) => {
                self.waited = false;
                if !self.lender.as_ref().is_some_and(|known| known.is(&holder)) {
                    self.set_lender(Some(&holder));
                    self.lender = Some(holder.clone());
                }
                // One that gave up is not given the device again: it would
                // take the picture on air away at every round, for a format
                // the device refuses. A new view of it asks again.
                if !self.gave_up && self.me.is_on_air() && self.differs_from(&holder) {
                    self.holders.want(&self.device, &self.me);
                }
                Some(holder)
            }
            Claim::Closing(left) => left.or_else(|| self.lender.clone()),
            Claim::Held { previous } => {
                if let Some(previous) = previous {
                    let _ = previous.recv_timeout(PREVIOUS_SESSION_WAIT);
                }
                if self.lender.take().is_some() {
                    self.last_error = None;
                    self.set_lender(None);
                    if self.has_stopped() {
                        // Stopped before the other session took over, even
                        // if it was asked to try again meanwhile.
                        self.retry_link();
                    }
                }
                None
            }
        }
    }

    /// Wait for `holder` to let the device go, or for the next poll;
    /// `true` when told to stop meanwhile.
    fn await_holder(&mut self, holder: &Holder) -> bool {
        let closing = !holder.has_views();
        let time = if closing {
            PREVIOUS_SESSION_WAIT
        } else {
            self.poll_interval
        };
        select! {
            recv(self.stop) -> _ => true,
            recv(self.woken) -> _ => false,
            recv(holder.finished) -> _ => {
                self.waited = true;
                self.wait(HANDOVER_GRACE)
            }
            default(time) => {
                // A session that never lets go is not waited for longer.
                self.waited = closing;
                false
            }
        }
    }

    /// Lend the pictures of `holder` to this session's views, or stop.
    fn set_lender(&self, holder: Option<&Holder>) {
        let mut published = lock(&self.published);
        published.sequence += 1;
        published.frame = None;
        published.problem = None;
        published.lender = holder.map(|holder| Arc::clone(&holder.published));
        published.handover = holder.is_none();
    }

    /// Whether the last subscriber went.
    fn stopped(&self) -> bool {
        matches!(self.stop.try_recv(), Err(TryRecvError::Disconnected))
    }

    /// Wait for the next poll; `true` when told to stop meanwhile.
    fn sleep(&self) -> bool {
        self.wait(self.poll_interval)
    }

    fn wait(&self, time: Duration) -> bool {
        matches!(
            self.stop.recv_timeout(time),
            Err(RecvTimeoutError::Disconnected)
        )
    }

    /// Read one frame of the running stream.
    fn read(&mut self) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        match stream.next_frame() {
            Ok(Some(frame)) => {
                if !self.pictured {
                    self.pictured = true;
                    self.link.on_session_stable();
                }
                self.silent = None;
                self.heard = Instant::now();
                self.publish(Some(frame), None);
            }
            Ok(None) => {
                let limit = if self.pictured {
                    self.silence
                } else {
                    self.silence * 2
                };
                if self.heard.elapsed() >= limit {
                    self.fall_silent();
                } else {
                    let _ = self.wait(EMPTY_READ_PAUSE);
                }
            }
            Err(error) => {
                warn!(%error, "a video device stream ended");
                self.stream = None;
                self.pictured = false;
                // A session lost before its first frame counts as a
                // failed open; an unplug shows in the next poll's list.
                let action = self.link.on_session_lost();
                self.last_error = Some(error);
                self.act(action);
                self.publish_state();
            }
        }
    }

    /// Close a device that sends nothing: the next poll opens it again.
    /// Never counted as a failed open, so a capture card whose signal is
    /// cut comes back with it, however long it takes.
    fn fall_silent(&mut self) {
        warn!("a video device sends no picture; it is opened again");
        self.silent = Some(DeviceProblem::Stopped);
        self.last_error = Some(VideoDeviceError::Backend {
            backend: self.capture.backend_id(),
            message: "the device sends no picture".to_owned(),
        });
        let gone = VideoDeviceEvent::Removed(self.device.clone());
        let action = self.link.on_device_event(&gone);
        self.act(action);
        self.publish_state();
    }

    /// List the devices and follow the change.
    fn poll(&mut self) {
        let poll = match self.watch.poll(self.catalog.as_ref()) {
            Ok(poll) => poll,
            Err(error) => {
                warn!(%error, "listing video devices failed");
                self.publish(None, Some(DeviceProblem::of_error(&error)));
                return;
            }
        };
        if matches!(self.link.state(), LinkState::Idle) {
            self.start(&poll);
        } else {
            let catalog = Remembering {
                catalog: Arc::clone(&self.catalog),
                read: Mutex::default(),
            };
            let actions = follow_poll(&mut self.link, &poll, &catalog);
            if let Some(modes) = lock(&catalog.read).take() {
                self.modes = modes;
            }
            for action in actions {
                self.act(action);
            }
        }
        self.publish_state();
    }

    /// Start following the device, once it is listed.
    fn start(&mut self, poll: &DevicePoll) {
        let Some(device) = poll.devices.iter().find(|d| d.id == self.device) else {
            self.last_error = Some(VideoDeviceError::NotFound);
            return;
        };
        let plugged = poll
            .events
            .contains(&VideoDeviceEvent::Added(self.device.clone()));
        if plugged {
            self.first_failures = 0;
        }
        if self.first_failures >= MAX_FIRST_TRIES {
            return;
        }
        let modes = match self.catalog.modes(&self.device) {
            Ok(modes) => modes,
            Err(error) => {
                warn!(%error, "reading a video device's modes failed");
                self.first_failures = if error == VideoDeviceError::AccessDenied {
                    MAX_FIRST_TRIES
                } else {
                    self.first_failures + 1
                };
                self.last_error = Some(error);
                return;
            }
        };
        self.modes = Arc::from(modes.as_slice());
        match self.link.select(device.clone(), &modes) {
            Ok(action) => self.act(action),
            Err(error) => {
                debug!(%error, "no mode of the video device fits");
                self.first_failures = MAX_FIRST_TRIES;
                self.last_error = None;
            }
        }
    }

    /// Try again after the link stopped, as Reconnect asks.
    fn retry_link(&mut self) {
        let holds = self.holders.set_gave_up(&self.device, &self.me, false);
        self.gave_up = false;
        if !holds {
            // The loop asks for the device first.
            return;
        }
        if matches!(self.link.state(), LinkState::Idle) {
            self.first_failures = 0;
            return;
        }
        let mut action = self.link.retry();
        if let LinkAction::ReadModes(id) = &action {
            let id = id.clone();
            action = match self.catalog.modes(&id) {
                Ok(modes) => {
                    self.modes = Arc::from(modes.as_slice());
                    self.link.on_modes(&id, &modes)
                }
                Err(error) => self.link.on_modes_failed(&id, &error),
            };
        }
        self.act(action);
        self.publish_state();
    }

    /// Carry out what the link asks.
    fn act(&mut self, action: LinkAction) {
        match action {
            LinkAction::Nothing | LinkAction::ReadModes(_) => {}
            LinkAction::Close => {
                self.stream = None;
                self.pictured = false;
            }
            LinkAction::Open { id, mode, .. } => {
                self.stream = None;
                self.pictured = false;
                if !self.holders.set_gave_up(&self.device, &self.me, false) {
                    // Another session took the device while this one had
                    // given up: it is not opened twice.
                    self.link.on_open_failed(&VideoDeviceError::Busy);
                    self.gave_up = false;
                    return;
                }
                match self.capture.open(&id, mode) {
                    Ok(stream) => {
                        self.stream = Some(stream);
                        self.heard = Instant::now();
                        self.last_error = None;
                        self.link.on_opened();
                        lock(&self.published).format = Some(Arc::new(RunningFormat {
                            mode,
                            modes: Arc::clone(&self.modes),
                        }));
                    }
                    Err(error) => {
                        warn!(%error, "opening a video device failed");
                        self.link.on_open_failed(&error);
                        self.last_error = Some(error);
                    }
                }
            }
        }
    }

    /// Publish what the link's state means, keeping the frame while the
    /// stream runs.
    fn publish_state(&mut self) {
        self.note_giving_up();
        let problem = self.problem();
        if problem.is_some() || !self.pictured {
            self.publish(None, problem);
        }
    }

    /// Tell the holders when this session stops trying, so that another
    /// one may try the device in its own format.
    fn note_giving_up(&mut self) {
        let gave_up = self.has_stopped();
        if gave_up != self.gave_up {
            self.gave_up = gave_up;
            self.holders
                .set_gave_up(&self.device, &self.me, self.gave_up);
        }
    }

    /// Whether the link waits for a Reconnect or a replug to try again.
    fn has_stopped(&self) -> bool {
        match self.link.state() {
            LinkState::Idle => self.first_failures >= MAX_FIRST_TRIES,
            state => matches!(state, LinkState::Stopped { .. }),
        }
    }

    /// Whether a device given up on may open later with nothing changed
    /// here: it was busy or failed, not refused or without a format.
    fn may_open_later(&self) -> bool {
        matches!(
            self.problem(),
            Some(DeviceProblem::Busy | DeviceProblem::TooManyFailures | DeviceProblem::Failed)
        )
    }

    /// Why there is no frame now, if there is a reason.
    fn problem(&self) -> Option<DeviceProblem> {
        let error = self.last_error.as_ref().map(DeviceProblem::of_error);
        match self.link.state() {
            LinkState::Idle => match error {
                None if self.first_failures >= MAX_FIRST_TRIES => {
                    Some(DeviceProblem::NoCompatibleMode)
                }
                error => error,
            },
            LinkState::Opening { .. } | LinkState::Active { .. } => self.silent,
            LinkState::Lost { .. } => Some(match error {
                Some(DeviceProblem::Busy) => DeviceProblem::Busy,
                Some(DeviceProblem::NotConnected) => DeviceProblem::NotConnected,
                _ => DeviceProblem::Stopped,
            }),
            LinkState::Stopped { problem, .. } => Some(match problem {
                LinkProblem::AccessDenied => DeviceProblem::AccessDenied,
                LinkProblem::NoCompatibleMode(_) => DeviceProblem::NoCompatibleMode,
                LinkProblem::TooManyFailures { .. } if error == Some(DeviceProblem::Busy) => {
                    DeviceProblem::Busy
                }
                LinkProblem::TooManyFailures { .. } => DeviceProblem::TooManyFailures,
            }),
        }
    }

    fn publish(&self, frame: Option<VideoFrame>, problem: Option<DeviceProblem>) {
        let mut published = lock(&self.published);
        if self.stream.is_none() {
            published.format = None;
        }
        if frame.is_none() && published.frame.is_none() && published.problem == problem {
            return;
        }
        published.sequence += 1;
        published.frame = frame;
        published.problem = problem;
        published.handover = false;
    }
}

#[cfg(test)]
#[path = "feeds_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "one_device_tests.rs"]
mod one_device_tests;

#[cfg(test)]
#[path = "on_air_tests.rs"]
mod on_air_tests;
