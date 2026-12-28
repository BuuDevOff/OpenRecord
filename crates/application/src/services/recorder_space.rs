//! Free space under the Record control (ADR-0084, `TASK.md` 8.4b).
//!
//! [`SpaceWatchedRecorder`] wraps a [`Recorder`] with a
//! [`DiskSpaceMonitor`] on the recordings folder:
//!
//! - Before a start it asks the monitor, which removes reserves a crash
//!   left, refuses a folder below the critical level and holds the
//!   emergency reserve.
//! - While the recording runs, a thread of its own reads free space
//!   every 2 seconds, at the rate the file actually grows, never on the
//!   mux thread. Below the low level the line under Record says so;
//!   below the critical level the monitor gives the reserve back and the
//!   thread stops the recording, which finishes its file and journal
//!   through its own muxer, and the status says why it stopped.
//! - A stop gives the reserve back.
//! - A write that finds the volume full before a read saw it fall gets
//!   the reserve back through a [`SpaceValve`], writes again in its room
//!   and wakes the watch, which stops the recording the same way.
//!
//! A folder whose space cannot be read records without the watch: the
//! monitor is best effort and never stops a start for its own failure.
//! Logs carry levels and counts, never the folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, never, select, Sender};
use tracing::{error, info, warn};

mod outputs;
mod valve;

pub use outputs::{OnLowSpace, OutputEnd, OutputSpaceWatch, WatchedOutput};
pub use valve::{is_full, SpaceValve};

use crate::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus, RecordingFolder,
};
use crate::ports::resources::{FreeSpace, OutputMeters, OutputSnapshot};
use crate::ports::volume_space::SpaceLevel;
use crate::services::disk_space_guard::{SpaceAction, StartDecision};
use crate::services::disk_space_monitor::DiskSpaceMonitor;

/// How often free space is read while recording (ADR-0063).
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Gives the thresholds of the next start, such as from the preferences.
pub type ThresholdSource =
    Arc<dyn Fn() -> crate::ports::volume_space::SpaceThresholds + Send + Sync>;

/// Gives the size of the emergency reserve of the next start, in bytes
/// (ADR-0344).
pub type ReserveSource = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The rate assumed before the file has grown: 50 Mb/s, more than a
/// 1080p60 recording at constant quality writes, so the first decisions
/// err on the safe side.
pub const ASSUMED_BYTES_PER_SECOND: u64 = 50_000_000 / 8;

/// Why Record does not start: free space is under the stop level. Shown
/// with the link to the recordings folder in Settings, where the levels
/// are too.
pub const DISK_FULL: &str = "Too little free space to record: free some space, choose another \
                             folder, or lower the stop level in Settings.";

/// The line under Record while space is low.
pub const SPACE_LOW: &str = "Disk space is low: the recording stops before the disk is full.";

/// Why the recording stopped on its own.
pub const STOPPED_FULL: &str =
    "Free space fell under the stop level, so the recording stopped; the file was kept.";

/// What the watch thread and the control share.
#[derive(Debug, Default)]
struct Shared {
    /// The line under Record while space is low.
    note: Option<&'static str>,
    /// Why the last start was refused, until the next one.
    refused: Option<&'static str>,
    /// Why the last recording stopped on its own.
    problem: Option<&'static str>,
    /// The file of a recording the watch stopped, for the user's stop
    /// that came after it.
    stopped: Option<RecordedFile>,
}

