//! The routing conditions the audio engine follows (ADR-0200): whether a
//! recording runs and whether the program is live. A conditional node of
//! the routing opens or closes with them.
//!
//! They are read from the statuses of the Record and Go Live controls,
//! not from their buttons: a recording the space watch stops turns its
//! condition off too. Reading a status probes the hardware the first
//! time, which the app leaves until the Production tab asks, so nothing
//! is read until a start succeeds: [`ArmedRecorder`] and [`ArmedLive`]
//! wake the watch's thread then, and it reads both statuses every
//! [`CONDITIONS_POLL`], telling the engine what changed, until neither
//! runs. An engine that starts after a recording did is told both
//! conditions once it runs, as every condition starts false.
//!
//! The same watch keeps the system out of idle sleep while either runs
//! (ADR-0065, [`awake`]), and tells the user of sound that is missing
//! from it ([`sound_watch`]).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_application::ports::audio_engine::{AudioEnginePort, RoutingCondition};
use openrecord_application::ports::instant_delay::DelayedStop;
use openrecord_application::ports::keep_awake::KeepAwake;
use openrecord_application::ports::live::upload::UploadCheck;
use openrecord_application::ports::live::{GoLive, LiveError, LiveHealth, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_domain::ids::DestinationId;
use tracing::{error, warn};

use awake::AwakeConditions;
use sound_watch::SoundWatch;

mod awake;
pub mod sound_watch;

/// How often the statuses are read while something runs: a conditional
/// route opens at most this late after a recording or a stream starts.
pub const CONDITIONS_POLL: Duration = Duration::from_millis(100);

/// The running engine, or `None` while it starts, when there is none or
/// once it stopped. Must not block.
pub type EngineOf = Box<dyn Fn() -> Option<Arc<dyn AudioEnginePort>> + Send>;

/// Told both statuses at each read, on the watch's thread: the rules of
/// Advanced Automation see them so (ADR-0466). It must not wait.
pub type OutputsTold = Box<dyn FnMut(&RecorderStatus, &LiveStatus) + Send>;

/// Whether `status` is a recording running: recording, paused or still
/// closing its file.
#[must_use]
pub fn recording_runs(status: &RecorderStatus) -> bool {
    matches!(
        status,
        RecorderStatus::Recording { .. } | RecorderStatus::Stopping { .. }
    )
}

/// Whether `status` is the program live: streaming, or still sending
/// what is queued.
#[must_use]
pub fn live_runs(status: &LiveStatus) -> bool {
    matches!(status, LiveStatus::Live { .. } | LiveStatus::Stopping)
}

/// What the engine was last told.
#[derive(Default)]
pub struct Conditions {
    /// The engine told, to notice one started since.
    engine: Option<Arc<dyn AudioEnginePort>>,
    /// The value each condition of [`RoutingCondition::ALL`] was given.
    sent: [bool; RoutingCondition::ALL.len()],
}

impl Conditions {
    /// Tell `engine` the conditions that changed since the last step, or
    /// both when it is not the engine told last.
    pub fn step(&mut self, engine: Option<Arc<dyn AudioEnginePort>>, recording: bool, live: bool) {
        let Some(engine) = engine else {
            self.engine = None;
            return;
        };
        let fresh = !self
            .engine
            .as_ref()
            .is_some_and(|told| std::ptr::addr_eq(Arc::as_ptr(told), Arc::as_ptr(&engine)));
        for (condition, now) in [
            (RoutingCondition::Recording, recording),
            (RoutingCondition::Live, live),
        ] {
            let sent = &mut self.sent[condition.index()];
            if fresh || *sent != now {
                engine.set_condition(condition, now);
                *sent = now;
            }
        }
        self.engine = Some(engine);
    }
}

/// What the watch's thread is woken for.
enum Wake {
    /// A start succeeded: read the statuses until nothing runs.
    Arm,
    /// The watch is dropped.
    Stop,
}

/// Wakes the watch when a start succeeded.
#[derive(Clone)]
pub struct Arm(Sender<Wake>);

impl Arm {
    /// Read the statuses now: something started.
    pub fn wake(&self) {
        // A watch already stopped has nothing left to tell.
        let _ = self.0.send(Wake::Arm);
    }
}

/// The thread of [`follow_conditions`]; dropping it stops the thread and
/// waits for it.
pub struct ConditionWatch {
    wake: Sender<Wake>,
    thread: Option<JoinHandle<()>>,
}

impl ConditionWatch {
    /// What wakes it, for [`ArmedRecorder`] and [`ArmedLive`].
    #[must_use]
    pub fn arm(&self) -> Arm {
        Arm(self.wake.clone())
    }

    /// Ask the thread to stop, without waiting for it: it can be telling
    /// an engine that waits on its audio device. Dropping the watch
    /// waits.
    pub fn ask_stop(&self) {
        let _ = self.wake.send(Wake::Stop);
    }
}

impl Drop for ConditionWatch {
    fn drop(&mut self) {
        self.ask_stop();
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                error!("the routing conditions' thread panicked");
            }
        }
    }
}

/// Tell the engine `engine` gives whether `recorder` records and whether
/// `live` streams, on a thread of its own, until the returned watch is
/// dropped, and keep the system out of idle sleep meanwhile (ADR-0065).
/// What `sound` finds missing is told meanwhile too, and the statuses to
/// `told`.
/// The thread reads nothing until its [`ConditionWatch::arm`] wakes it,
/// then reads both statuses every `every` until neither runs. When the
/// thread cannot start, a warning is logged and the conditions stay off.
#[must_use]
pub fn follow_conditions(
    recorder: Arc<dyn Recorder>,
    live: Arc<dyn GoLive>,
    engine: EngineOf,
    sound: SoundWatch,
    told: OutputsTold,
    every: Duration,
) -> ConditionWatch {
    follow_all(
        recorder,
        live,
        engine,
        (Some(sound), Some(told)),
        Arc::new(openrecord_platform::SystemKeepAwake),
        every,
    )
}

