//! One recording or stream being measured, and what it comes down to
//! (ADR-0368, ADR-0369). The memory of a session does not grow with it.

use std::time::{Duration, Instant};

use openrecord_application::ports::performance_reports::{
    Cost, Count, EncodedVideo, Ended, Figure, PerformanceReport, Spread, StatisticsLevel,
    StreamedTo, Timeline, Trend,
};
use openrecord_application::services::encode_loop::Pace;
use openrecord_telemetry::Distribution;

use super::{random_id, Activity, Destination, Readings, Running, Totals};

/// The shortest session worth a report: the start of an encoder would
/// weigh too much on a shorter one.
pub const SHORTEST: Duration = Duration::from_secs(30);
/// The fewest samples a report is made of.
const FEWEST_SAMPLES: usize = 3;
/// The longest session: a longer one is told in several reports.
pub const LONGEST: Duration = Duration::from_hours(12);
/// Two looks further apart than this had the computer asleep between them.
const ASLEEP: Duration = Duration::from_secs(15);
/// The most points of a timeline.
const MOST_POINTS: usize = 720;
/// The most destinations told: the server takes no more.
const MOST_DESTINATIONS: usize = 16;

/// The figures a timeline shows.
const TIMED: [Figure; 5] = [
    Figure::Cpu,
    Figure::Gpu,
    Figure::Memory,
    Figure::VideoMemory,
    Figure::Fps,
];

/// What is counted between two looks turns into a rate.
#[allow(clippy::cast_precision_loss)]
fn per_second(now: u64, before: u64, since: Duration) -> Option<f64> {
    // Counters read while a pipeline stops can go back: nothing is told.
    let more = now.checked_sub(before)?;
    (!since.is_zero()).then(|| more as f64 / since.as_secs_f64())
}

/// The averages of [`TIMED`] over equal periods. Once there are
/// [`MOST_POINTS`], each two become one.
struct Course {
    every: Duration,
    points: Vec<[Option<f64>; TIMED.len()]>,
    sums: [(f64, u32); TIMED.len()],
}

impl Course {
    fn new(every: Duration) -> Self {
        Self {
            every,
            points: Vec::new(),
            sums: Default::default(),
        }
    }

    /// Add what was read at `at`, counted in time measured.
    fn add(&mut self, at: Duration, read: &[(Figure, f64)]) {
        while at > self.every * u32::try_from(self.points.len() + 1).unwrap_or(u32::MAX) {
            self.close();
        }
        for (sum, timed) in self.sums.iter_mut().zip(TIMED) {
            if let Some((_, value)) = read.iter().find(|(figure, _)| *figure == timed) {
                sum.0 += value;
                sum.1 += 1;
            }
        }
    }

    /// End the period being added up.
    fn close(&mut self) {
        let sums = std::mem::take(&mut self.sums);
        self.points
            .push(sums.map(|(sum, count)| (count > 0).then(|| sum / f64::from(count))));
        if self.points.len() >= MOST_POINTS {
            self.points = self
                .points
                .chunks(2)
                .map(|two| {
                    std::array::from_fn(|figure| {
                        let read = two.iter().filter_map(|point| point[figure]);
                        let (sum, count) = read.fold((0.0, 0_u32), |(sum, n), v| (sum + v, n + 1));
                        (count > 0).then(|| sum / f64::from(count))
                    })
                })
                .collect();
            self.every *= 2;
        }
    }

    fn end(mut self) -> Timeline {
        if self.sums.iter().any(|(_, count)| *count > 0) {
            self.close();
        }
        Timeline {
            every: self.every,
            points: TIMED
                .into_iter()
                .enumerate()
                .map(|(at, figure)| (figure, self.points.iter().map(|point| point[at]).collect()))
                .collect(),
        }
    }
}

/// One recording or stream being measured.
struct Session {
    level: StatisticsLevel,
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
    missed: u64,
    read: Vec<(Figure, Distribution)>,
    /// Each destination as it was first seen and as it is now.
    streams: Vec<(Destination, Destination)>,
    course: Option<Course>,
    thread_time: Option<Duration>,
}

