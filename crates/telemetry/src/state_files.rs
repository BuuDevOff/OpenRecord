//! The start history of safe mode and the telemetry consent, one small
//! text file each in the per-user config directory (ADR-0219).
//!
//! - [`FileStartHistory`]: `start-history.txt`, one line
//!   `unfinished-starts <n>`. A missing file is a count of zero; a file
//!   that does not read as that line is an error, which safe mode treats
//!   as zero.
//! - [`FileTelemetryConsent`]: `telemetry-consent.txt`, `reports` or
//!   `off`. A missing file, or one that says anything else, is off. So is
//!   `on`, the answer to an older question: no report existed then, and
//!   the user is to say yes to what is sent now (ADR-0367).
//!   The same type keeps the consent to performance statistics
//!   (ADR-0368), a question of its own, in `performance-consent.txt`:
//!   `statistics-2` or `off`; `statistics` was the yes to a shorter list
//!   (ADR-0369). And the one to usage statistics, in `usage-consent.txt`:
//!   `usage-2` or `off`; `usage` was the yes to one report a week
//!   (ADR-0381).
//! - [`FileStatisticsLevel`]: `statistics-level.txt`, `standard`,
//!   `advanced`, or `diagnostic` and when it ends.
//! - [`FileReportMark`]: `reports-sent.txt`, the time of the last crash
//!   that was sent, or of the consent.
//!
//! A file is replaced, never rewritten in place: the new text goes to a
//! temporary file next to it, which is renamed over it, so a crash leaves
//! the old text or the new one.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::performance_reports::StatisticsLevel;
use openrecord_application::ports::start_history::{StartHistory, StartRecord};
use openrecord_application::ports::telemetry_consent::{TelemetryConsent, TelemetryConsentStore};
use tracing::warn;

/// Name of the start history inside the per-user config directory.
pub const START_HISTORY_FILE: &str = "start-history.txt";

/// Name of the telemetry consent inside the per-user config directory.
pub const TELEMETRY_CONSENT_FILE: &str = "telemetry-consent.txt";

/// Name of the performance statistics' consent inside the per-user config
/// directory.
pub const PERFORMANCE_CONSENT_FILE: &str = "performance-consent.txt";

/// Name of the usage statistics' consent inside the per-user config
/// directory.
pub const USAGE_CONSENT_FILE: &str = "usage-consent.txt";

/// Name of the statistics' level inside the per-user config directory.
pub const STATISTICS_LEVEL_FILE: &str = "statistics-level.txt";

/// How long the diagnostic level lasts.
pub const DIAGNOSTIC_TIME: Duration = Duration::from_hours(24);

/// Name of the reports' mark inside the per-user config directory.
pub const REPORTS_SENT_FILE: &str = "reports-sent.txt";

/// Start of the start history's one line.
const UNFINISHED: &str = "unfinished-starts ";

/// The text of `path`, `None` when the file does not exist.
pub(crate) fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replace `path` with `text` through a temporary file next to it,
/// creating the directory if needed.
pub(crate) fn replace(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".tmp-{}", std::process::id()));
    let temp = PathBuf::from(temp);
    let written = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

pub(crate) fn adapter_error(what: &str, error: &io::Error) -> ApplicationError {
    ApplicationError::Adapter(format!("{what}: {error}"))
}

/// The start history in a file of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStartHistory {
    path: PathBuf,
}

impl FileStartHistory {
    /// The history in `path` (usually [`START_HISTORY_FILE`] in the
    /// config directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl StartHistory for FileStartHistory {
    fn load(&self) -> Result<StartRecord, ApplicationError> {
        let text = read(&self.path)
            .map_err(|error| adapter_error("the start history could not be read", &error))?;
        let Some(text) = text else {
            return Ok(StartRecord::default());
        };
        text.trim()
            .strip_prefix(UNFINISHED)
            .and_then(|count| count.parse().ok())
            .map(|unfinished_starts| StartRecord { unfinished_starts })
            .ok_or_else(|| ApplicationError::Adapter("the start history is not readable".into()))
    }

    fn save(&self, record: StartRecord) -> Result<(), ApplicationError> {
        replace(
            &self.path,
            &format!("{UNFINISHED}{}\n", record.unfinished_starts),
        )
        .map_err(|error| adapter_error("the start history could not be written", &error))
    }
}

/// A telemetry consent in a file of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTelemetryConsent {
    path: PathBuf,
    /// What the file says for a yes: a yes to one question is never read
    /// as a yes to the other.
    yes: &'static str,
}