/// [`follow_conditions`], the system kept awake through `keep_awake`.
#[cfg(test)]
pub fn follow_conditions_awake(
    recorder: Arc<dyn Recorder>,
    live: Arc<dyn GoLive>,
    engine: EngineOf,
    (sound, told): (Option<SoundWatch>, Option<OutputsTold>),
    keep_awake: Arc<dyn KeepAwake>,
    every: Duration,
) -> ConditionWatch {
    follow_all(recorder, live, engine, (sound, told), keep_awake, every)
}

fn follow_all(
    recorder: Arc<dyn Recorder>,
    live: Arc<dyn GoLive>,
    engine: EngineOf,
    (sound, told): (Option<SoundWatch>, Option<OutputsTold>),
    keep_awake: Arc<dyn KeepAwake>,
    every: Duration,
) -> ConditionWatch {
    let (wake, woken) = mpsc::channel::<Wake>();
    let spawned = std::thread::Builder::new()
        .name("routing-conditions".into())
        .spawn(move || {
            let mut awake = AwakeConditions::new(keep_awake);
            let (mut sound, mut told) = (sound, told);
            let followed = Followed {
                recorder: recorder.as_ref(),
                live: live.as_ref(),
                engine: &engine,
            };
            follow(
                &woken,
                &followed,
                &mut awake,
                (sound.as_mut(), told.as_mut()),
                every,
            );
        });
    let thread = match spawned {
        Ok(thread) => Some(thread),
        Err(error) => {
            warn!(%error, "the routing conditions' thread could not start; they stay off");
            None
        }
    };
    ConditionWatch { wake, thread }
}

/// What the watch's thread reads and tells.
struct Followed<'a> {
    recorder: &'a dyn Recorder,
    live: &'a dyn GoLive,
    engine: &'a EngineOf,
}

/// The watch's thread: idle until armed, then reading the statuses every
/// `every` until neither runs, telling the engine, `awake` and `sound`.
fn follow(
    woken: &Receiver<Wake>,
    followed: &Followed<'_>,
    awake: &mut AwakeConditions,
    (mut sound, mut told): (Option<&mut SoundWatch>, Option<&mut OutputsTold>),
    every: Duration,
) {
    let mut conditions = Conditions::default();
    loop {
        match woken.recv() {
            Ok(Wake::Arm) => {}
            Ok(Wake::Stop) | Err(_) => return,
        }
        loop {
            let (recorder, live) = (followed.recorder.status(), followed.live.status());
            if let Some(told) = told.as_deref_mut() {
                told(&recorder, &live);
            }
            let recording = recording_runs(&recorder);
            let streaming = live_runs(&live);
            conditions.step((followed.engine)(), recording, streaming);
            awake.step(recording, streaming);
            // Last: it reads the engine, which may be opening a device.
            if let Some(sound) = sound.as_deref_mut() {
                let engine = conditions.engine.as_deref();
                sound.step(engine, recording || streaming, streaming);
            }
            if !recording && !streaming {
                break;
            }
            match woken.recv_timeout(every) {
                Ok(Wake::Arm) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Wake::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// A Record control that wakes the watch when a recording starts.
pub struct ArmedRecorder {
    inner: Arc<dyn Recorder>,
    arm: Arm,
}

impl ArmedRecorder {
    /// `inner`, waking `arm` after each start that succeeded.
    #[must_use]
    pub fn new(inner: Arc<dyn Recorder>, arm: Arm) -> Self {
        Self { inner, arm }
    }
}

impl Recorder for ArmedRecorder {
    fn status(&self) -> RecorderStatus {
        self.inner.status()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        let started = self.inner.start();
        if started.is_ok() {
            self.arm.wake();
        }
        started
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.inner.stop()
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.inner.pause()
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.inner.resume()
    }
}

/// A Go Live control that wakes the watch when a stream starts.
pub struct ArmedLive {
    inner: Arc<dyn GoLive>,
    arm: Arm,
}

impl ArmedLive {
    /// `inner`, waking `arm` after each start that succeeded.
    #[must_use]
    pub fn new(inner: Arc<dyn GoLive>, arm: Arm) -> Self {
        Self { inner, arm }
    }

    fn woken<T>(&self, done: Result<T, LiveError>) -> Result<T, LiveError> {
        if done.is_ok() {
            self.arm.wake();
        }
        done
    }
}

impl GoLive for ArmedLive {
    fn status(&self) -> LiveStatus {
        self.inner.status()
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.woken(self.inner.start())
    }

    fn stop(&self) -> Result<(), LiveError> {
        self.inner.stop()
    }

    fn stop_delayed(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        self.inner.stop_delayed(stop, destination)
    }

    fn retry(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.woken(self.inner.retry(destination))
    }

    fn stop_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.inner.stop_destination(destination)
    }

    fn start_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.woken(self.inner.start_destination(destination))
    }

    fn set_title(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.inner.set_title(destination)
    }

    fn health(&self) -> Option<LiveHealth> {
        self.inner.health()
    }

    fn upload_check(&self) -> UploadCheck {
        self.inner.upload_check()
    }
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
