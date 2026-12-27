//! The usage statistics being added up (ADR-0369), in one text file of the
//! per-user config directory. It exists only while they are on.
//!
//! The file holds a line for each total, when they began, the version that
//! wrote it, and whether that run ended: a run that finds the line
//! `running` follows one that crashed, was ended by force or lost its
//! power.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::usage_reports::{UsageTotals, Used};
use tracing::debug;

use crate::state_files::{read, replace};

/// Name of the file inside the per-user config directory.
pub const USAGE_FILE: &str = "usage-statistics.txt";

/// The least time between two tellings: what happens meanwhile goes together.
pub const USAGE_TIME: Duration = Duration::from_mins(1);
/// How much time open is told by itself, with nothing else to tell.
const OPEN_TOLD: u64 = 60 * 60;

const DAY: u64 = 24 * 60 * 60;
/// What the server takes as the most days.
const MOST_DAYS: u64 = 366;

/// The totals, and the file they are kept in.
#[derive(Debug)]
pub struct UsageLog {
    path: PathBuf,
    version: String,
    since: SystemTime,
    totals: UsageTotals,
}

impl UsageLog {
    /// The totals kept in `path` (usually [`USAGE_FILE`] in the config
    /// directory), with this run of `version` counted at `now`, as the
    /// `first` one on this computer or not. The run counts as unfinished
    /// until [`Self::end`].
    #[must_use]
    pub fn begin(path: impl Into<PathBuf>, version: &str, first: bool, now: SystemTime) -> Self {
        let mut log = Self {
            path: path.into(),
            version: version.to_owned(),
            since: now,
            totals: UsageTotals::default(),
        };
        let text = read(&log.path).ok().flatten().unwrap_or_default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once(' ') else {
                continue;
            };
            let number = value.parse().ok();
            match (name, number) {
                ("since", Some(seconds)) => {
                    let since = UNIX_EPOCH + Duration::from_secs(seconds);
                    // A clock set back would add up for years.
                    log.since = since.min(now);
                }
                ("version", _) if value != version => log.totals.add(Used::Updates, 1),
                ("running", _) if value == "yes" => log.totals.add(Used::UnexpectedEnds, 1),
                (_, Some(count)) => {
                    if let Some(used) = Used::ALL.into_iter().find(|used| used.name() == name) {
                        log.totals.add(used, count);
                    }
                }
                _ => {}
            }
        }
        log.totals.add(Used::Starts, 1);
        log.totals.add(Used::FirstStarts, u64::from(first));
        log.save(true);
        log
    }

    /// Add `more` to `used`. Written with the next [`Self::keep`].
    pub const fn add(&mut self, used: Used, more: u64) {
        self.totals.add(used, more);
    }

    /// Whether there is something to tell at `now`: something was done, or
    /// an hour went by, and the last telling is [`USAGE_TIME`] old.
    #[must_use]
    pub fn is_due(&self, now: SystemTime) -> bool {
        let done = Used::ALL
            .into_iter()
            .any(|used| !used.is_time() && self.totals.get(used) > 0);
        (done || self.totals.get(Used::OpenSeconds) >= OPEN_TOLD) && self.covered(now) >= USAGE_TIME
    }

    /// The totals and the days they cover, when [`Self::is_due`] at `now`;
    /// they start again at zero. Whole minutes are told: the seconds over
    /// stay for the next time.
    pub fn told(&mut self, now: SystemTime) -> Option<(u32, UsageTotals)> {
        if !self.is_due(now) {
            return None;
        }
        let days = self
            .covered(now)
            .as_secs()
            .div_ceil(DAY)
            .clamp(1, MOST_DAYS);
        self.since = now;
        let totals = std::mem::take(&mut self.totals);
        for used in Used::ALL.into_iter().filter(|used| used.is_time()) {
            self.totals.add(used, totals.get(used) % 60);
        }
        self.save(true);
        Some((u32::try_from(days).unwrap_or(1), totals))
    }

    fn covered(&self, now: SystemTime) -> Duration {
        now.duration_since(self.since).unwrap_or_default()
    }

    /// Write the totals down.
    pub fn keep(&self) {
        self.save(true);
    }

    /// The run ends normally.
    pub fn end(&self) {
        self.save(false);
    }

    /// Forget everything: the user said no.
    pub fn forget(path: &std::path::Path) {
        let _ = fs::remove_file(path);
    }

    fn save(&self, running: bool) {
        use std::fmt::Write as _;

        let since = self.since.duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut text = format!(
            "since {}\nversion {}\nrunning {}\n",
            since.as_secs(),
            self.version,
            if running { "yes" } else { "no" }
        );
        for used in Used::ALL {
            let _ = writeln!(text, "{} {}", used.name(), self.totals.get(used));
        }
        if let Err(error) = replace(&self.path, &text) {
            debug!(%error, "the usage statistics could not be written");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "openrecord-usage-{name}-{}.txt",
                std::process::id()
            ));
            let _ = fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn at(days: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(2_000_000_000 + days * DAY)
    }

    #[test]
    fn runs_add_up_and_a_run_that_did_not_end_is_seen() {
        let file = TempFile::new("runs");
        let mut first = UsageLog::begin(&file.0, "1.0.0", true, at(0));
        first.add(Used::Recordings, 2);
        first.end();
        let second = UsageLog::begin(&file.0, "1.0.0", false, at(1));
        assert_eq!(second.totals.get(Used::UnexpectedEnds), 0);
        // It crashes: nothing marks its end.
        drop(second);
        let mut third = UsageLog::begin(&file.0, "1.1.0", false, at(2));
        let (days, totals) = third.told(at(9)).unwrap();
        assert_eq!(days, 9);
        for (used, count) in [
            (Used::Starts, 3),
            (Used::FirstStarts, 1),
            (Used::Updates, 1),
            (Used::UnexpectedEnds, 1),
            (Used::Recordings, 2),
        ] {
            assert_eq!(totals.get(used), count, "{}", used.name());
        }
        assert_eq!(third.totals, UsageTotals::default());
        // The next thing done waits a minute; time alone waits an hour, and
        // the seconds over a minute are kept.
        let after = |seconds| at(9) + Duration::from_secs(seconds);
        assert_eq!(third.told(after(90)), None, "nothing was done");
        third.add(Used::Recordings, 1);
        third.add(Used::OpenSeconds, 90);
        assert_eq!(third.told(after(59)), None, "too soon");
        let (days, totals) = third.told(after(60)).unwrap();
        assert_eq!((days, totals.get(Used::Recordings)), (1, 1));
        assert_eq!(third.totals.get(Used::OpenSeconds), 30);
        assert_eq!(third.told(after(3600)), None);
        third.add(Used::OpenSeconds, OPEN_TOLD);
        assert!(third.told(after(3700)).is_some());
        third.end();
        let fourth = UsageLog::begin(&file.0, "1.1.0", false, at(10));
        assert_eq!(fourth.totals.get(Used::Starts), 1);
        assert_eq!(fourth.totals.get(Used::UnexpectedEnds), 0);
    }

    #[test]
    fn a_damaged_file_and_a_clock_set_back_start_again() {
        let file = TempFile::new("damaged");
        fs::write(&file.0, "since 9999999999\nstarts x\n\u{0}\nother 4\n").unwrap();
        let mut log = UsageLog::begin(&file.0, "1.0.0", false, at(0));
        assert_eq!(log.totals.get(Used::Starts), 1);
        assert!(log.told(at(7)).is_some());
    }
}
