//! What the runs before this one left, made into crash logs (ADR-0470).
//!
//! [`keep`] reads the run files left behind ([`crate::run_file`]). A run
//! whose process wrote a crash log is known: its native crash log only
//! gets the last lines of its log, which the handler could not copy. A
//! run without any becomes a crash log of the kind [`UNCLOSED_KIND`]: the
//! run ended without closing, with how long it ran, what it was doing and
//! the last lines of its log. Both then leave with the other crash logs,
//! under the same consent (ADR-0367). The run files are removed: each run
//! is told of once.
//!
//! On Windows, [`SystemRecord::of_run`] reads what the system itself
//! wrote of that process in its Application log, and keeps three values.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use openrecord_application::services::breadcrumbs::Breadcrumb;

use crate::crash_log::{CrashLogFolder, MAX_REPORT_BYTES};
use crate::native_crash::{exception_name, NATIVE_KIND};
use crate::run_file::{LeftRun, RunFolder};

#[cfg(windows)]
#[allow(unsafe_code)]
mod event_log;

/// The line that says a crash log tells of a run that ended without
/// closing.
pub const UNCLOSED_KIND: &str = "unclosed";

/// What Windows recorded of a process that ended or hung: an
/// "Application Error" (event 1000) or an "Application Hang" (1002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemRecord {
    /// The exception's code; `None` for a hang.
    pub code: Option<u32>,
    /// The file name of the faulting module, without its folder; empty
    /// for a hang.
    pub module: String,
    /// The offset of the fault in that module.
    pub offset: u64,
}

impl SystemRecord {
    /// The record of the process of `run`, when this program has the
    /// same file name as then and the log can be read. `None` elsewhere
    /// than on Windows.
    #[must_use]
    pub fn of_run(run: &LeftRun) -> Option<Self> {
        #[cfg(windows)]
        {
            let exe = std::env::current_exe().ok()?;
            let name = exe.file_name()?.to_str()?;
            event_log::record_of(name, run.pid, run.started_ms)
        }
        #[cfg(not(windows))]
        {
            let _ = run;
            None
        }
    }

    /// Read one event of the Application log, as XML, if it is the
    /// record of the process `pid` of the program whose file is named
    /// `exe`. Nothing else of the event is kept.
    #[must_use]
    pub fn read(xml: &str, exe: &str, pid: u32) -> Option<Self> {
        let id = between(xml, "<EventID", "</EventID>")?;
        let id = id.rsplit('>').next()?.trim();
        let data = values(xml);
        // Recent versions of Windows name the values, not always with
        // the same names; all give them in this order.
        let value = |name: &str, at: usize| {
            data.iter()
                .find(|(named, _)| *named == Some(name))
                .or_else(|| data.get(at))
                .map(|(_, value)| *value)
        };
        let hex = |text: &str| u64::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok();
        let (app, record_pid) = match id {
            "1000" => (value("AppName", 0)?, value("ProcessId", 8)?),
            "1002" => (value("AppName", 0)?, value("ProcessId", 2)?),
            _ => return None,
        };
        if !app.eq_ignore_ascii_case(exe) || hex(record_pid)? != u64::from(pid) {
            return None;
        }
        if id == "1002" {
            return Some(Self {
                code: None,
                module: String::new(),
                offset: 0,
            });
        }
        let module = value("ModuleName", 3)?;
        let module = module.rsplit(['\\', '/']).next()?;
        Some(Self {
            code: Some(u32::try_from(hex(value("ExceptionCode", 6)?)?).ok()?),
            module: module
                .chars()
                .take(48)
                .map(|c| {
                    if c.is_ascii_alphanumeric() || " -_.+()".contains(c) {
                        c
                    } else {
                        '?'
                    }
                })
                .collect(),
            offset: hex(value("FaultOffset", 7)?)?,
        })
    }

    /// The fault's place, as the crash logs write one.
    fn place(&self) -> Option<String> {
        self.code
            .map(|_| format!("{}+{:#x}", self.module, self.offset))
    }
}

/// The text between the first `start` and the `end` after it.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(start)?;
    Some(rest.split_once(end)?.0)
}

/// Each `<Data>` of an event: its name, when it has one, and its value.
fn values(xml: &str) -> Vec<(Option<&str>, &str)> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some((_, after)) = rest.split_once("<Data") {
        let Some((tag, body)) = after.split_once('>') else {
            break;
        };
        rest = body;
        if tag.ends_with('/') {
            found.push((None, ""));
            continue;
        }
        let name = tag
            .split_once("Name=")
            .and_then(|(_, quoted)| quoted.get(1..)?.split(['\'', '"']).next());
        let value = body.split_once("</Data>").map_or("", |(value, _)| value);
        found.push((name, value));
    }
    found
}

