//! The statistics, measured and sent once the user said yes (ADR-0377):
//! how recordings and streams ran (ADR-0368, ADR-0369), and how often
//! things are used. Each has a consent of its own, apart from that of the
//! fault reports.
//!
//! - [`Statistics`] holds both consents with a gate: a no closes it at once,
//!   drops what was being measured and deletes what was not sent yet.
//! - [`start`] runs one thread. It sleeps while nothing is allowed. Else it
//!   looks every few seconds at what is recorded or streamed, and reads the
//!   figures only while something is.
//! - A summary is written into the [`Outbox`] when a session ends, and sent
//!   once nothing is recorded or streamed any more: no request leaves
//!   during a recording or a stream. One that cannot be sent is tried again
//!   later, at growing intervals, also after a restart.
//!
//! Nothing here logs a warning: a figure that misses is no fault to tell,
//! and its log line would be sent with the fault reports.

use std::hash::{BuildHasher as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::fault_reports::NotReceived;
use openrecord_application::ports::performance_reports::{
    EncodedVideo, Features, Figure, Machine, PerformanceReports, SceneCounts, StatisticsChoices,
    StatisticsLevel, StreamedTo,
};
use openrecord_application::ports::telemetry_consent::{
    InMemoryTelemetryConsent, TelemetryConsent, TelemetryConsentStore,
};
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_domain::ids::DestinationId;
use openrecord_telemetry::outbox::OUTBOX_DIR;
use openrecord_telemetry::state_files::{
    PERFORMANCE_CONSENT_FILE, STATISTICS_LEVEL_FILE, USAGE_CONSENT_FILE,
};
use openrecord_telemetry::usage::USAGE_FILE;
use openrecord_telemetry::{
    FileStatisticsLevel, FileTelemetryConsent, Outbox, RunCounts, Told, UsageLog,
};
use tracing::{debug, info};

mod readings;
mod session;
mod usage;

pub use readings::{AppReadings, Parts};

use session::Watch;
use usage::Usage;

/// The time between two looks while nothing is measured.
pub const LOOK_PERIOD: Duration = Duration::from_secs(5);
/// The time before a summary left by an earlier run is sent.
const FIRST_SEND: Duration = Duration::from_secs(60);
/// The time before one not received is sent again, doubled each time.
const FIRST_RETRY: Duration = Duration::from_secs(60);
/// The longest time between two tries.
const LONGEST_RETRY: Duration = Duration::from_hours(6);
/// How long the exit waits for what was measured to be written down.
const LAST_WRITE: Duration = Duration::from_secs(1);

/// 128 bits nobody can guess and nothing repeats, from the random keys the
/// standard library gives its hash tables.
fn random_id() -> u128 {
    let half = || {
        let state = std::collections::hash_map::RandomState::new();
        u128::from(state.build_hasher().finish())
    };
    (half() << 64) | half()
}

/// `time`, half as long to half as long again: computers that lost the same
/// server do not all come back at once.
fn jittered(time: Duration) -> Duration {
    let part = u32::try_from(random_id() % 1000).unwrap_or(500);
    time / 2 + time * part / 1000
}

/// What may be measured, and how often each answer changed: a no then a yes
/// between two looks still ends what was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Allowed {
    on: [bool; 2],
    changes: [u64; 2],
    ended: bool,
}

impl Allowed {
    const fn may(&self, told: Told) -> bool {
        self.on[told as usize]
    }

    const fn differs(&self, other: &Self, told: Told) -> bool {
        self.changes[told as usize] != other.changes[told as usize]
    }
}

/// What the consents, the thread and the exit share.
#[derive(Debug)]
struct Gate {
    allowed: Mutex<Allowed>,
    changed: Condvar,
}

impl Gate {
    fn read(&self) -> Allowed {
        *self.allowed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Allowed)) {
        let mut allowed = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut allowed);
        drop(allowed);
        self.changed.notify_all();
    }

    fn answer(&self, told: Told, on: bool) {
        self.change(|allowed| {
            allowed.on[told as usize] = on;
            allowed.changes[told as usize] += 1;
        });
    }

    /// Wait for something to be allowed, or the end.
    fn opened(&self) -> Allowed {
        let allowed = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
        *self
            .changed
            .wait_while(allowed, |allowed| {
                allowed.on == [false; 2] && !allowed.ended
            })
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait `period`, less when the gate changes from `known`; how it is
    /// then.
    fn after(&self, known: Allowed, period: Duration) -> Allowed {
        let allowed = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
        let (allowed, _) = self
            .changed
            .wait_timeout_while(allowed, period, |allowed| *allowed == known)
            .unwrap_or_else(PoisonError::into_inner);
        *allowed
    }
}