impl FileTelemetryConsent {
    /// The consent in `path` (usually [`TELEMETRY_CONSENT_FILE`] in the
    /// config directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            yes: "reports",
        }
    }

    /// The consent to performance statistics in `path` (usually
    /// [`PERFORMANCE_CONSENT_FILE`]). Nothing is read or written yet.
    #[must_use]
    pub fn for_statistics(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            yes: "statistics-2",
        }
    }

    /// The consent to usage statistics in `path` (usually
    /// [`USAGE_CONSENT_FILE`]). Nothing is read or written yet.
    #[must_use]
    pub fn for_usage(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            yes: "usage-2",
        }
    }
}

impl TelemetryConsentStore for FileTelemetryConsent {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        let text = read(&self.path)
            .map_err(|error| adapter_error("the telemetry consent could not be read", &error))?;
        Ok(match text.as_deref().map(str::trim) {
            Some(said) if said == self.yes => TelemetryConsent::On,
            // Never asked, or asked about something shorter (ADR-0367).
            None | Some("off" | "on" | "statistics" | "usage") => TelemetryConsent::Off,
            Some(_) => {
                warn!("the telemetry consent is not readable; telemetry stays off");
                TelemetryConsent::Off
            }
        })
    }

    fn answered(&self) -> bool {
        // One that cannot be read cannot be replaced either: stay off, and
        // do not ask at every start.
        read(&self.path).map_or(true, |text| {
            text.is_some_and(|said| [self.yes, "off"].contains(&said.trim()))
        })
    }

    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError> {
        let text = match consent {
            TelemetryConsent::On => self.yes,
            TelemetryConsent::Off => "off",
        };
        replace(&self.path, &format!("{text}\n"))
            .map_err(|error| adapter_error("the telemetry consent could not be written", &error))
    }
}

/// The level of the performance statistics (ADR-0369), in a file of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatisticsLevel {
    path: PathBuf,
}

impl FileStatisticsLevel {
    /// The level in `path` (usually [`STATISTICS_LEVEL_FILE`] in the config
    /// directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The level at `now`: the standard one when none was kept, when the
    /// file does not read, and once the diagnostic one ended.
    #[must_use]
    pub fn load(&self, now: SystemTime) -> StatisticsLevel {
        let kept = read(&self.path).ok().flatten().unwrap_or_default();
        let mut words = kept.split_whitespace();
        match words.next() {
            Some("advanced") => StatisticsLevel::Advanced,
            Some("diagnostic") => {
                let left = words
                    .next()
                    .and_then(|end| end.parse().ok())
                    .map(|end| UNIX_EPOCH + Duration::from_secs(end))
                    .and_then(|end| end.duration_since(now).ok());
                // An end further than it can be is a clock set back.
                if left.is_some_and(|left| !left.is_zero() && left <= DIAGNOSTIC_TIME) {
                    StatisticsLevel::Diagnostic
                } else {
                    StatisticsLevel::Standard
                }
            }
            _ => StatisticsLevel::Standard,
        }
    }

    /// Keep `level`, chosen at `now`.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn save(&self, level: StatisticsLevel, now: SystemTime) -> Result<(), ApplicationError> {
        let text = match level {
            StatisticsLevel::Standard => "standard\n".to_owned(),
            StatisticsLevel::Advanced => "advanced\n".to_owned(),
            StatisticsLevel::Diagnostic => {
                let end = now.duration_since(UNIX_EPOCH).unwrap_or_default() + DIAGNOSTIC_TIME;
                format!("diagnostic {}\n", end.as_secs())
            }
        };
        replace(&self.path, &text)
            .map_err(|error| adapter_error("the statistics' level could not be written", &error))
    }
}

/// Up to when the crash logs were dealt with, in a file of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReportMark {
    path: PathBuf,
}

impl FileReportMark {
    /// The mark in `path` (usually [`REPORTS_SENT_FILE`] in the config
    /// directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The mark, in milliseconds since the Unix epoch; `None` when there
    /// is none that reads.
    #[must_use]
    pub fn load(&self) -> Option<u64> {
        read(&self.path).ok()??.trim().parse().ok()
    }