/// The text of the crash log of `run`, which wrote none, found at
/// `now_ms`; `system` is what Windows recorded of it.
#[must_use]
pub fn unclosed_text(run: &LeftRun, system: Option<&SystemRecord>) -> String {
    let doing = doing_words(run.doing);
    let place = system.and_then(SystemRecord::place);
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "Open Record crash log");
    let _ = writeln!(text, "version: {}", run.version);
    let _ = writeln!(
        text,
        "system: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(text, "time (unix ms): {}", run.last_ms);
    let _ = writeln!(text, "kind: {UNCLOSED_KIND}");
    let _ = writeln!(text, "doing: {doing}");
    if let Some(began) = run.step_ms {
        let seconds = run.last_ms.saturating_sub(began) / 1000;
        let _ = writeln!(text, "{}{seconds}", crate::crash_log::STEP_BEGAN);
    }
    let _ = writeln!(text, "thread: (unknown)");
    let _ = writeln!(
        text,
        "location: {}",
        place.as_deref().unwrap_or("(unknown)")
    );
    let _ = write!(text, "message: the run ended without closing: {doing}");
    let _ = match system {
        Some(SystemRecord {
            code: Some(code), ..
        }) => writeln!(text, " ({})", exception_name(*code)),
        Some(_) => writeln!(text, " (not responding)"),
        None => writeln!(text),
    };
    let room = MAX_REPORT_BYTES.saturating_sub(text.len() + 512);
    let log = end_of(&run.log, room);
    if !log.trim().is_empty() {
        let _ = writeln!(text, "log:\n{}", log.trim_end());
    }
    let _ = writeln!(text, "backtrace:");
    let ran = run.last_ms.saturating_sub(run.started_ms) / 1000;
    let _ = writeln!(text, "last sign of life after {ran} s");
    match system {
        Some(SystemRecord {
            code: Some(code), ..
        }) => {
            let _ = writeln!(
                text,
                "Windows recorded: exception {code:#010x} ({}) in {}",
                exception_name(*code),
                place.unwrap_or_default()
            );
        }
        Some(_) => {
            let _ = writeln!(text, "Windows recorded: the application stopped responding");
        }
        None => {}
    }
    text
}

/// The end of `text` of at most `most` bytes, from the start of a line.
fn end_of(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut from = text.len() - most;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text[from..].split_once('\n').map_or("", |(_, rest)| rest)
}

/// Add the lines `log` to the native crash log at `path`, which has none.
fn add_log(path: &Path, log: &str) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let native = text.contains(&format!("\nkind: {NATIVE_KIND}\n"));
    if !native || text.contains("\nlog:\n") || log.trim().is_empty() {
        return;
    }
    let Some((head, frames)) = text.split_once("\nbacktrace:\n") else {
        return;
    };
    let room = MAX_REPORT_BYTES.saturating_sub(text.len() + 64);
    let log = end_of(log, room);
    let whole = format!("{head}\nlog:\n{}\nbacktrace:\n{frames}", log.trim_end());
    let _ = fs::write(path, whole);
}

/// Make crash logs in `crashes` of the runs left in `runs`, except the
/// run `own`; `system` is asked what the system recorded of a run that
/// wrote no crash log. Returns how many runs had ended without closing.
pub fn keep(
    runs: &RunFolder,
    crashes: &CrashLogFolder,
    own: Option<(u64, u32)>,
    now_ms: u64,
    system: &dyn Fn(&LeftRun) -> Option<SystemRecord>,
) -> usize {
    let mut unclosed = 0;
    for run in runs.left(own) {
        let logs = crashes.of_process(run.pid, run.started_ms);
        if logs.is_empty() {
            let text = unclosed_text(&run, system(&run).as_ref());
            if crashes.write(&text, u128::from(now_ms), run.pid).is_ok() {
                unclosed += 1;
            }
        } else {
            for log in &logs {
                add_log(log, &run.log);
            }
        }
        run.remove();
    }
    unclosed
}

/// The breadcrumb's words of a run, for a message.
fn doing_words(doing: Option<Breadcrumb>) -> String {
    doing.map_or_else(|| "(unknown)".to_owned(), |doing| doing.to_string())
}

#[cfg(test)]
mod tests;
