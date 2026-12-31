//! The last lines of the log, in memory (ADR-0367): a crash log and an
//! error report say what came before.
//!
//! [`RecentLog`] is a writer for a subscriber's own layer, under
//! [`RedactedLog`](crate::RedactedLog) as every log of the app, and a
//! layer that tells of each error of the app's crates (ADR-0417) to
//! whoever [watches](RecentLog::watch). Nothing is sent here, and nothing
//! is written to the disk unless the run asked to
//! [keep the last lines there](RecentLog::keep_on_disk) (ADR-0470).

use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::io;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, Layer};

use crate::redact::Redactor;
use crate::run_file::TailFile;

/// The most kept, in bytes.
pub const MAX_RECENT_BYTES: usize = 24 * 1024;

/// How many faults wait to be read; those after are not told of.
const WAITING: usize = 16;

/// An error the app logged.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoggedFault {
    /// The module it was logged in.
    pub target: String,
    /// Its words, redacted, without its fields.
    pub message: String,
}

#[derive(Debug, Default)]
struct Lines {
    kept: VecDeque<String>,
    bytes: usize,
}

/// The last lines of the log. Clones share them.
#[derive(Debug, Clone, Default)]
pub struct RecentLog {
    lines: Arc<Mutex<Lines>>,
    watcher: Arc<Mutex<Option<SyncSender<LoggedFault>>>>,
    redactor: Arc<Redactor>,
    /// The same lines on the disk, for a run that ends without a word
    /// (ADR-0470).
    tail: Arc<Mutex<Option<TailFile>>>,
}

impl RecentLog {
    /// An empty log; the words of a [`LoggedFault`] go through `redactor`.
    #[must_use]
    pub fn new(redactor: Redactor) -> Self {
        Self {
            redactor: Arc::new(redactor),
            ..Self::default()
        }
    }

    /// The lines kept, oldest first. Empty when they are being written
    /// at this moment: a panic may come from there, and must not wait.
    #[must_use]
    pub fn text(&self) -> String {
        match self.lines.try_lock() {
            Ok(lines) => lines.kept.iter().map(String::as_str).collect(),
            Err(TryLockError::Poisoned(lines)) => {
                lines.into_inner().kept.iter().map(String::as_str).collect()
            }
            Err(TryLockError::WouldBlock) => String::new(),
        }
    }

    /// Hear of each error from now on. The last to ask is the
    /// only one told.
    #[must_use]
    pub fn watch(&self) -> Receiver<LoggedFault> {
        let (told, heard) = sync_channel(WAITING);
        *self.watcher.lock().unwrap_or_else(PoisonError::into_inner) = Some(told);
        heard
    }

    /// Write the lines kept so far to `tail`, and each line after them.
    pub fn keep_on_disk(&self, tail: TailFile) {
        let lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        for line in &lines.kept {
            tail.keep(line);
        }
        *self.tail.lock().unwrap_or_else(PoisonError::into_inner) = Some(tail);
    }

    fn keep(&self, line: &str) {
        let mut end = line.len().min(MAX_RECENT_BYTES);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        // Before the lines are held: a slow disk does not keep a crash
        // log or a report from reading them.
        if let Some(tail) = &*self.tail.lock().unwrap_or_else(PoisonError::into_inner) {
            tail.keep(&line[..end]);
        }
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.bytes += end;
        lines.kept.push_back(line[..end].to_owned());
        while lines.bytes > MAX_RECENT_BYTES {
            let Some(old) = lines.kept.pop_front() else {
                break;
            };
            lines.bytes -= old.len();
        }
    }
}

/// Keeps one line; the subscriber hands each over in a single write.
#[derive(Debug)]
pub struct RecentWriter(RecentLog);

impl io::Write for RecentWriter {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.0.keep(&String::from_utf8_lossy(line));
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RecentLog {
    type Writer = RecentWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RecentWriter(self.clone())
    }
}

/// The fields whose one word the code chose, kept by [`to_send`].
const CHOSEN_WORDS: [&str; 9] = [
    "backend",
    "codec",
    "container",
    "kind",
    "preset",
    "problem",
    "reason",
    "stage",
    "state",
];