/// The watch of one recording.
struct Watch {
    /// Dropped to end the thread.
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

/// A [`Recorder`] that stops before the disk is full.
pub struct SpaceWatchedRecorder {
    inner: Arc<dyn Recorder>,
    folder: Arc<dyn RecordingFolder>,
    monitor: Arc<Mutex<DiskSpaceMonitor>>,
    shared: Arc<Mutex<Shared>>,
    watch: Mutex<Option<Watch>>,
    /// Where the thresholds of each start come from; the monitor's own
    /// when `None`.
    thresholds: Option<ThresholdSource>,
    /// Where the size of each recording's reserve comes from; the
    /// monitor's own when `None`.
    reserve: Option<ReserveSource>,
    /// Held through a start or a stop, so they never interleave; a stop
    /// during a start is busy.
    starting: Mutex<()>,
    interval: Duration,
    /// Gives the reserve back to writes that find the volume full.
    valve: Option<SpaceValve>,
    /// Told when the watch stops a recording, as the composition root
    /// tells the user outside the window (ADR-0247).
    on_space_stop: Option<SpaceStopHook>,
}

/// What [`SpaceWatchedRecorder::with_space_stop_hook`] calls, on the
/// watch's thread.
pub type SpaceStopHook = Arc<dyn Fn() + Send + Sync>;

impl std::fmt::Debug for SpaceWatchedRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceWatchedRecorder")
            .field("monitor", &self.monitor)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SpaceWatchedRecorder {
    /// Watch the recordings of `inner`, written into `folder`, with
    /// `monitor`.
    #[must_use]
    pub fn new(
        inner: Arc<dyn Recorder>,
        folder: Arc<dyn RecordingFolder>,
        monitor: DiskSpaceMonitor,
    ) -> Self {
        Self {
            inner,
            folder,
            monitor: Arc::new(Mutex::new(monitor)),
            shared: Arc::default(),
            watch: Mutex::new(None),
            starting: Mutex::new(()),
            thresholds: None,
            reserve: None,
            interval: POLL_INTERVAL,
            valve: None,
            on_space_stop: None,
        }
    }

    /// Call `hook` each time the watch stops a recording for want of
    /// space, after the file was kept; never for the user's own stop. It
    /// runs on the watch's thread: it must only queue, as posting a
    /// notification does (ADR-0247).
    #[must_use]
    pub fn with_space_stop_hook(mut self, hook: SpaceStopHook) -> Self {
        self.on_space_stop = Some(hook);
        self
    }

    /// Read the thresholds from `source` at each start, so a change in
    /// the settings applies to the next recording.
    #[must_use]
    pub fn with_thresholds(mut self, source: ThresholdSource) -> Self {
        self.thresholds = Some(source);
        self
    }

    /// Read the size of the emergency reserve from `source` at each start,
    /// so a change in the settings applies to the next recording.
    #[must_use]
    pub fn with_reserve(mut self, source: ReserveSource) -> Self {
        self.reserve = Some(source);
        self
    }

    /// Read free space every `interval` while recording instead of every
    /// [`POLL_INTERVAL`], for tests.
    #[must_use]
    pub fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Give the reserve back to the writes of the recordings through
    /// `valve` when they find the volume full, and stop those recordings.
    /// The launcher passes the outputs it creates through
    /// [`SpaceValve::back`] of the same valve.
    #[must_use]
    pub fn with_valve(mut self, valve: SpaceValve) -> Self {
        valve.bind(Arc::clone(&self.monitor));
        self.valve = Some(valve);
        self
    }

    /// Free space where the watched recording is written, as the watch
    /// last read it, for the transport bar's indicator (ADR-0162); `None`
    /// while no recording is watched. Reads no disk, but may wait for a
    /// read in progress, so call it off the UI thread.
    #[must_use]
    pub fn free_space(&self) -> Option<FreeSpace> {
        let status = lock(&self.monitor).status();
        let space = status.space.filter(|_| status.active)?;
        Some(FreeSpace {
            available: space.available,
            total: space.total,
            level: status.level,
        })
    }

    /// A new recording is about to start: its valve forgets the last one.
    fn reset_valve(&self) {
        if let Some(valve) = &self.valve {
            valve.reset();
        }
    }

    /// Ask the monitor before a start on `folder`; `Ok(true)` when the
    /// recording runs watched.
    fn before_start(&self, folder: &Path) -> Result<bool, RecorderError> {
        // Read before the monitor is locked: the source may wait on a
        // preferences write.
        let thresholds = self.thresholds.as_ref().map(|source| source());
        let reserve = self.reserve.as_ref().map(|source| source());
        let mut monitor = lock(&self.monitor);
        if let Some(bytes) = reserve {
            monitor.set_reserve_bytes(bytes);
        }
        if let Some(thresholds) = thresholds {
            if let Err(error) = monitor.set_thresholds(thresholds) {
                warn!(%error, "the disk space levels were not valid; the last ones are kept");
            }
        }
        let decision = monitor.start(folder, ASSUMED_BYTES_PER_SECOND);
        drop(monitor);
        match decision {
            Ok(StartDecision::Start) => Ok(true),
            Ok(StartDecision::StartAndWarn) => {
                info!("disk space is low at the start");
                lock(&self.shared).note = Some(SPACE_LOW);
                Ok(true)
            }
            Ok(StartDecision::Refuse) => {
                warn!("the recording did not start: the disk is almost full");
                lock(&self.shared).refused = Some(DISK_FULL);
                Err(RecorderError::Folder(DISK_FULL.to_owned()))
            }
            Err(error) => {
                warn!(
                    ?error,
                    "free space could not be read; recording without the watch"
                );
                Ok(false)
            }
        }
    }

    /// Start the thread that watches the recording written to `path`.
    fn spawn_watch(&self, path: PathBuf) {
        let (stop, stopped) = bounded::<()>(0);
        let full = self.valve.as_ref().map_or_else(never, SpaceValve::woken);
        let inner = Arc::clone(&self.inner);
        let monitor = Arc::clone(&self.monitor);
        let shared = Arc::clone(&self.shared);
        let interval = self.interval;
        let on_space_stop = self.on_space_stop.clone();
        let thread = std::thread::Builder::new()
            .name("openrecord-space".into())
            .spawn(move || {
                let mut rate = ASSUMED_BYTES_PER_SECOND;
                let mut last = (Instant::now(), file_len(&path));
                loop {
                    let full = select! {
                        // The user stopped the recording.
                        recv(stopped) -> _ => return,
                        // A write found the volume full and got the
                        // reserve back.
                        recv(full) -> woken => woken.is_ok(),
                        default(interval) => false,
                    };
                    let action = if full {
                        Ok(SpaceAction::StopWithReserve)
                    } else {
                        let now = (Instant::now(), file_len(&path));
                        if let Some(measured) = growth(last, now) {
                            rate = steadied(rate, measured);
                        }
                        last = now;
                        let mut monitor = lock(&monitor);
                        let action = monitor.poll(rate);
                        // Room again: the line under Record is no
                        // longer true.
                        if action == Ok(SpaceAction::Continue)
                            && monitor.status().level == SpaceLevel::Ample
                        {
                            lock(&shared).note = None;
                        }
                        action
                    };
                    match action {
                        Ok(SpaceAction::Continue) => {}
                        Ok(SpaceAction::Warn) => {
                            info!("disk space is low");
                            lock(&shared).note = Some(SPACE_LOW);
                        }
                        Ok(SpaceAction::StopWithReserve) => {
                            warn!("the disk is almost full: stopping the recording");
                            let file = inner.stop();
                            lock(&monitor).stop();
                            let kept = {
                                let mut shared = lock(&shared);
                                shared.note = None;
                                match file {
                                    Ok(file) => {
                                        shared.problem = Some(STOPPED_FULL);
                                        shared.stopped = Some(file);
                                        true
                                    }
                                    Err(error) => {
                                        error!(%error, "the recording did not stop on a full disk");
                                        false
                                    }
                                }
                            };
                            if kept {
                                if let Some(hook) = &on_space_stop {
                                    hook();
                                }
                            }
                            return;
                        }
                        Err(error) => warn!(?error, "free space could not be read"),
                    }
                }
            });
        match thread {
            Ok(thread) => *lock(&self.watch) = Some(Watch { stop, thread }),
            Err(error) => {
                warn!(%error, "the free space watch could not start");
                lock(&self.monitor).stop();
            }
        }
    }

    /// End the watch and wait for its thread, which may be stopping the
    /// recording itself.
    /// Whether a watch runs, so a recording it watches may be running.
    fn watching(&self) -> bool {
        lock(&self.watch)
            .as_ref()
            .is_some_and(|watch| !watch.thread.is_finished())
    }

    /// Watch `path`, a recording that started without the check before
    /// a start: check now, and stop it if the disk is already too full.
    fn watch_started(&self, path: PathBuf) -> Result<PathBuf, RecorderError> {
        self.end_watch();
        *lock(&self.shared) = Shared::default();
        self.reset_valve();
        let watched = match self.folder.directory() {
            Ok(folder) => match self.before_start(&folder) {
                Ok(watched) => watched,
                Err(refused) => {
                    if let Err(error) = self.inner.stop() {
                        error!(%error, "the recording did not stop on a full disk");
                    }
                    return Err(refused);
                }
            },
            Err(_) => false,
        };
        if watched {
            self.spawn_watch(path.clone());
        }
        Ok(path)
    }

    fn end_watch(&self) {
        let watch = lock(&self.watch).take();
        if let Some(Watch { stop, thread }) = watch {
            drop(stop);
            if thread.join().is_err() {
                error!("the free space watch panicked");
            }
        }
    }
}

/// The length of the file at `path`, when it can be read.
fn file_len(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|metadata| metadata.len())
}