impl Session {
    fn new(
        level: StatisticsLevel,
        running: &Running,
        readings: &mut dyn Readings,
        now: Instant,
    ) -> Self {
        let totals = readings.totals();
        // The first reading of a percentage only says since when.
        let _ = readings.figures();
        // A stream that began before keeps what it had sent until now.
        let streams = readings.destinations().into_iter();
        Self {
            level,
            video: running.video.clone(),
            encodes: running.encodes,
            recording: running.recording,
            streaming: running.streaming,
            destinations: 0,
            began: totals,
            last: (totals, now),
            lasted: Duration::ZERO,
            samples: 0,
            missed: 0,
            read: Vec::new(),
            streams: streams.map(|seen| (seen, seen)).collect(),
            course: level.timeline_period().map(Course::new),
            thread_time: readings.thread_time(),
        }
    }

    /// Add a look at `running`, made at `now`.
    fn look(&mut self, running: &Running, readings: &mut dyn Readings, now: Instant) {
        let period = self.level.sample_period();
        let totals = readings.totals();
        let (before, then) = std::mem::replace(&mut self.last, (totals, now));
        let since = now.saturating_duration_since(then);
        let mut read = readings.figures();
        // A computer that slept did not record meanwhile, and what is
        // paused costs less than what is not.
        if running.paused || since > ASLEEP.max(period * 3) {
            return;
        }
        self.missed += u64::from(since > period * 2);
        self.lasted += since;
        self.samples += 1;
        self.encodes = self.encodes.max(running.encodes);
        self.recording |= running.recording;
        self.streaming |= running.streaming;
        if running.streaming {
            self.look_at_streams(readings, &mut read);
            let sent = (totals.run.bytes_sent, before.run.bytes_sent);
            read.extend(rate(Figure::Upload, sent, since, 8.0 / 1000.0));
        }
        if let (Some(now), Some(before)) = (totals.first_frames, before.first_frames) {
            read.extend(rate(Figure::Fps, (now, before), since, 1.0));
        }
        if totals.first_frames.is_some() {
            let bytes = |totals: &Totals| totals.run.pipelines.encode.output.bytes;
            let made = (bytes(&totals), bytes(&before));
            read.extend(rate(Figure::VideoBitrate, made, since, 8.0 / 1000.0));
        }
        read.retain(|(_, value)| value.is_finite() && *value >= 0.0);
        if let Some(course) = &mut self.course {
            course.add(self.lasted, &read);
        }
        for (figure, value) in read {
            match self.read.iter_mut().find(|(known, _)| *known == figure) {
                Some((_, values)) => values.add(value, self.lasted),
                None => self
                    .read
                    .push((figure, Distribution::new(value, self.lasted))),
            }
        }
    }

    fn look_at_streams(&mut self, readings: &mut dyn Readings, read: &mut Vec<(Figure, f64)>) {
        let now = readings.destinations();
        let live = now.iter().filter(|seen| seen.live);
        self.destinations = self.destinations.max(live.clone().count());
        if let Some(longest) = live.map(|seen| seen.queued).max() {
            read.push((Figure::StreamQueue, longest.as_secs_f64() * 1000.0));
        }
        for seen in now {
            match self
                .streams
                .iter_mut()
                .find(|(first, _)| first.id == seen.id)
            {
                Some((first, last)) => {
                    // A new stream starts its counters again.
                    if seen.so_far.bytes < last.so_far.bytes {
                        *first = seen.at_zero();
                    }
                    *last = seen;
                }
                None => self.streams.push((seen.at_zero(), seen)),
            }
        }
    }

    /// The report, once the session `ended`; `None` when too short.
    fn end(self, ended: Ended, readings: &mut dyn Readings) -> Option<PerformanceReport> {
        if self.lasted < SHORTEST || self.samples < FEWEST_SAMPLES {
            return None;
        }
        let totals = readings.totals();
        let trends = trends(&self.read);
        let mut figures: Vec<_> = self
            .read
            .iter()
            .map(|(figure, values)| (*figure, values.spread()))
            .collect();
        figures.extend(timings(&totals, &self.began, &self.video));
        let cpu = readings
            .thread_time()
            .zip(self.thread_time)
            .map(|(now, began)| now.saturating_sub(began));
        Some(PerformanceReport {
            id: random_id(),
            level: self.level,
            startup: readings.startup(),
            machine: readings.machine(),
            card_refused: (!self.video.backend.as_str().starts_with("hardware."))
                .then(|| readings.card_refused())
                .flatten(),
            video: self.video,
            encodes: self.encodes,
            recording: self.recording,
            streaming: self.streaming,
            destinations: self.destinations,
            ended,
            lasted: self.lasted,
            samples: self.samples,
            scene: readings.scene(),
            features: readings.features(),
            figures,
            trends,
            counts: counts(&totals, &self.began, self.streaming),
            streams: self
                .streams
                .iter()
                .filter(|_| self.streaming)
                .take(MOST_DESTINATIONS)
                .filter_map(|(first, last)| last.told_since(first))
                .collect(),
            timeline: self.course.map(Course::end),
            cost: Cost {
                cpu,
                samples_missed: self.missed,
            },
        })
    }
}