/// Where the statistics keep what they need.
#[derive(Debug)]
struct Files {
    outbox: Outbox,
    level: FileStatisticsLevel,
    usage: PathBuf,
}

/// Both consents, the gate they open, and the files behind it.
#[derive(Clone)]
pub struct Statistics {
    performance: Arc<dyn TelemetryConsentStore>,
    usage: Arc<dyn TelemetryConsentStore>,
    gate: Arc<Gate>,
    /// None without a config directory: nothing is measured then.
    files: Option<Arc<Files>>,
    /// Whether this is the first start on this computer.
    first_start: bool,
}

impl Statistics {
    /// The consents kept in `config_dir`; one that cannot be read is a no.
    /// `first_start` says whether Open Record never ran here before. Nothing
    /// is measured before a yes.
    pub fn in_dir(config_dir: Option<&Path>, first_start: bool) -> Self {
        let Some(dir) = config_dir else {
            let none = || Arc::new(InMemoryTelemetryConsent::default());
            return Self::new(none(), none(), None, first_start);
        };
        let performance = FileTelemetryConsent::for_statistics(dir.join(PERFORMANCE_CONSENT_FILE));
        let usage = FileTelemetryConsent::for_usage(dir.join(USAGE_CONSENT_FILE));
        let files = Files {
            outbox: Outbox::new(dir.join(OUTBOX_DIR)),
            level: FileStatisticsLevel::new(dir.join(STATISTICS_LEVEL_FILE)),
            usage: dir.join(USAGE_FILE),
        };
        Self::new(
            Arc::new(performance),
            Arc::new(usage),
            Some(files),
            first_start,
        )
    }

    fn new(
        performance: Arc<dyn TelemetryConsentStore>,
        usage: Arc<dyn TelemetryConsentStore>,
        files: Option<Files>,
        first_start: bool,
    ) -> Self {
        let on =
            |kept: &dyn TelemetryConsentStore| kept.consent().is_ok_and(TelemetryConsent::may_send);
        let allowed = Allowed {
            on: [on(&*performance), on(&*usage)],
            changes: [0; 2],
            ended: false,
        };
        Self {
            performance,
            usage,
            gate: Arc::new(Gate {
                allowed: Mutex::new(allowed),
                changed: Condvar::new(),
            }),
            files: files.map(Arc::new),
            first_start,
        }
    }

    /// The consent to the statistics that tell `told`.
    pub fn consent_to(&self, told: Told) -> StatisticsConsent {
        StatisticsConsent {
            all: self.clone(),
            told,
        }
    }

    /// Whether anything may be measured now.
    #[cfg(test)]
    pub fn allows_any(&self) -> bool {
        self.gate.read().on != [false; 2]
    }

    /// Delete what was kept of statistics the user does not allow.
    fn forget(&self, told: Told) {
        let Some(files) = &self.files else {
            return;
        };
        files.outbox.clear(told);
        if told == Told::Usage {
            UsageLog::forget(&files.usage);
        }
    }
}

impl StatisticsChoices for Statistics {
    fn level(&self) -> StatisticsLevel {
        let files = self.files.as_ref();
        files.map_or_else(StatisticsLevel::default, |files| {
            files.level.load(SystemTime::now())
        })
    }

    fn save_level(&self, level: StatisticsLevel) -> Result<(), ApplicationError> {
        let files = self.files.as_ref().ok_or_else(|| {
            ApplicationError::Adapter("there is no folder to keep the settings in".into())
        })?;
        files.level.save(level, SystemTime::now())
    }

    fn last_summary(&self) -> Option<String> {
        self.files.as_ref()?.outbox.last(Told::Performance)
    }
}

/// One of the two consents of [`Statistics`].
#[derive(Clone)]
pub struct StatisticsConsent {
    all: Statistics,
    told: Told,
}

impl StatisticsConsent {
    fn kept(&self) -> &dyn TelemetryConsentStore {
        match self.told {
            Told::Performance => &*self.all.performance,
            Told::Usage => &*self.all.usage,
        }
    }
}

impl TelemetryConsentStore for StatisticsConsent {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        self.kept().consent()
    }

    fn answered(&self) -> bool {
        self.kept().answered()
    }

    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError> {
        // Closed at once, whatever the disk says; open once it is kept.
        if !consent.may_send() {
            self.all.gate.answer(self.told, false);
            self.all.forget(self.told);
        }
        self.kept().save_consent(consent)?;
        if consent.may_send() && !self.all.gate.read().may(self.told) {
            self.all.gate.answer(self.told, true);
        }
        Ok(())
    }
}

/// What is recorded or streamed now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    /// The first video encoded, the program's when it is.
    pub video: EncodedVideo,
    /// How many videos are encoded at once.
    pub encodes: usize,
    /// Something is recorded.
    pub recording: bool,
    /// Something is streamed.
    pub streaming: bool,
    /// It is all paused.
    pub paused: bool,
}