/// Bytes per second written between two readings, when the file grew.
fn growth(before: (Instant, Option<u64>), after: (Instant, Option<u64>)) -> Option<u64> {
    let grown = after.1?.checked_sub(before.1?)?;
    let millis = u64::try_from(after.0.duration_since(before.0).as_millis()).ok()?;
    (millis > 0).then(|| grown.saturating_mul(1000) / millis)
}

/// `rate` once `measured` was read: one read in sixteen, about half a
/// minute. A file grows a fragment at a time, so the growth between two
/// reads says ten times the rate or none, and the warning came and went.
fn steadied(rate: u64, measured: u64) -> u64 {
    (rate.saturating_mul(15).saturating_add(measured)) / 16
}

/// The transport bar's meters of a watched recording (ADR-0162): its free
/// space. Dropped frames and the encoder's load are the pipeline's, not
/// the recorder's, so they are left out.
impl OutputMeters for SpaceWatchedRecorder {
    fn sample(&self) -> OutputSnapshot {
        OutputSnapshot {
            free_space: self.free_space(),
            ..OutputSnapshot::default()
        }
    }
}

impl Recorder for SpaceWatchedRecorder {
    fn status(&self) -> RecorderStatus {
        let status = self.inner.status();
        let shared = lock(&self.shared);
        match status {
            RecorderStatus::Recording {
                path,
                recorded,
                note,
                paused,
            } => RecorderStatus::Recording {
                path,
                recorded,
                // What the recording lacks, such as its sound, comes
                // first: nothing else says it, while the transport bar
                // shows the free space and its level (ADR-0162).
                note: note.or_else(|| shared.note.map(str::to_owned)),
                paused,
            },
            RecorderStatus::Ready {
                setup,
                last,
                problem,
            } => RecorderStatus::Ready {
                setup,
                last,
                // The recorder never saw a start refused here: what it
                // says is about the recording before.
                problem: shared
                    .refused
                    .map(str::to_owned)
                    .or(problem)
                    .or_else(|| shared.problem.map(str::to_owned)),
            },
            other => other,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        let _one = lock(&self.starting);
        if self.watching() {
            // A recording is watched: the recorder is most likely busy,
            // and that recording keeps its watch and its reserve.
            let path = self.inner.start()?;
            // It had ended on its own meanwhile: watch the new one.
            return self.watch_started(path);
        }
        // A watch left by a recording the watch itself stopped.
        self.end_watch();
        *lock(&self.shared) = Shared::default();
        self.reset_valve();
        let watched = match self.folder.directory() {
            Ok(folder) => self.before_start(&folder)?,
            // The recorder says why the folder cannot be used.
            Err(_) => false,
        };
        match self.inner.start() {
            Ok(path) => {
                if watched {
                    self.spawn_watch(path.clone());
                }
                Ok(path)
            }
            Err(error) => {
                if watched {
                    lock(&self.monitor).stop();
                }
                lock(&self.shared).note = None;
                Err(error)
            }
        }
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        // A stop during a start is busy, as the recorder says, rather than
        // waiting for it: the exit path waits a bounded time on busy.
        let _one = match self.starting.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(RecorderError::Busy),
        };
        self.end_watch();
        let stopped = self.inner.stop();
        lock(&self.monitor).stop();
        let mut shared = lock(&self.shared);
        shared.note = None;
        match stopped {
            // The watch stopped it first: its file is the answer.
            Err(RecorderError::NotRecording) => {
                shared.stopped.take().ok_or(RecorderError::NotRecording)
            }
            other => other,
        }
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.inner.pause()
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.inner.resume()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::ports::recorder::LocalTime;
    use crate::ports::volume_space::{VolumeSpace, VolumeSpaceError};
    use crate::services::disk_space_monitor::DiskSpaceSettings;
    use crate::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};

    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;

