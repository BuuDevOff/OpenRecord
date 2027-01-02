//! When each step of a start was reached, said once.
//!
//! Off unless the composition root [begins](begin) it, which it does when
//! `OPENRECORD_STARTUP_TRACE` is set: a [`mark`] then costs one atomic
//! load. Begun, each mark keeps a fixed name, the time and the thread, and
//! [`report`] gives the table once, when the window has drawn. The names
//! are fixed words of the code: never a path, a title or a device.
//!
//! The times are counted from the origin given to [`begin`]: the moment
//! the process was asked for, when whoever started it says so, else the
//! first mark.

use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The most marks one start keeps: a mark left in a loop by mistake does
/// not grow the list.
const MOST: usize = 256;

struct Mark {
    step: &'static str,
    at_us: u64,
    main: bool,
}

struct Trace {
    origin_us: Option<u64>,
    main: std::thread::ThreadId,
    marks: Mutex<Option<Vec<Mark>>>,
}

static TRACE: OnceLock<Trace> = OnceLock::new();

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_micros()).unwrap_or(u64::MAX)
        })
}

/// Start keeping the marks, on the thread that is the main one.
/// `origin_us` is when the process was asked for, in microseconds since
/// the Unix epoch; `None` counts from the first mark. Only the first call
/// counts.
pub fn begin(origin_us: Option<u64>) {
    let _ = TRACE.set(Trace {
        origin_us,
        main: std::thread::current().id(),
        marks: Mutex::new(Some(Vec::with_capacity(64))),
    });
    mark("trace begun");
}

/// Whether the marks are kept.
#[must_use]
pub fn is_on() -> bool {
    TRACE.get().is_some()
}

/// Note that `step` is reached now. Nothing without [`begin`], and nothing
/// after [`report`].
pub fn mark(step: &'static str) {
    let Some(trace) = TRACE.get() else {
        return;
    };
    let at_us = now_us();
    let main = std::thread::current().id() == trace.main;
    let mut marks = trace.marks.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(marks) = marks.as_mut() {
        if marks.len() < MOST {
            marks.push(Mark { step, at_us, main });
        }
    }
}

/// The table of the marks, the first time it is asked; `None` without
/// [`begin`] and every other time. Each line: milliseconds since the
/// origin, milliseconds since the mark before on the same kind of thread,
/// and the step; the steps of other threads than the main one are set in.
#[must_use]
pub fn report() -> Option<String> {
    let trace = TRACE.get()?;
    let marks = trace
        .marks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()?;
    Some(table(trace.origin_us, &marks))
}

fn table(origin_us: Option<u64>, marks: &[Mark]) -> String {
    let first = marks.iter().map(|mark| mark.at_us).min().unwrap_or(0);
    let origin = origin_us.filter(|origin| *origin <= first).unwrap_or(first);
    let since = if origin_us.is_some_and(|given| given == origin) {
        "since the process was asked for"
    } else {
        "since the first mark"
    };
    let mut out = format!("startup trace, ms {since}; steps of other threads set in\n");
    let (mut last_main, mut last_other) = (origin, origin);
    let ms = |us: u64| Duration::from_micros(us).as_secs_f64() * 1000.0;
    for mark in marks {
        let last = if mark.main {
            &mut last_main
        } else {
            &mut last_other
        };
        let _ = writeln!(
            out,
            "{:9.1} {:+8.1}  {}{}",
            ms(mark.at_us.saturating_sub(origin)),
            ms(mark.at_us.saturating_sub(*last)),
            if mark.main { "" } else { "    " },
            mark.step
        );
        *last = mark.at_us;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(step: &'static str, at_us: u64, main: bool) -> Mark {
        Mark { step, at_us, main }
    }

    #[test]
    fn the_table_counts_from_the_origin_and_from_the_mark_before() {
        let marks = [
            at("main", 1_010_000, true),
            at("settings read", 1_025_500, true),
            at("device made", 1_030_000, false),
            at("window", 1_100_000, true),
        ];
        let out = table(Some(1_000_000), &marks);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].contains("since the process was asked for"));
        assert_eq!(lines[1], "     10.0    +10.0  main");
        assert_eq!(lines[2], "     25.5    +15.5  settings read");
        // Another thread: set in, and counted from the origin, not from
        // the main thread's last step.
        assert_eq!(lines[3], "     30.0    +30.0      device made");
        assert_eq!(lines[4], "    100.0    +74.5  window");
    }

    #[test]
    fn an_origin_after_the_first_mark_is_not_believed() {
        let marks = [at("main", 500, true), at("window", 2_500, true)];
        let out = table(Some(1_000_000), &marks);
        assert!(out.lines().next().unwrap().contains("since the first mark"));
        assert!(out.contains("      2.0     +2.0  window"));
        assert!(table(None, &marks).contains("since the first mark"));
    }

    #[test]
    fn nothing_is_kept_or_said_without_a_beginning() {
        // No test of this binary begins the trace: the statics stay empty.
        mark("never kept");
        assert!(!is_on());
        assert_eq!(report(), None);
    }
}
