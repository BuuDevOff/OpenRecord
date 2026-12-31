//! Crash logs written by a panic hook, redacted and kept in a bounded
//! folder (ADR-0219).
//!
//! [`install_panic_hook`] adds a hook in front of the one already set:
//! when a thread panics, it writes one file,
//! `crash-<unix ms>-<pid>-<n>.log`,
//! into the [`CrashLogFolder`], then calls the previous hook (the default
//! one prints to the standard error, which a release build on Windows has
//! none of). The file holds the version, the operating system and
//! architecture, the thread's name, where the panic happened, its message,
//! the last lines of the log and a backtrace, all passed through a [`Redactor`] and cut to
//! [`MAX_REPORT_BYTES`]. The folder keeps the newest [`CrashLogFolder::keep`]
//! files: older ones are removed after each write and when the hook is
//! installed.
//!
//! A crash log stays on this computer until the user deletes it or a newer
//! one pushes it out. [`CrashLogFolder::since`] reads them back for the
//! reports the user allowed (ADR-0367); nothing here sends anything.

use std::backtrace::Backtrace;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::services::breadcrumbs::{self, Breadcrumb};

use crate::recent_log::RecentLog;
use crate::redact::Redactor;

/// Largest crash log, in bytes: a longer report is cut, on a character
/// boundary, and says so.
pub const MAX_REPORT_BYTES: usize = 64 * 1024;

/// Name of the folder for crash logs inside the per-user config directory.
pub const CRASH_LOG_DIR: &str = "crash-logs";

/// Start of every crash log's file name.
const PREFIX: &str = "crash-";
/// End of every crash log's file name.
const SUFFIX: &str = ".log";

/// What a panic says, before redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashReport {
    /// The panic's message, or a note when its payload is not text.
    pub message: String,
    /// `file:line:column` of the panic, when known.
    pub location: Option<String>,
    /// The panicking thread's name, when it has one.
    pub thread: Option<String>,
    /// The backtrace as the standard library prints it; empty when none
    /// was captured.
    pub backtrace: String,
    /// The last lines of the log, redacted as they were logged.
    pub log: String,
}

impl CrashReport {
    /// The report of the panic `info`, with a backtrace captured now, after
    /// the lines `recent` keeps.
    #[must_use]
    pub fn from_panic(info: &PanicHookInfo<'_>, recent: &RecentLog) -> Self {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(the panic's payload is not text)".to_owned());
        Self {
            message,
            location: info
                .location()
                .map(|at| format!("{}:{}:{}", at.file(), at.line(), at.column())),
            thread: std::thread::current().name().map(str::to_owned),
            backtrace: Backtrace::force_capture().to_string(),
            log: recent.text(),
        }
    }

    /// The text of the crash log: every field passed through `redactor`,
    /// cut to [`MAX_REPORT_BYTES`].
    #[must_use]
    pub fn render(&self, redactor: &Redactor, version: &str, unix_ms: u128) -> String {
        let mut text = String::new();
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "Open Record crash log");
        let _ = writeln!(text, "version: {}", redactor.redact(version));
        let _ = writeln!(
            text,
            "system: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(text, "time (unix ms): {unix_ms}");
        let _ = writeln!(text, "doing: {}", breadcrumbs::last());
        let step = u64::try_from(unix_ms)
            .ok()
            .and_then(breadcrumbs::seconds_before);
        if let Some(seconds) = step {
            let _ = writeln!(text, "{STEP_BEGAN}{seconds}");
        }
        let thread = self
            .thread
            .as_deref()
            .map_or_else(|| "(unnamed)".to_owned(), |name| redactor.redact(name));
        let _ = writeln!(text, "thread: {thread}");
        let location = self
            .location
            .as_deref()
            .map_or_else(|| "(unknown)".to_owned(), |at| redactor.redact(at));
        let _ = writeln!(text, "location: {location}");
        let _ = writeln!(text, "message: {}", redactor.redact(&self.message));
        if !self.log.is_empty() {
            let _ = writeln!(text, "log:\n{}", self.log.trim_end());
        }
        let _ = writeln!(text, "backtrace:");
        let _ = writeln!(text, "{}", redactor.redact(&self.backtrace));
        cut(text, MAX_REPORT_BYTES)
    }
}