    /// Keep `unix_ms`.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn save(&self, unix_ms: u64) -> Result<(), ApplicationError> {
        replace(&self.path, &format!("{unix_ms}\n"))
            .map_err(|error| adapter_error("the reports' mark could not be written", &error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory under the system's temporary directory, removed
    /// when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-telemetry-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_level_is_kept_and_the_diagnostic_one_ends_by_itself() {
        let dir = TempDir::new("statistics-level");
        let level = FileStatisticsLevel::new(dir.0.join(STATISTICS_LEVEL_FILE));
        let now = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        assert_eq!(level.load(now), StatisticsLevel::Standard);
        for kept in StatisticsLevel::ALL {
            level.save(kept, now).unwrap();
            assert_eq!(level.load(now), kept);
        }
        let hour = Duration::from_hours(1);
        assert_eq!(level.load(now + hour * 23), StatisticsLevel::Diagnostic);
        assert_eq!(level.load(now + hour * 24), StatisticsLevel::Standard);
        assert_eq!(level.load(now - hour), StatisticsLevel::Standard);
    }

    #[test]
    fn a_yes_to_the_shorter_list_is_no_yes_to_this_one() {
        let dir = TempDir::new("statistics-words");
        fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join(PERFORMANCE_CONSENT_FILE);
        fs::write(&path, "statistics\n").unwrap();
        let kept = FileTelemetryConsent::for_statistics(&path);
        assert_eq!(kept.consent().unwrap(), TelemetryConsent::Off);
        assert!(!kept.answered(), "asked again");
        kept.save_consent(TelemetryConsent::Off).unwrap();
        assert!(kept.answered());
        assert_eq!(kept.consent().unwrap(), TelemetryConsent::Off);
        kept.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(kept.consent().unwrap(), TelemetryConsent::On);
        let usage = FileTelemetryConsent::for_usage(&path);
        assert_eq!(usage.consent().unwrap(), TelemetryConsent::Off);
        // The yes to one report a week is no yes to one as things happen.
        fs::write(&path, "usage\n").unwrap();
        assert_eq!(usage.consent().unwrap(), TelemetryConsent::Off);
        assert!(!usage.answered(), "asked again");
        usage.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(usage.consent().unwrap(), TelemetryConsent::On);
    }

    #[test]
    fn the_start_history_survives_a_new_adapter_and_starts_at_zero() {
        let dir = TempDir::new("start-history");
        let path = dir.0.join("nested").join(START_HISTORY_FILE);
        let history = FileStartHistory::new(&path);
        assert_eq!(history.load().unwrap(), StartRecord::default());

        history
            .save(StartRecord {
                unfinished_starts: 3,
            })
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "unfinished-starts 3\n");
        assert_eq!(
            FileStartHistory::new(&path).load().unwrap(),
            StartRecord {
                unfinished_starts: 3
            }
        );
        // Only the file is left: no temporary file.
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn an_unreadable_start_history_is_an_error() {
        let dir = TempDir::new("start-history-bad");
        let path = dir.0.join(START_HISTORY_FILE);
        fs::write(&path, "unfinished-starts many\n").unwrap();
        assert!(FileStartHistory::new(&path).load().is_err());
    }

    #[test]
    fn a_yes_to_the_reports_is_not_a_yes_to_the_statistics() {
        let dir = TempDir::new("statistics");
        let path = dir.0.join(PERFORMANCE_CONSENT_FILE);
        let statistics = FileTelemetryConsent::for_statistics(&path);
        assert_eq!(statistics.consent().unwrap(), TelemetryConsent::Off);
        fs::write(&path, "reports\n").unwrap();
        assert_eq!(statistics.consent().unwrap(), TelemetryConsent::Off);
        statistics.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "statistics-2\n");
        assert_eq!(statistics.consent().unwrap(), TelemetryConsent::On);
        let reports = FileTelemetryConsent::new(&path);
        assert_eq!(reports.consent().unwrap(), TelemetryConsent::Off);
    }

    #[test]
    fn nothing_is_sent_without_a_kept_yes() {
        let dir = TempDir::new("consent");
        let path = dir.0.join(TELEMETRY_CONSENT_FILE);
        let store = FileTelemetryConsent::new(&path);
        assert_eq!(store.consent().unwrap(), TelemetryConsent::Off);
        assert!(!store.answered());
        store.save_consent(TelemetryConsent::Off).unwrap();
        assert_eq!(store.consent().unwrap(), TelemetryConsent::Off);
        assert!(store.answered());
        store.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "reports\n");
        assert_eq!(store.consent().unwrap(), TelemetryConsent::On);
        assert!(store.answered());
        // An older yes, to a shorter list, and what no version wrote.
        for kept in ["on\n", "no thank you"] {
            fs::write(&path, kept).unwrap();
            assert_eq!(store.consent().unwrap(), TelemetryConsent::Off);
            assert!(!store.answered());
        }
    }

    #[test]
    fn the_mark_of_the_reports_is_kept_and_a_bad_one_is_none() {
        let dir = TempDir::new("mark");
        let path = dir.0.join(REPORTS_SENT_FILE);
        let mark = FileReportMark::new(&path);
        assert_eq!(mark.load(), None);
        mark.save(42).unwrap();
        assert_eq!(FileReportMark::new(&path).load(), Some(42));
        fs::write(&path, "yesterday").unwrap();
        assert_eq!(mark.load(), None);
    }
}
