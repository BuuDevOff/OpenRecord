//! Performance statistics, measured and sent only while the user allows
//! them (ADR-0368), a consent apart from that of the fault reports.
//!
//! - [`Statistics`] is that consent's store with a gate: a no closes it at
//!   once and drops what was being measured.
//! - [`start`] runs one thread. It sleeps while the gate is closed. Once
//!   open it looks every [`SAMPLE_PERIOD`] at what is recorded or
//!   streamed, and reads the figures only while something is.
//! - A [`Session`] is one recording or stream, or the part of it with the
//!   same encoder, size and rate. It is sent when it ends, in one report,
//!   if it lasted [`SHORTEST`]. One still running when Open Record closes
//!   is not sent: the exit waits for nobody.
//!
//! Nothing here logs a warning: a figure that misses is no fault to tell,
//! and its log line would be sent with the fault reports.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::performance_reports::{
    EncodedVideo, Gauge, Machine, PerformanceReport, PerformanceReports, Spread, Timing,
};
use openrecord_application::ports::resources::FrameDrops;
use openrecord_application::ports::telemetry_consent::{TelemetryConsent, TelemetryConsentStore};
use openrecord_telemetry::RunTimings;
use tracing::{debug, info};

mod readings;

pub use readings::AppReadings;

/// The time between two samples.
pub const SAMPLE_PERIOD: Duration = Duration::from_secs(5);
/// The shortest session worth a report: the start of an encoder would
/// weigh too much on a shorter one.
pub const SHORTEST: Duration = Duration::from_secs(30);
/// The fewest samples a report is made of.
const FEWEST_SAMPLES: usize = 3;
/// The longest session: a longer one is told in several reports.
pub const LONGEST: Duration = Duration::from_hours(12);

/// Whether the statistics may be measured, and how often that changed: a
/// no then a yes between two looks still ends what was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Allowed {
    on: bool,
    changes: u64,
    ended: bool,
}

/// What the consent, the thread and the exit share.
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
        allowed.changes += 1;
        drop(allowed);
        self.changed.notify_all();
    }

    /// Wait for the gate to be open, or the end.
    fn opened(&self) -> Allowed {
        let allowed = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
        *self
            .changed
            .wait_while(allowed, |allowed| !allowed.on && !allowed.ended)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait `period`, less when the gate changes from `known`. Whether it
    /// is still as known.
    fn same_after(&self, known: Allowed, period: Duration) -> bool {
        let allowed = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
        let (allowed, _) = self
            .changed
            .wait_timeout_while(allowed, period, |allowed| *allowed == known)
            .unwrap_or_else(PoisonError::into_inner);
        *allowed == known
    }
}

/// The consent to the statistics, and the gate it opens.
#[derive(Clone)]
pub struct Statistics {
    kept: Arc<dyn TelemetryConsentStore>,
    gate: Arc<Gate>,
}

impl Statistics {
    /// The consent of `kept`; one that cannot be read is a no.
    pub fn new(kept: Arc<dyn TelemetryConsentStore>) -> Self {
        let on = kept.consent().is_ok_and(TelemetryConsent::may_send);
        Self {
            kept,
            gate: Arc::new(Gate {
                allowed: Mutex::new(Allowed {
                    on,
                    changes: 0,
                    ended: false,
                }),
                changed: Condvar::new(),
            }),
        }
    }
}