fn rate(
    figure: Figure,
    (now, before): (u64, u64),
    since: Duration,
    scale: f64,
) -> Option<(Figure, f64)> {
    Some((figure, per_second(now, before, since)? * scale))
}

fn trends(read: &[(Figure, Distribution)]) -> Vec<(Figure, Trend)> {
    read.iter()
        .filter(|(figure, _)| Figure::TRENDS.contains(figure))
        .map(|(figure, values)| (*figure, values.trend()))
        .collect()
}

/// The figures timed for each picture, since the session `began`.
fn timings(now: &Totals, began: &Totals, video: &EncodedVideo) -> Vec<(Figure, Spread)> {
    let encoded = |totals: &Totals| (&totals.run.pipelines.encode.latency).into();
    let encode: openrecord_telemetry::LatencyCounts = encoded(now);
    let (now, began_run) = (&now.run, &began.run);
    let pace = now
        .pipelines
        .encode
        .output
        .pace
        .since(&began_run.pipelines.encode.output.pace);
    [
        (
            Figure::Compose,
            now.compose.since(&began_run.compose).spread(),
        ),
        (
            Figure::CaptureToOutput,
            now.capture_to_output
                .since(&began_run.capture_to_output)
                .spread(),
        ),
        (
            Figure::CaptureToPreview,
            now.capture_to_preview
                .since(&began_run.capture_to_preview)
                .spread(),
        ),
        (Figure::Encode, encode.since(&encoded(began)).spread()),
        (Figure::FrameInterval, paced(&pace, video)),
        (
            Figure::AudioSync,
            now.audio_sync.since(&began_run.audio_sync).spread(),
        ),
    ]
    .into_iter()
    .filter_map(|(figure, spread)| Some((figure, spread?)))
    .collect()
}

/// The time between two pictures, in milliseconds of a video that lasts
/// what a picture of `video` lasts.
fn paced(pace: &Pace, video: &EncodedVideo) -> Option<Spread> {
    let samples = pace.count();
    let picture = video.frame_rate.frame_duration()?.as_secs_f64();
    #[allow(clippy::cast_precision_loss)] // sixty thousand at most
    let at = |per_mille| {
        openrecord_telemetry::metrics::enough_for(samples, per_mille)
            .then(|| pace.quantile_mille(per_mille))
            .flatten()
            .map(|mille| mille as f64 * picture)
    };
    (samples > 0).then(|| Spread {
        samples,
        p50: at(500),
        p90: at(900),
        p95: at(950),
        p99: at(990),
        p999: at(999),
        ..Spread::default()
    })
}