    fn free(available: u64) -> VolumeSpace {
        VolumeSpace {
            available,
            total: 1024 * GIB,
        }
    }

    /// One recording at a time, into a file that never exists.
    #[derive(Default)]
    struct FakeRecorder {
        running: Mutex<bool>,
        starts: AtomicUsize,
        stops: AtomicUsize,
        /// A status said whatever the recorder does.
        says: Mutex<Option<RecorderStatus>>,
    }

    fn file() -> RecordedFile {
        RecordedFile {
            path: PathBuf::from("recordings/take.mp4"),
            recorded: Duration::from_secs(3),
            bytes: 1000,
            frames: 90,
            dropped: 0,
            complete: true,
        }
    }

    impl Recorder for FakeRecorder {
        fn status(&self) -> RecorderStatus {
            if let Some(said) = lock(&self.says).clone() {
                return said;
            }
            if *lock(&self.running) {
                RecorderStatus::Recording {
                    path: file().path,
                    recorded: Duration::from_secs(1),
                    note: None,
                    paused: false,
                }
            } else {
                RecorderStatus::Ready {
                    setup: "Primary display".into(),
                    last: None,
                    problem: None,
                }
            }
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            let mut running = lock(&self.running);
            if *running {
                return Err(RecorderError::Busy);
            }
            *running = true;
            self.starts.fetch_add(1, Ordering::SeqCst);
            Ok(file().path)
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            let mut running = lock(&self.running);
            if !*running {
                return Err(RecorderError::NotRecording);
            }
            *running = false;
            self.stops.fetch_add(1, Ordering::SeqCst);
            Ok(file())
        }
    }

