//! How often things are used (ADR-0369), seen from the thread that looks
//! at what is recorded and streamed: a recording that starts and stops
//! between two looks is not counted.

use std::time::{Duration, Instant, SystemTime};

use openrecord_application::ports::usage_reports::{UsageReport, Used};
use openrecord_telemetry::UsageLog;

use super::{random_id, Activity, Readings};

/// The time between two writes of the totals.
const KEPT_EVERY: Duration = Duration::from_mins(5);

/// What was seen of one recording or stream already.
#[derive(Debug, Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)] // each is counted once by itself
struct Seen {
    recording: bool,
    streaming: bool,
    several_destinations: bool,
    several_videos: bool,
    delayed: bool,
}

/// The usage being added up.
pub(super) struct Usage {
    log: UsageLog,
    seen: Seen,
    clips: u64,
    /// Time not added yet, as only whole seconds are: open, recording and
    /// streaming.
    over: [Duration; 3],
    last: Instant,
    kept: Instant,
}

impl Usage {
    pub(super) fn new(log: UsageLog, clips: u64, now: Instant) -> Self {
        Self {
            log,
            seen: Seen::default(),
            clips,
            over: [Duration::ZERO; 3],
            last: now,
            kept: now,
        }
    }

    /// Add what the look at `now` found; the report, when there is something
    /// to tell and `room` for it: until then it is added to the totals.
    pub(super) fn look(
        &mut self,
        activity: &Activity,
        readings: &mut dyn Readings,
        now: Instant,
        room: impl FnOnce() -> bool,
    ) -> Option<UsageReport> {
        let since = now.saturating_duration_since(self.last);
        self.last = now;
        let before = self.seen;
        match activity {
            Activity::Unknown => {}
            Activity::Idle => self.seen = Seen::default(),
            Activity::Running(running) => {
                let several = running.streaming
                    && (before.several_destinations || live_destinations(readings) > 1);
                self.seen = Seen {
                    recording: running.recording,
                    streaming: running.streaming,
                    several_destinations: several,
                    several_videos: before.several_videos || running.encodes > 1,
                    delayed: running.streaming
                        && (before.delayed
                            || readings.features().delay.is_some_and(|by| !by.is_zero())),
                };
            }
        }
        let changed = [
            (Used::Recordings, before.recording, self.seen.recording),
            (Used::Streams, before.streaming, self.seen.streaming),
            (
                Used::Multistreams,
                before.several_destinations,
                self.seen.several_destinations,
            ),
            (
                Used::MultiEncodes,
                before.several_videos,
                self.seen.several_videos,
            ),
            (Used::DelayedStreams, before.delayed, self.seen.delayed),
        ];
        let mut begun = 0;
        for (used, before, now) in changed {
            let one = u64::from(now && !before);
            self.log.add(used, one);
            begun += one;
        }
        let clips = readings.clips();
        let more = clips.saturating_sub(self.clips);
        self.log.add(Used::Clips, more);
        self.clips = clips;
        self.add_time(since);
        if begun + more > 0 || now.saturating_duration_since(self.kept) >= KEPT_EVERY {
            self.log.keep();
            self.kept = now;
        }
        let today = SystemTime::now();
        if !self.log.is_due(today) || !room() {
            return None;
        }
        let (days, totals) = self.log.told(today)?;
        let (language, dark) = readings.look_chosen();
        Some(UsageReport {
            id: random_id(),
            days,
            totals,
            language,
            dark,
        })
    }

    /// The run ends normally at `now`.
    pub(super) fn end(mut self, now: Instant) {
        self.add_time(now.saturating_duration_since(self.last));
        self.log.end();
    }

    /// Add `since` to what goes on, unless the computer slept meanwhile.
    fn add_time(&mut self, since: Duration) {
        if since > Duration::from_secs(60) {
            return;
        }
        let on = [true, self.seen.recording, self.seen.streaming];
        let used = [
            Used::OpenSeconds,
            Used::RecordingSeconds,
            Used::StreamingSeconds,
        ];
        for ((over, used), on) in self.over.iter_mut().zip(used).zip(on) {
            if on {
                *over += since;
                self.log.add(used, over.as_secs());
                *over = Duration::from_nanos(u64::from(over.subsec_nanos()));
            }
        }
    }
}

fn live_destinations(readings: &mut dyn Readings) -> usize {
    let all = readings.destinations();
    all.iter().filter(|destination| destination.live).count()
}