/// What was counted since the session `began`.
fn counts(now: &Totals, began: &Totals, streaming: bool) -> Vec<(Count, u64)> {
    let since = |of: fn(&Totals) -> u64| of(now).saturating_sub(of(began));
    let pace = now
        .run
        .pipelines
        .encode
        .output
        .pace
        .since(&began.run.pipelines.encode.output.pace);
    let mut counts = vec![
        (
            Count::FramesEncoded,
            since(|all| all.run.pipelines.encode.frames_encoded),
        ),
        (
            Count::FramesRepeated,
            since(|all| all.run.pipelines.pacing.repeats),
        ),
        (
            Count::FramesSuperseded,
            since(|all| {
                let pacing = &all.run.pipelines.pacing;
                pacing.frames_superseded + pacing.frames_late_same_slot
            }),
        ),
        (
            Count::FramesLate,
            since(|all| {
                let pacing = &all.run.pipelines.pacing;
                pacing
                    .frames_late
                    .saturating_sub(pacing.frames_late_same_slot)
            }),
        ),
        (
            Count::SlotsSkipped,
            since(|all| all.run.pipelines.pacing.slots_skipped),
        ),
        (
            Count::CompositionsFailed,
            since(|all| all.run.pipelines.capture_dropped),
        ),
        (
            Count::EncoderSkipped,
            since(|all| all.run.pipelines.encode.frames_skipped_busy),
        ),
        (
            Count::EncoderOverBudget,
            since(|all| all.run.pipelines.encode.frames_over_budget),
        ),
        (Count::Stutters, pace.longer_than(1500)),
        (Count::LongStutters, pace.longer_than(4000)),
        (
            Count::Keyframes,
            since(|all| all.run.pipelines.encode.output.keyframes),
        ),
        (
            Count::KeyframeBytes,
            since(|all| all.run.pipelines.encode.output.keyframe_bytes),
        ),
        (
            Count::VideoBytes,
            since(|all| all.run.pipelines.encode.output.bytes),
        ),
        (Count::AudioGapBlocks, since(|all| all.run.audio_gap_blocks)),
        (
            Count::AudioOverrunFrames,
            since(|all| all.run.audio_overrun_frames),
        ),
        (
            Count::AudioLateBlocks,
            since(|all| all.run.audio_late_blocks),
        ),
    ];
    if streaming {
        counts.extend([
            (
                Count::StreamFramesDropped,
                since(|all| all.run.stream_frames_dropped),
            ),
            (Count::StreamBytes, since(|all| all.run.bytes_sent)),
        ]);
    }
    if let (Some(now), Some(began)) = (now.page_faults, began.page_faults) {
        // The system counts them in 32 bits, and starts again.
        counts.push((Count::PageFaults, u64::from(now.wrapping_sub(began))));
    }
    counts
}

/// What a destination did between two looks.
impl Destination {
    fn at_zero(&self) -> Self {
        Self {
            so_far: StreamedTo {
                bytes: 0,
                frames: 0,
                frames_dropped: 0,
                congestions: 0,
                reconnects: 0,
                ..self.so_far
            },
            ..*self
        }
    }

    /// `None` when it was not used since `first`.
    fn told_since(&self, first: &Self) -> Option<StreamedTo> {
        let (now, before) = (&self.so_far, &first.so_far);
        let told = StreamedTo {
            bytes: now.bytes.saturating_sub(before.bytes),
            frames: now.frames.saturating_sub(before.frames),
            frames_dropped: now.frames_dropped.saturating_sub(before.frames_dropped),
            congestions: now.congestions.saturating_sub(before.congestions),
            reconnects: now.reconnects.saturating_sub(before.reconnects),
            ..*now
        };
        (told.bytes > 0 || told.failed || self.live).then_some(told)
    }
}

/// What is being measured, from one look to the next.
#[derive(Default)]
pub(super) struct Watch {
    session: Option<Session>,
}

impl Watch {
    /// Whether something is being measured.
    pub(super) fn measures(&self) -> bool {
        self.session.is_some()
    }

    /// The time until the next look.
    pub(super) fn period(&self) -> Option<Duration> {
        Some(self.session.as_ref()?.level.sample_period())
    }

    /// Look at the `activity` found at `now`; the report of a session that
    /// ended. A session that begins is measured at `level`.
    pub(super) fn look(
        &mut self,
        activity: &Activity,
        level: impl FnOnce() -> StatisticsLevel,
        readings: &mut dyn Readings,
        now: Instant,
    ) -> Option<PerformanceReport> {
        let running = match activity {
            Activity::Unknown => return None,
            Activity::Idle => None,
            Activity::Running(running) => Some(running),
        };
        let ended = match (&mut self.session, running) {
            (None, None) => return None,
            (None, Some(_)) => None,
            (Some(_), None) => Some(Ended::Stopped),
            (Some(session), Some(running)) if running.video != session.video => {
                Some(Ended::Changed)
            }
            (Some(session), Some(_)) if session.lasted >= LONGEST => Some(Ended::Split),
            (Some(session), Some(running)) => {
                session.look(running, readings, now);
                return None;
            }
        };
        let report = ended.and_then(|ended| self.session.take()?.end(ended, readings));
        match running {
            Some(running) => {
                self.session = Some(Session::new(level(), running, readings, now));
            }
            None => readings.rest(),
        }
        report
    }

    /// Open Record closes: the report of the session that ran until now.
    pub(super) fn close(&mut self, readings: &mut dyn Readings) -> Option<PerformanceReport> {
        self.session.take()?.end(Ended::Closed, readings)
    }
}