    struct Folder;

    impl RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from("recordings"))
        }

        fn local_time(&self) -> LocalTime {
            LocalTime {
                year: 2026,
                month: 12,
                day: 21,
                hour: 12,
                minute: 0,
                second: 0,
            }
        }
    }

    struct Rig {
        inner: Arc<FakeRecorder>,
        probe: Arc<InMemoryVolumeSpace>,
        reserves: InMemoryEmergencyReserve,
        recorder: SpaceWatchedRecorder,
    }

    fn rig(available: u64) -> Rig {
        let inner = Arc::new(FakeRecorder::default());
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(available))));
        let reserves = InMemoryEmergencyReserve::new();
        let monitor = DiskSpaceMonitor::new(
            probe.clone(),
            Arc::new(reserves.clone()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        let recorder = SpaceWatchedRecorder::new(inner.clone(), Arc::new(Folder), monitor)
            .with_interval(Duration::from_millis(5));
        Rig {
            inner,
            probe,
            reserves,
            recorder,
        }
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn note(recorder: &SpaceWatchedRecorder) -> Option<String> {
        match recorder.status() {
            RecorderStatus::Recording { note, .. } => note,
            other => panic!("not recording: {other:?}"),
        }
    }

    fn problem(recorder: &SpaceWatchedRecorder) -> Option<String> {
        match recorder.status() {
            RecorderStatus::Ready { problem, .. } => problem,
            other => panic!("not ready: {other:?}"),
        }
    }

    #[test]
    fn a_nearly_full_disk_starts_nothing() {
        let rig = rig(500 * MIB);
        assert_eq!(
            rig.recorder.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(rig.inner.starts.load(Ordering::SeqCst), 0);
        assert_eq!(rig.reserves.held(), 0, "no reserve held");
    }

    #[test]
    fn a_recording_with_room_holds_the_reserve_until_its_stop() {
        let rig = rig(100 * GIB);
        rig.recorder.start().expect("it starts");
        assert_eq!(note(&rig.recorder), None);
        assert_eq!(rig.reserves.held(), 256 * MIB);
        // Read again and again while it runs, off the caller's thread.
        wait_until("a few reads", || rig.probe.asked().len() >= 3);
        assert_eq!(rig.recorder.stop(), Ok(file()));
        assert_eq!(rig.reserves.held(), 0, "the stop gives it back");
        let asked = rig.probe.asked().len();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(rig.probe.asked().len(), asked, "the watch ended");
    }

    #[test]
    fn free_space_is_known_while_a_recording_is_watched() {
        use crate::ports::volume_space::SpaceLevel;

        let rig = rig(3 * GIB);
        assert_eq!(rig.recorder.free_space(), None, "nothing is watched yet");
        rig.recorder.start().expect("it starts, warned");
        let space = rig.recorder.free_space().expect("read before the start");
        assert_eq!(space.available, 3 * GIB);
        assert_eq!(space.total, 1024 * GIB);
        assert_eq!(space.level, SpaceLevel::Low);
        assert_eq!(OutputMeters::sample(&rig.recorder).free_space, Some(space));
        rig.recorder.stop().expect("it stops");
        assert_eq!(rig.recorder.free_space(), None, "the watch ended");
        assert_eq!(
            OutputMeters::sample(&rig.recorder),
            OutputSnapshot::default(),
            "the meters report nothing either"
        );
    }

    #[test]
    fn low_space_is_said_under_record_and_a_full_disk_stops_it() {
        let rig = rig(3 * GIB);
        rig.recorder.start().expect("it starts, warned");
        assert_eq!(note(&rig.recorder).as_deref(), Some(SPACE_LOW));

        rig.probe.set(Ok(free(500 * MIB)));
        wait_until("the watch to stop it", || {
            rig.inner.stops.load(Ordering::SeqCst) == 1
        });
        wait_until("the reason", || {
            matches!(
                rig.recorder.status(),
                RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
            )
        });
        assert_eq!(rig.reserves.held(), 0, "given back before the stop");
        // The user's stop that comes after it gets the file.
        assert_eq!(rig.recorder.stop(), Ok(file()));
        assert_eq!(rig.recorder.stop(), Err(RecorderError::NotRecording));

        // The next start is refused, as space is still short: that is
        // what the status says now.
        assert_eq!(
            rig.recorder.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(problem(&rig.recorder).as_deref(), Some(DISK_FULL));
    }

    #[test]
    fn a_refused_start_is_said_over_the_last_recording_until_the_next_start() {
        let rig = rig(500 * MIB);
        // A file saved before, and what the recorder says of it.
        *lock(&rig.inner.says) = Some(RecorderStatus::Ready {
            setup: "Primary display".into(),
            last: Some(file()),
            problem: Some("The recording before stopped.".into()),
        });
        assert_eq!(
            rig.recorder.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(problem(&rig.recorder).as_deref(), Some(DISK_FULL));
        // Space came back: the next start forgets the refusal.
        *lock(&rig.inner.says) = None;
        rig.probe.set(Ok(free(100 * GIB)));
        rig.recorder.start().expect("it starts");
        rig.recorder.stop().expect("it stops");
        assert_eq!(problem(&rig.recorder), None);
    }

    #[test]
    fn a_recording_refused_just_after_its_start_says_why() {
        let rig = rig(500 * MIB);
        let path = rig.inner.start().expect("the recorder's own start");
        assert_eq!(
            rig.recorder.watch_started(path),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(rig.inner.stops.load(Ordering::SeqCst), 1);
        assert_eq!(problem(&rig.recorder).as_deref(), Some(DISK_FULL));
    }

    #[test]
    fn the_space_stop_hook_is_told_of_the_watch_s_stop_only() {
        let told = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&told);
        let mut rig = rig(100 * GIB);
        rig.recorder = rig.recorder.with_space_stop_hook(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        // The user's own stop says nothing.
        rig.recorder.start().expect("it starts");
        assert_eq!(rig.recorder.stop(), Ok(file()));
        assert_eq!(told.load(Ordering::SeqCst), 0);

        rig.recorder.start().expect("it starts again");
        rig.probe.set(Ok(free(500 * MIB)));
        wait_until("the hook", || told.load(Ordering::SeqCst) == 1);
        assert_eq!(rig.inner.stops.load(Ordering::SeqCst), 2);
        assert_eq!(rig.recorder.stop(), Ok(file()));
        assert_eq!(told.load(Ordering::SeqCst), 1, "once");
    }

    #[test]
    fn space_falling_low_while_recording_is_said_under_record() {
        let rig = rig(100 * GIB);
        rig.recorder.start().expect("it starts");
        rig.probe.set(Ok(free(3 * GIB)));
        wait_until("the warning", || {
            note(&rig.recorder).as_deref() == Some(SPACE_LOW)
        });
        assert_eq!(rig.inner.stops.load(Ordering::SeqCst), 0, "still recording");
        assert_eq!(rig.recorder.stop(), Ok(file()));
        assert!(matches!(
            rig.recorder.status(),
            RecorderStatus::Ready { problem: None, .. }
        ));
    }

    #[test]
    fn the_low_space_line_goes_once_there_is_room_again() {
        let rig = rig(3 * GIB);
        rig.recorder.start().expect("it starts, warned");
        assert_eq!(note(&rig.recorder).as_deref(), Some(SPACE_LOW));
        rig.probe.set(Ok(free(200 * GIB)));
        wait_until("the line to go", || note(&rig.recorder).is_none());
        // Low again, said again.
        rig.probe.set(Ok(free(3 * GIB)));
        wait_until("the line to come back", || {
            note(&rig.recorder).as_deref() == Some(SPACE_LOW)
        });
        rig.recorder.stop().expect("it stops");
    }

    #[test]
    fn low_space_does_not_hide_that_a_recording_has_no_sound() {
        let rig = rig(3 * GIB);
        rig.recorder.start().expect("it starts, warned");
        let silent = "Recording without sound: audio did not start.";
        *lock(&rig.inner.says) = Some(RecorderStatus::Recording {
            path: file().path,
            recorded: Duration::from_secs(1),
            note: Some(silent.into()),
            paused: false,
        });
        assert_eq!(note(&rig.recorder).as_deref(), Some(silent));
        assert_eq!(
            rig.recorder.free_space().map(|space| space.level),
            Some(SpaceLevel::Low),
            "the transport bar still shows that space is low"
        );
        *lock(&rig.inner.says) = None;
        rig.recorder.stop().expect("it stops");
    }

    #[test]
    fn unreadable_space_records_without_the_watch() {
        let rig = rig(100 * GIB);
        rig.probe.set(Err(VolumeSpaceError::Unreadable));
        rig.recorder.start().expect("it starts all the same");
        assert_eq!(rig.reserves.held(), 0);
        let asked = rig.probe.asked().len();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(rig.probe.asked().len(), asked, "no watch runs");
        assert_eq!(rig.recorder.stop(), Ok(file()));
    }

    #[test]
    fn a_start_refused_during_a_recording_leaves_its_levels_alone() {
        use crate::ports::volume_space::SpaceThresholds;
        let inner = Arc::new(FakeRecorder::default());
        let monitor = DiskSpaceMonitor::new(
            Arc::new(InMemoryVolumeSpace::new(Ok(free(3 * GIB)))),
            Arc::new(InMemoryEmergencyReserve::new()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        let stop_below = Arc::new(Mutex::new(GIB));
        let source = Arc::clone(&stop_below);
        let recorder = SpaceWatchedRecorder::new(inner.clone(), Arc::new(Folder), monitor)
            .with_interval(Duration::from_millis(5))
            .with_thresholds(Arc::new(move || SpaceThresholds {
                low_floor: 4 * GIB,
                low_seconds: 600,
                critical_floor: *lock(&source),
                critical_seconds: 60,
            }));
        recorder.start().expect("it starts");
        // Levels that would stop it now are saved, and Start is pressed
        // again: the running recording keeps the levels it started with.
        *lock(&stop_below) = 3 * GIB + 1;
        assert_eq!(recorder.start(), Err(RecorderError::Busy));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(inner.stops.load(Ordering::SeqCst), 0);
        assert!(*lock(&inner.running));
        recorder.stop().expect("it stops");
    }

    #[test]
    fn each_start_takes_the_thresholds_of_its_moment() {
        use crate::ports::volume_space::SpaceThresholds;
        let inner = Arc::new(FakeRecorder::default());
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(3 * GIB))));
        let monitor = DiskSpaceMonitor::new(
            probe,
            Arc::new(InMemoryEmergencyReserve::new()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        let stop_below = Arc::new(Mutex::new(GIB));
        let source = Arc::clone(&stop_below);
        let recorder = SpaceWatchedRecorder::new(inner.clone(), Arc::new(Folder), monitor)
            .with_interval(Duration::from_millis(5))
            .with_thresholds(Arc::new(move || SpaceThresholds {
                low_floor: 4 * GIB,
                low_seconds: 600,
                critical_floor: *lock(&source),
                critical_seconds: 60,
            }));
        // 3 GiB free: below the 4 GiB warning, above the 1 GiB stop.
        recorder.start().expect("it starts");
        assert_eq!(note(&recorder).as_deref(), Some(SPACE_LOW));
        recorder.stop().expect("it stops");
        // The setting changed meanwhile: 3 GiB is now below the stop.
        *lock(&stop_below) = 3 * GIB + 1;
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        // Levels that are not valid keep the last ones.
        *lock(&stop_below) = 5 * GIB;
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(inner.starts.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_start_is_watched_whatever_the_recorder_said_before_it() {
        for said in [
            RecorderStatus::Starting,
            RecorderStatus::Unavailable {
                reason: "not yet".into(),
            },
        ] {
            let rig = rig(100 * GIB);
            *lock(&rig.inner.says) = Some(said);
            rig.recorder.start().expect("it starts");
            assert_eq!(rig.reserves.held(), 256 * MIB, "the reserve is held");
            let asked = rig.probe.asked().len();
            wait_until("the watch to read", || rig.probe.asked().len() > asked);
            rig.recorder.stop().expect("it stops");
            assert_eq!(rig.reserves.held(), 0);
        }
    }

    /// A recorder whose start waits until it is let go.
    struct SlowStart {
        inner: FakeRecorder,
        entered: crossbeam_channel::Sender<()>,
        go: crossbeam_channel::Receiver<()>,
    }

    impl Recorder for SlowStart {
        fn status(&self) -> RecorderStatus {
            self.inner.status()
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            self.entered.send(()).unwrap();
            self.go.recv().unwrap();
            self.inner.start()
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            self.inner.stop()
        }
    }

    #[test]
    fn a_stop_during_a_start_is_busy_at_once() {
        let (entered, started) = bounded(1);
        let (release, go) = bounded(1);
        let slow = Arc::new(SlowStart {
            inner: FakeRecorder::default(),
            entered,
            go,
        });
        let monitor = DiskSpaceMonitor::new(
            Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB)))),
            Arc::new(InMemoryEmergencyReserve::new()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        let recorder = Arc::new(SpaceWatchedRecorder::new(slow, Arc::new(Folder), monitor));
        let starting = {
            let recorder = Arc::clone(&recorder);
            std::thread::spawn(move || recorder.start())
        };
        started.recv().unwrap();
        assert_eq!(recorder.stop(), Err(RecorderError::Busy));
        release.send(()).unwrap();
        starting.join().unwrap().expect("it starts");
        assert_eq!(recorder.stop(), Ok(file()));
    }

    #[test]
    fn a_recording_that_ended_on_its_own_gets_a_new_watch() {
        let rig = rig(100 * GIB);
        rig.recorder.start().expect("it starts");
        // The pipeline ends without a stop through the watch.
        *lock(&rig.inner.running) = false;
        rig.recorder.start().expect("a new recording starts");
        assert_eq!(rig.inner.starts.load(Ordering::SeqCst), 2);
        assert_eq!(rig.reserves.held(), 256 * MIB);
        // The new one is watched: a critical read stops it.
        rig.probe.set(Ok(free(500 * MIB)));
        wait_until("the watch to stop it", || {
            rig.inner.stops.load(Ordering::SeqCst) == 1
        });
        assert_eq!(rig.recorder.stop(), Ok(file()));
    }

    #[test]
    fn a_second_start_leaves_the_running_recording_watched() {
        let rig = rig(100 * GIB);
        rig.recorder.start().expect("it starts");
        assert_eq!(rig.recorder.start(), Err(RecorderError::Busy));
        assert_eq!(rig.reserves.held(), 256 * MIB, "the reserve stays");
        let asked = rig.probe.asked().len();
        wait_until("more reads", || rig.probe.asked().len() > asked + 2);
        // The watch still stops it before the disk is full.
        rig.probe.set(Ok(free(500 * MIB)));
        wait_until("the watch to stop it", || {
            rig.inner.stops.load(Ordering::SeqCst) == 1
        });
        assert_eq!(rig.recorder.stop(), Ok(file()));
    }

    #[test]
    fn a_full_write_gets_the_reserve_back_and_stops_the_recording() {
        use std::io::Write;

        use crate::ports::muxing::SyncWrite;

        /// A volume full while the reserve is held.
        struct Full(InMemoryEmergencyReserve);

        impl Write for Full {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.0.held() > 0 {
                    return Err(std::io::ErrorKind::StorageFull.into());
                }
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        impl SyncWrite for Full {
            fn sync_data(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let inner = Arc::new(FakeRecorder::default());
        let reserves = InMemoryEmergencyReserve::new();
        let monitor = DiskSpaceMonitor::new(
            Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB)))),
            Arc::new(reserves.clone()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        let valve = SpaceValve::new();
        // Reads every minute: only the full write can stop it here.
        let recorder = SpaceWatchedRecorder::new(inner.clone(), Arc::new(Folder), monitor)
            .with_interval(Duration::from_secs(60))
            .with_valve(valve.clone());
        recorder.start().expect("it starts");
        assert_eq!(reserves.held(), 256 * MIB);

        let mut sink = valve.back_sink(Box::new(Full(reserves.clone())));
        sink.write_all(b"fragment")
            .expect("written in the reserve's room");
        wait_until("the watch to stop it", || {
            inner.stops.load(Ordering::SeqCst) == 1
        });
        wait_until("the reason", || {
            matches!(
                recorder.status(),
                RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
            )
        });
        assert_eq!(recorder.stop(), Ok(file()), "the file is kept");

        // The next recording holds a new reserve and its writes go on.
        recorder.start().expect("it starts again");
        assert!(!valve.opened());
        assert_eq!(reserves.held(), 256 * MIB);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(inner.stops.load(Ordering::SeqCst), 1, "still recording");
        recorder.stop().expect("it stops");
        assert_eq!(reserves.held(), 0);
    }

    #[test]
    fn a_file_written_in_bursts_has_a_steady_rate() {
        // 10 MB every ten seconds is 1 MB/s, read as 5 MB/s once and
        // as nothing four times.
        let mut rate = 1_000_000;
        for read in 0..200 {
            let measured = if read % 5 == 0 { 5_000_000 } else { 0 };
            rate = steadied(rate, measured);
            assert!((700_000..1_300_000).contains(&rate), "{rate}");
        }
    }

    #[test]
    fn the_rate_is_what_the_file_grew() {
        let start = Instant::now();
        let later = start + Duration::from_millis(500);
        assert_eq!(
            growth((start, Some(1_000)), (later, Some(3_001_000))),
            Some(6_000_000)
        );
        assert_eq!(growth((start, None), (later, Some(10))), None);
        assert_eq!(growth((start, Some(10)), (later, Some(10))), Some(0));
        assert_eq!(growth((start, Some(10)), (start, Some(20))), None);
    }
}