/// `text` cut to at most `max` bytes on a character boundary, ending with
/// a note when it was cut.
fn cut(mut text: String, max: usize) -> String {
    const NOTE: &str = "\n(cut: the report was longer)\n";
    if text.len() <= max {
        return text;
    }
    let mut end = max.saturating_sub(NOTE.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str(NOTE);
    text
}

/// The start of the line that says how long before the end the step of
/// `doing:` began.
pub(crate) const STEP_BEGAN: &str = "step began (s before): ";

/// Who wrote a crash log (ADR-0470).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CrashKind {
    /// The panic hook.
    #[default]
    Panic,
    /// A handler of [`crate::native_crash`].
    Native,
    /// The start that found a run ended without closing
    /// ([`crate::last_runs`]).
    Unclosed,
}

/// What a crash log says, read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptCrash {
    /// When it was written, in milliseconds since the Unix epoch.
    pub unix_ms: u64,
    /// Who wrote it.
    pub kind: CrashKind,
    /// What the run was doing; `None` in the logs of older versions, or
    /// when the line is not made of a breadcrumb's words.
    pub doing: Option<Breadcrumb>,
    /// How many seconds before the end that step began; `None` when the
    /// log does not say.
    pub step_began_s: Option<u64>,
    /// The version of Open Record that crashed.
    pub version: String,
    /// `file:line:column` of the panic.
    pub location: String,
    /// The panic's message.
    pub message: String,
    /// The lines logged before it; empty in the logs of older versions.
    pub log: String,
    /// The backtrace.
    pub backtrace: String,
}

impl KeptCrash {
    /// Read what [`CrashReport::render`] wrote; `None` for another text.
    fn read(text: &str, unix_ms: u64) -> Option<Self> {
        let (_, text) = text.split_once("\nversion: ")?;
        let (version, text) = text.split_once('\n')?;
        let (head, text) = text.split_once("\nlocation: ")?;
        let line = |start: &str| head.lines().find_map(|line| line.strip_prefix(start));
        let kind = match line("kind: ") {
            Some(crate::native_crash::NATIVE_KIND) => CrashKind::Native,
            Some(crate::last_runs::UNCLOSED_KIND) => CrashKind::Unclosed,
            _ => CrashKind::Panic,
        };
        let (location, text) = text.split_once("\nmessage: ")?;
        let (said, backtrace) = text.split_once("\nbacktrace:\n")?;
        let (message, log) = said.split_once("\nlog:\n").unwrap_or((said, ""));
        Some(Self {
            unix_ms,
            kind,
            doing: line("doing: ").and_then(Breadcrumb::read),
            step_began_s: line(STEP_BEGAN).and_then(|seconds| seconds.parse().ok()),
            version: version.to_owned(),
            location: location.to_owned(),
            message: message.to_owned(),
            log: log.to_owned(),
            backtrace: backtrace.trim_end().to_owned(),
        })
    }
}

/// The folder crash logs go to, keeping at most [`Self::keep`] of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashLogFolder {
    dir: PathBuf,
    keep: usize,
}

impl CrashLogFolder {
    /// How many crash logs a folder keeps unless told otherwise.
    pub const DEFAULT_KEEP: usize = 10;