/// The lines of `log` a report may carry (ADR-0377). A name the user typed
/// can stand unquoted in a field, inside the words of an error, where the
/// redaction cannot tell it. So a line keeps what the code wrote: its
/// words, its numbers and the [`CHOSEN_WORDS`]. The lines of other crates,
/// and what follows the first line of a longer value, are left out.
#[must_use]
pub fn to_send(log: &str, redactor: &Redactor) -> String {
    let mut kept = String::new();
    for line in log.lines() {
        // `<time>  WARN openrecord_x::y: <words> <name>=<value> …`
        let mut words = line.split_whitespace();
        let (Some(time), Some(level), Some(target)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        if !matches!(level, "INFO" | "WARN" | "ERROR")
            || !target.starts_with("openrecord")
            || !target.ends_with(':')
        {
            continue;
        }
        let mut said = format!("{time} {level} {target}");
        let mut fields = false;
        for word in words {
            let field = word.split_once('=').filter(|(name, _)| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
            fields |= field.is_some();
            let keep = match field {
                Some((name, value)) => {
                    value.parse::<f64>().is_ok_and(f64::is_finite)
                        || matches!(value, "true" | "false")
                        || (CHOSEN_WORDS.contains(&name)
                            && value.bytes().all(|b| b.is_ascii_alphanumeric()))
                }
                None => !fields,
            };
            if keep {
                said.push(' ');
                said.push_str(word);
            }
        }
        kept.push_str(&redactor.redact(&said));
        kept.push('\n');
    }
    kept
}

/// Reads the words of an event and leaves its fields.
#[derive(Default)]
struct Words(String);

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            // Writing to a `String` cannot fail.
            let _ = write!(self.0, "{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for RecentLog {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let from = event.metadata();
        // A warning is for the log: a full disk, a device unplugged, a
        // network gone. Only what Open Record itself got wrong is told.
        if *from.level() != Level::ERROR || !from.target().starts_with("openrecord") {
            return;
        }
        let watcher = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(watcher) = watcher else { return };
        let mut words = Words::default();
        event.record(&mut words);
        // Full, or nobody listens any more: the line is in the log.
        let _ = watcher.try_send(LoggedFault {
            target: from.target().to_owned(),
            message: self.redactor.redact(&words.0),
        });
    }
}

#[cfg(test)]
mod tests {
    use tracing::{error, info, warn};
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;
    use crate::RedactedLog;

    fn logged(recent: &RecentLog, log: impl FnOnce()) {
        let redactor = Redactor::from_identity([r"C:\Users\nadine".into()], ["NADINE-PC".into()]);
        let writer = RedactedLog::new(recent.clone(), redactor);
        let subscriber = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(writer),
            )
            .with(recent.clone());
        tracing::subscriber::with_default(subscriber, log);
    }

    #[test]
    fn the_last_lines_are_kept_redacted_and_the_oldest_go() {
        let recent = RecentLog::default();
        logged(&recent, || {
            info!("the first line");
            warn!(file = %r"C:\Users\nadine\Videos\match.mp4", "a path");
        });
        let text = recent.text();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(!text.contains("nadine"), "{text}");

        logged(&recent, || {
            for n in 0..2000 {
                info!(n, "one more");
            }
        });
        let text = recent.text();
        assert!(text.len() <= MAX_RECENT_BYTES);
        assert!(text.ends_with("n=1999\n"), "{text}");
        assert!(!text.contains("the first line"));
    }

    #[test]
    fn a_report_carries_no_word_the_code_did_not_write() {
        let recent = RecentLog::default();
        logged(&recent, || {
            let error = "The Ophelia canvas cannot stream: \"match.mp4\" is taken\nby Ophelia 7";
            warn!(code = 5, %error, live = true, kind = ?io::ErrorKind::NotFound, "no stream");
            warn!(title = %"Ophelia", kind = %"two Ophelia", "a name=x is a field");
            warn!(target: "wgpu", "Ophelia said a crate that is not ours");
        });
        assert!(
            recent.text().contains("Ophelia canvas"),
            "what is kept here"
        );
        let sent = to_send(&recent.text(), &Redactor::default());
        assert_eq!(sent.lines().count(), 2, "{sent}");
        for gone in ["Ophelia", "match", "wgpu"] {
            assert!(!sent.contains(gone), "{sent}");
        }
        assert!(sent.contains("no stream code=5"), "{sent}");
    }

    #[test]
    fn a_line_longer_than_the_whole_is_cut() {
        let recent = RecentLog::default();
        recent.keep(&"é".repeat(MAX_RECENT_BYTES));
        assert_eq!(recent.text().len(), MAX_RECENT_BYTES);
    }

    #[test]
    fn errors_of_the_app_are_told_by_their_words_alone() {
        let redactor = Redactor::from_identity([], ["NADINE-PC".into()]);
        let recent = RecentLog::new(redactor);
        logged(&recent, || error!("before anyone listens"));
        let heard = recent.watch();
        logged(&recent, || {
            info!("nothing wrong");
            warn!("the disk is almost full");
            error!(target: "wgpu", "not ours");
            error!(device = "Studio Mic", "a device of NADINE-PC went away");
        });
        let told: Vec<_> = heard.try_iter().collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].message, "a device of <redacted> went away");
        assert!(told[0].target.starts_with("openrecord_telemetry"));
        // More than wait are dropped, and nothing blocks.
        logged(&recent, || (0..100).for_each(|_| error!("again")));
        assert_eq!(heard.try_iter().count(), WAITING);
    }
}