/// What is going on, as far as it can be told without waiting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    /// An output is starting or stopping: ask again.
    Unknown,
    /// Nothing is recorded or streamed.
    Idle,
    /// Something is.
    Running(Running),
}

/// The counts of the whole run so far.
#[derive(Debug, Clone, Copy, Default)]
pub struct Totals {
    /// Those of the media.
    pub run: RunCounts,
    /// Pictures the first video's encoder took; `None` when it does not
    /// tell while it runs.
    pub first_frames: Option<u64>,
    /// Memory pages brought in.
    pub page_faults: Option<u32>,
}

/// A destination of the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destination {
    /// Which it is, never told.
    pub id: DestinationId,
    /// Whether it receives the stream now.
    pub live: bool,
    /// How much waits for it.
    pub queued: Duration,
    /// What it did since its stream began.
    pub so_far: StreamedTo,
}

/// Where the figures come from.
pub trait Readings: Send {
    /// What runs now. Never waits, and starts nothing.
    fn activity(&mut self) -> Activity;
    /// The figures that can be read now. The first ones of a session make
    /// what reads them.
    fn figures(&mut self) -> Vec<(Figure, f64)>;
    /// The counts so far.
    fn totals(&mut self) -> Totals;
    /// The destinations of the stream.
    fn destinations(&mut self) -> Vec<Destination>;
    /// The computer's parts and state.
    fn machine(&mut self) -> Machine;
    /// What the scenes hold.
    fn scene(&mut self) -> Option<SceneCounts>;
    /// What else is on.
    fn features(&mut self) -> Features;
    /// Why no graphics card encodes H.264, when one was looked for.
    fn card_refused(&mut self) -> Option<CardRefusal>;
    /// From the start of the program until it is ready to open its window.
    fn startup(&mut self) -> Option<Duration>;
    /// The processor time the calling thread took.
    fn thread_time(&mut self) -> Option<Duration>;
    /// Clips saved since the run began.
    fn clips(&mut self) -> u64;
    /// The interface's language and whether its theme is dark, `None` for
    /// what the user did not choose.
    fn look_chosen(&mut self) -> (Option<String>, Option<bool>);
    /// A session ended: let go of what reads the figures.
    fn rest(&mut self);
}

/// Ends the thread when dropped, once what it measured is written down.
#[derive(Debug)]
pub struct Measuring {
    gate: Arc<Gate>,
    /// Whether a report is being sent: that is not waited for.
    sending: Arc<AtomicBool>,
    /// Closed when the thread ends.
    ended: Receiver<()>,
}

impl Drop for Measuring {
    fn drop(&mut self) {
        self.gate.change(|allowed| allowed.ended = true);
        if !self.sending.load(Ordering::Acquire) {
            let _ = self.ended.recv_timeout(LAST_WRITE);
        }
    }
}

/// Measure what `readings` read and send it through `reports` while
/// `statistics` allow it, on a thread of its own, until what is returned
/// is dropped. It looks each `period` while nothing is measured. `None`
/// without a folder to write in.
pub fn start(
    statistics: &Statistics,
    readings: impl Readings + 'static,
    reports: impl PerformanceReports + 'static,
    period: Duration,
) -> Option<Measuring> {
    statistics.files.as_ref()?;
    let sending = Arc::new(AtomicBool::new(false));
    let (running, ended) = sync_channel::<()>(0);
    let measuring = Measuring {
        gate: Arc::clone(&statistics.gate),
        sending: Arc::clone(&sending),
        ended,
    };
    let statistics = statistics.clone();
    let spawned = std::thread::Builder::new()
        .name("performance statistics".into())
        .spawn(move || {
            let _running = running;
            let sender = Sender::new(sending);
            run(&statistics, readings, &reports, sender, period);
        });
    if let Err(error) = spawned {
        info!(%error, "no thread for the statistics");
    }
    Some(measuring)
}

/// When the next summary is sent.
struct Sender {
    sending: Arc<AtomicBool>,
    next: Instant,
    retry: Duration,
}

impl Sender {
    fn new(sending: Arc<AtomicBool>) -> Self {
        Self {
            sending,
            next: Instant::now() + jittered(FIRST_SEND),
            retry: FIRST_RETRY,
        }
    }

    /// Something new waits: send it at the next idle look, unless the
    /// server is being left alone.
    fn hurry(&mut self, now: Instant) {
        if self.retry == FIRST_RETRY {
            self.next = now;
        }
    }