impl TelemetryConsentStore for Statistics {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        self.kept.consent()
    }

    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError> {
        // Closed at once, whatever the disk says; open once it is kept.
        if !consent.may_send() {
            self.gate.change(|allowed| allowed.on = false);
        }
        self.kept.save_consent(consent)?;
        if consent.may_send() && !self.gate.read().on {
            self.gate.change(|allowed| allowed.on = true);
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
    /// The latencies, and the bytes sent.
    pub timings: RunTimings,
    /// The frames lost.
    pub drops: FrameDrops,
    /// The blocks of sound that missed.
    pub audio_gaps: u64,
}

/// Where the figures come from.
pub trait Readings: Send {
    /// What runs now. Never waits, and starts nothing.
    fn activity(&mut self) -> Activity;
    /// The gauges that can be read now. The first ones of a session make
    /// what reads them.
    fn gauges(&mut self) -> Vec<(Gauge, f64)>;
    /// The counts so far.
    fn totals(&mut self) -> Totals;
    /// The destinations that receive the stream now.
    fn destinations(&mut self) -> usize;
    /// The computer's parts.
    fn machine(&mut self) -> Machine;
    /// A session ended: let go of what reads the gauges.
    fn rest(&mut self);
}

/// One recording or stream being measured.
struct Session {
    video: EncodedVideo,
    encodes: usize,
    recording: bool,
    streaming: bool,
    destinations: usize,
    began: Totals,
    /// The counts and the moment of the last look.
    last: (Totals, Instant),
    lasted: Duration,
    samples: usize,
    read: Vec<(Gauge, Vec<f64>)>,
}

impl Session {
    fn new(running: &Running, totals: &Totals, now: Instant) -> Self {
        Self {
            video: running.video.clone(),
            encodes: running.encodes,
            recording: running.recording,
            streaming: running.streaming,
            destinations: 0,
            began: *totals,
            last: (*totals, now),
            lasted: Duration::ZERO,
            samples: 0,
            read: Vec::new(),
        }
    }

    /// Add a look at `running`, made at `now`.
    fn look(&mut self, running: &Running, readings: &mut dyn Readings, now: Instant) {
        let totals = readings.totals();
        let (before, then) = std::mem::replace(&mut self.last, (totals, now));
        let since = now.saturating_duration_since(then);
        // A computer that slept did not record meanwhile, and what is
        // paused costs less than what is not.
        let measured = !running.paused && since <= SAMPLE_PERIOD * 3;
        let mut gauges = readings.gauges();
        if !measured {
            return;
        }
        self.lasted += since;
        self.samples += 1;
        self.encodes = self.encodes.max(running.encodes);
        self.recording |= running.recording;
        self.streaming |= running.streaming;
        if running.streaming {
            self.destinations = self.destinations.max(readings.destinations());
            let bytes = totals
                .timings
                .bytes_sent
                .saturating_sub(before.timings.bytes_sent);
            if !since.is_zero() {
                #[allow(clippy::cast_precision_loss)]
                let kbps = bytes as f64 * 8.0 / 1000.0 / since.as_secs_f64();
                gauges.push((Gauge::Upload, kbps));
            }
        }
        for (gauge, value) in gauges {
            if !value.is_finite() || value < 0.0 {
                continue;
            }
            match self.read.iter_mut().find(|(known, _)| *known == gauge) {
                Some((_, values)) => values.push(value),
                None => self.read.push((gauge, vec![value])),
            }
        }
    }

    /// The report, once the counts are `totals`; `None` when too short.
    fn end(self, totals: &Totals, machine: impl FnOnce() -> Machine) -> Option<PerformanceReport> {
        if self.lasted < SHORTEST || self.samples < FEWEST_SAMPLES {
            return None;
        }
        let (now, began) = (&totals.timings, &self.began.timings);
        let encoded = now.encode.since(&began.encode);
        let timings = [
            (Timing::Compose, now.compose.since(&began.compose)),
            (
                Timing::CaptureToOutput,
                now.capture_to_output.since(&began.capture_to_output),
            ),
            (Timing::Encode, encoded),
        ]
        .into_iter()
        .filter_map(|(timing, counts)| Some((timing, counts.percentiles()?)))
        .collect();
        let (lost, before) = (&totals.drops, &self.began.drops);
        Some(PerformanceReport {
            machine: machine(),
            video: self.video,
            encodes: self.encodes,
            recording: self.recording,
            streaming: self.streaming,
            destinations: self.destinations,
            lasted: self.lasted,
            samples: self.samples,
            gauges: self
                .read
                .into_iter()
                .filter_map(|(gauge, values)| Some((gauge, spread(values)?)))
                .collect(),
            timings,
            frames: Some(encoded.count()).filter(|frames| *frames > 0),
            drops: FrameDrops {
                capture: lost.capture.saturating_sub(before.capture),
                canvas: lost.canvas.saturating_sub(before.canvas),
                encoder: lost.encoder.saturating_sub(before.encoder),
                network: lost.network.saturating_sub(before.network),
            },
            audio_gaps: totals.audio_gaps.saturating_sub(self.began.audio_gaps),
        })
    }
}

/// The average, 95th percentile (nearest rank) and peak of `values`.
fn spread(mut values: Vec<f64>) -> Option<Spread> {
    values.sort_by(f64::total_cmp);
    let peak = *values.last()?;
    let rank = (values.len() * 95).div_ceil(100);
    #[allow(clippy::cast_precision_loss)]
    let average = values.iter().sum::<f64>() / values.len() as f64;
    Some(Spread {
        average,
        p95: values[rank - 1],
        peak,
    })
}

/// What is being measured, from one look to the next.
#[derive(Default)]
struct Watch {
    session: Option<Session>,
}

impl Watch {
    /// Look at what runs at `now`; the report of a session that ended.
    fn look(&mut self, readings: &mut dyn Readings, now: Instant) -> Option<PerformanceReport> {
        let running = match readings.activity() {
            Activity::Unknown => return None,
            Activity::Idle => None,
            Activity::Running(running) => Some(running),
        };
        let goes_on = self.session.as_ref().is_some_and(|session| {
            running
                .as_ref()
                .is_some_and(|running| running.video == session.video)
                && session.lasted < LONGEST
        });
        if goes_on {
            if let (Some(session), Some(running)) = (&mut self.session, &running) {
                session.look(running, readings, now);
            }
            return None;
        }
        let ended = self.session.take().and_then(|session| {
            let totals = readings.totals();
            session.end(&totals, || readings.machine())
        });
        match &running {
            Some(running) => {
                let totals = readings.totals();
                // The first reading of a percentage only says since when.
                let _ = readings.gauges();
                self.session = Some(Session::new(running, &totals, now));
            }
            None => readings.rest(),
        }
        ended
    }
}

/// Ends the thread when dropped, without waiting for it.
#[derive(Debug)]
pub struct Measuring(Arc<Gate>);

impl Drop for Measuring {
    fn drop(&mut self) {
        self.0.change(|allowed| {
            allowed.on = false;
            allowed.ended = true;
        });
    }
}

/// Measure what `readings` read and send it through `reports` while
/// `statistics` allow it, on a thread of its own, until what is returned
/// is dropped.
pub fn start(
    statistics: &Statistics,
    readings: impl Readings + 'static,
    reports: impl PerformanceReports + 'static,
    period: Duration,
) -> Measuring {
    let gate = Arc::clone(&statistics.gate);
    let measuring = Measuring(Arc::clone(&gate));
    let spawned = std::thread::Builder::new()
        .name("performance statistics".into())
        .spawn(move || run(&gate, readings, &reports, period));
    if let Err(error) = spawned {
        info!(%error, "no thread for the performance statistics");
    }
    measuring
}

fn run(
    gate: &Gate,
    mut readings: impl Readings,
    reports: &dyn PerformanceReports,
    period: Duration,
) {
    loop {
        let allowed = gate.opened();
        if allowed.ended {
            return;
        }
        let mut watch = Watch::default();
        while gate.same_after(allowed, period) {
            let ended = watch.look(&mut readings, Instant::now());
            if let Some(report) = ended.filter(|_| gate.read() == allowed) {
                // One not received is let go: nothing is kept on the disk.
                let sent = reports.send(&report);
                debug!(?sent, "performance statistics");
            }
        }
        readings.rest();
    }
}

#[cfg(test)]
#[path = "performance_tests.rs"]
mod tests;