    /// The folder `dir`, keeping [`Self::DEFAULT_KEEP`] logs. It is
    /// created on the first write.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            keep: Self::DEFAULT_KEEP,
        }
    }

    /// This folder keeping the newest `keep` logs (one at least).
    #[must_use]
    pub fn with_keep(mut self, keep: usize) -> Self {
        self.keep = keep.max(1);
        self
    }

    /// The folder's path.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How many logs the folder keeps.
    #[must_use]
    pub fn keep(&self) -> usize {
        self.keep
    }

    /// The crash logs in the folder, oldest first. A missing folder holds
    /// none.
    pub fn logs(&self) -> io::Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut logs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .filter(|path| is_crash_log(path))
            .collect();
        // The zero-padded time first in the name sorts them by age.
        logs.sort();
        Ok(logs)
    }

    /// The crash logs written after `unix_ms`, oldest first. One that
    /// cannot be read is left out.
    #[must_use]
    pub fn since(&self, unix_ms: u64) -> Vec<KeptCrash> {
        let logs = self.logs().unwrap_or_default();
        logs.iter()
            .filter_map(|path| Some((path, stamp_of(path).filter(|stamp| *stamp > unix_ms)?)))
            .filter_map(|(path, stamp)| KeptCrash::read(&fs::read_to_string(path).ok()?, stamp))
            .collect()
    }

    /// The crash logs the process `pid` wrote from `unix_ms` on, oldest
    /// first: those of one run.
    #[must_use]
    pub fn of_process(&self, pid: u32, unix_ms: u64) -> Vec<PathBuf> {
        let mut logs = self.logs().unwrap_or_default();
        let marked = format!("-{pid}-");
        logs.retain(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            stamp_of(path).is_some_and(|stamp| stamp >= unix_ms)
                && name.is_some_and(|name| name[PREFIX.len() + 20..].starts_with(&marked))
        });
        logs
    }

    /// Write `text` as a new crash log stamped `unix_ms` and `pid`, then
    /// remove the oldest logs beyond [`Self::keep`]. An existing file is
    /// never overwritten: a second crash in the same millisecond gets the
    /// next number.
    pub fn write(&self, text: &str, unix_ms: u128, pid: u32) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let mut attempt = 0_u32;
        let (path, mut file) = loop {
            let name = format!("{PREFIX}{unix_ms:020}-{pid}-{attempt:02}{SUFFIX}");
            let path = self.dir.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => break (path, file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt < 64 => {
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        };
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        self.prune()?;
        Ok(path)
    }

    /// Remove the oldest crash logs beyond [`Self::keep`]; returns how
    /// many were removed. Files that are not crash logs are left alone.
    pub fn prune(&self) -> io::Result<usize> {
        let logs = self.logs()?;
        let excess = logs.len().saturating_sub(self.keep);
        let mut removed = 0;
        for old in &logs[..excess] {
            if fs::remove_file(old).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// The time in the name of a crash log [`CrashLogFolder::write`] made, in
/// milliseconds since the Unix epoch; `None` for any other name.
pub(crate) fn stamp_of(path: &Path) -> Option<u64> {
    let name = path.file_name()?.to_str()?;
    let fields = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let digits = |field: &str| !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit());
    let mut fields = fields.split('-');
    let (stamp, pid, attempt) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some() || stamp.len() != 20 || !digits(pid) || !digits(attempt) {
        return None;
    }
    stamp.parse().ok().filter(|_| digits(stamp))
}

/// Whether `path` is named like a crash log.
fn is_crash_log(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
}

/// Milliseconds since the Unix epoch, or 0 when the clock is before it.
fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

/// Put a hook in front of the current panic hook that writes a redacted
/// crash log of each panic into `folder`, with the last lines of `recent`,
/// then calls the previous hook.
/// Logs beyond the folder's bound are removed now. A crash log that
/// cannot be written is given up silently: the hook never panics.
pub fn install_panic_hook(
    folder: CrashLogFolder,
    redactor: Redactor,
    version: &'static str,
    recent: RecentLog,
) {
    let _ = folder.prune();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = CrashReport::from_panic(info, &recent);
        let stamp = unix_ms();
        let text = report.render(&redactor, version, stamp);
        let _ = folder.write(&text, stamp, std::process::id());
        previous(info);
    }));
}

#[cfg(test)]
mod tests;
