//! What a live test reads of the log: how many captures and how many
//! NVENC sessions were opened and closed, as the crates that own them
//! say. The tests that read them run alone (`--test-threads=1`).

use std::fmt::{Debug, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// The lines counted, and how often each was logged.
static LINES: [(&str, AtomicU64); 5] = [
    ("WGC capture started", AtomicU64::new(0)),
    ("WGC capture stopped", AtomicU64::new(0)),
    ("NVENC encoder opened", AtomicU64::new(0)),
    ("NVENC encoder closed", AtomicU64::new(0)),
    ("nvEncDestroyEncoder failed", AtomicU64::new(0)),
];

/// The lines counted at one moment, or between two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Counts {
    pub(super) captures_started: u64,
    pub(super) captures_stopped: u64,
    pub(super) encoders_opened: u64,
    pub(super) encoders_closed: u64,
    pub(super) encoders_not_closed: u64,
}

impl Counts {
    /// The counts since the process began.
    pub(super) fn now() -> Self {
        let [started, stopped, opened, closed, failed] = LINES
            .each_ref()
            .map(|(_, count)| count.load(Ordering::SeqCst));
        Self {
            captures_started: started,
            captures_stopped: stopped,
            encoders_opened: opened,
            encoders_closed: closed,
            encoders_not_closed: failed,
        }
    }

    /// What was logged since `self`.
    pub(super) fn so_far(&self) -> Self {
        let now = Self::now();
        Self {
            captures_started: now.captures_started - self.captures_started,
            captures_stopped: now.captures_stopped - self.captures_stopped,
            encoders_opened: now.encoders_opened - self.encoders_opened,
            encoders_closed: now.encoders_closed - self.encoders_closed,
            encoders_not_closed: now.encoders_not_closed - self.encoders_not_closed,
        }
    }
}

/// The layer that counts the lines.
pub(super) struct LogCounts;

/// The message of an event.
#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for LogCounts {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut message = Message::default();
        event.record(&mut message);
        if let Some((_, count)) = LINES.iter().find(|(line, _)| *line == message.0) {
            count.fetch_add(1, Ordering::SeqCst);
        }
    }
}