    /// Send the oldest summary that waits, if it is time; the oldest of
    /// `only`, when that is all that may go now.
    fn send(
        &mut self,
        statistics: &Statistics,
        reports: &dyn PerformanceReports,
        now: Instant,
        only: Option<Told>,
    ) {
        let Some(files) = statistics.files.as_ref().filter(|_| now >= self.next) else {
            return;
        };
        let today = SystemTime::now();
        let waiting = only.map_or_else(
            || files.outbox.oldest(today),
            |told| files.outbox.oldest_of(told, today),
        );
        let Some(waiting) = waiting else {
            // What may not go now is looked for again once it may.
            if only.is_none() {
                self.next = now + FIRST_RETRY;
            }
            return;
        };
        self.sending.store(true, Ordering::Release);
        let allowed = statistics.gate.read();
        let sent = if allowed.ended || !allowed.may(waiting.told) {
            None
        } else {
            Some(reports.send(&waiting.text))
        };
        self.sending.store(false, Ordering::Release);
        debug!(?sent, "statistics");
        match sent {
            None => {}
            Some(Ok(()) | Err(NotReceived::Refused)) => {
                self.retry = FIRST_RETRY;
                // One that cannot be deleted would be sent for ever.
                self.next = if files.outbox.done(&waiting) {
                    now
                } else {
                    now + LONGEST_RETRY
                };
            }
            Some(Err(NotReceived::Later)) => {
                self.next = Instant::now() + jittered(self.retry);
                self.retry = (self.retry * 2).min(LONGEST_RETRY);
            }
        }
    }
}

fn run(
    statistics: &Statistics,
    mut readings: impl Readings,
    reports: &dyn PerformanceReports,
    mut sender: Sender,
    period: Duration,
) {
    let Some(files) = statistics.files.clone() else {
        return;
    };
    // A no the last run could not carry out in full.
    for told in [Told::Performance, Told::Usage] {
        if !statistics.gate.read().may(told) {
            statistics.forget(told);
        }
    }
    let mut watch = Watch::default();
    let mut usage: Option<Usage> = None;
    // This run is counted once, whatever the answers become.
    let mut first = statistics.first_start;
    let mut known = statistics.gate.opened();
    // Write `text` down, unless the user said no meanwhile.
    let keep = |told: Told, text: &str, known: &Allowed| {
        let kept = files.outbox.put(told, text, SystemTime::now());
        debug!(?kept, "statistics written");
        let now = statistics.gate.read();
        if !now.may(told) || now.differs(known, told) {
            files.outbox.clear(told);
        }
    };
    loop {
        if !known.ended && known.may(Told::Usage) && usage.is_none() {
            let version = env!("CARGO_PKG_VERSION");
            let log = UsageLog::begin(&files.usage, version, first, SystemTime::now());
            usage = Some(Usage::new(log, readings.clips(), Instant::now()));
            first = false;
        }
        let wait = watch
            .period()
            .map_or(period, |of_level| of_level.min(period));
        let now = statistics.gate.after(known, wait);
        if now.ended {
            if let Some(report) = watch.close(&mut readings) {
                keep(Told::Performance, &reports.written(&report), &now);
            }
            if let Some(usage) = usage.filter(|_| now.may(Told::Usage)) {
                usage.end(Instant::now());
            }
            return;
        }
        if now != known {
            if now.differs(&known, Told::Performance) {
                watch = Watch::default();
                readings.rest();
            }
            if now.differs(&known, Told::Usage) {
                usage = None;
                if !now.may(Told::Usage) {
                    // Written once more by a look that was under way.
                    statistics.forget(Told::Usage);
                }
            }
            known = if now.on == [false; 2] {
                statistics.gate.opened()
            } else {
                now
            };
            continue;
        }
        let activity = readings.activity();
        let looked = Instant::now();
        if known.may(Told::Performance) {
            let level = || statistics.level();
            if let Some(report) = watch.look(&activity, level, &mut readings, looked) {
                keep(Told::Performance, &reports.written(&report), &known);
                sender.hurry(looked);
            }
        }
        if let Some(usage) = &mut usage {
            // One waits at a time: without a connection the totals grow, and
            // leave the summaries their place.
            let room = || {
                let waiting = files.outbox.oldest_of(Told::Usage, SystemTime::now());
                waiting.is_none()
            };
            if let Some(report) = usage.look(&activity, &mut readings, looked, room) {
                keep(Told::Usage, &reports.usage_written(&report), &known);
                sender.hurry(looked);
            }
        }
        // The totals are a few hundred bytes: they go at once. A summary waits
        // for the recording or the stream to end.
        match activity {
            Activity::Idle if !watch.measures() => sender.send(statistics, reports, looked, None),
            Activity::Running(_) => {
                sender.send(statistics, reports, looked, Some(Told::Usage));
            }
            Activity::Idle | Activity::Unknown => {}
        }
    }
}

#[cfg(test)]
#[path = "performance_tests.rs"]
mod tests;
