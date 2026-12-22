//! The last stop of every log line: what looks like a secret, a path or a
//! personal value is taken out of it before it is written (`TASK.md` 13.5,
//! `docs/security/threat-model.md` 5.11).
//!
//! Code that logs must not log a secret in the first place; this is the
//! net under it. [`RedactedLog`] goes between the subscriber and the
//! writer (`with_writer`), so it sees whole formatted events, of every
//! crate, whatever field a value came in. It applies the rules of
//! [`Redactor::redact_log_line`]: those of a crash log, but the inside of
//! a quoted string is read rather than removed, because the subscriber
//! quotes every text field.
//!
//! Control characters are written as escapes, the line breaks inside an
//! event included, so that text from a server can neither drive the
//! terminal nor start a line of its own. Only colour codes pass, as the
//! subscriber writes them.

use std::io::{self, Write};
use std::sync::Arc;

use tracing_subscriber::fmt::MakeWriter;

use crate::redact::Redactor;

/// Wraps the writer a subscriber logs to; see the module documentation.
#[derive(Debug, Clone)]
pub struct RedactedLog<M> {
    writer: M,
    redactor: Arc<Redactor>,
}

impl<M> RedactedLog<M> {
    /// Log through `writer`, redacted by `redactor`.
    #[must_use]
    pub fn new(writer: M, redactor: Redactor) -> Self {
        Self {
            writer,
            redactor: Arc::new(redactor),
        }
    }
}

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for RedactedLog<M> {
    type Writer = RedactedWriter<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactedWriter {
            writer: self.writer.make_writer(),
            redactor: Arc::clone(&self.redactor),
        }
    }
}

/// Writes one event. The subscriber hands each over in a single write.
#[derive(Debug)]
pub struct RedactedWriter<W> {
    writer: W,
    redactor: Arc<Redactor>,
}

impl<W: Write> Write for RedactedWriter<W> {
    fn write(&mut self, event: &[u8]) -> io::Result<usize> {
        // Redacted first: the backslash of an escape would look like a path.
        let line = self
            .redactor
            .redact_log_line(&String::from_utf8_lossy(event));
        let line = without_controls(&line);
        self.writer.write_all(line.as_bytes())?;
        Ok(event.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

/// `event` with its control characters escaped, but for tabs, colour codes
/// (`ESC [ … m`) and the line break that ends it.
fn without_controls(event: &str) -> String {
    let (body, end) = event
        .strip_suffix('\n')
        .map_or((event, ""), |body| (body, "\n"));
    let mut out = String::with_capacity(event.len());
    let mut rest = body;
    while let Some(at) = rest.find(|c: char| c.is_control() && c != '\t') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let colour = rest.strip_prefix("\x1b[").and_then(|code| {
            let digits = code.find(|c: char| !(c.is_ascii_digit() || c == ';'))?;
            code[digits..].starts_with('m').then_some(digits + 3)
        });
        let taken = if let Some(length) = colour {
            out.push_str(&rest[..length]);
            length
        } else {
            let control = rest.chars().next().unwrap_or_default();
            out.extend(control.escape_default());
            control.len_utf8()
        };
        rest = &rest[taken..];
    }
    out.push_str(rest);
    out.push_str(end);
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tracing::{info, warn};

    use super::*;

    /// Not the shape of any real service's key, so that the secret scan
    /// does not take this file for a leak.
    const KEY: &str = "abcd1234efgh5678ijkl9012";

    /// What was written, shared with the subscriber.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// What `log` logs, through the redaction, in colour or not.
    fn logged(ansi: bool, log: impl FnOnce()) -> String {
        let out = Shared::default();
        let writer = out.clone();
        let redactor = Redactor::from_identity([r"C:\Users\nadine".into()], ["NADINE-PC".into()]);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(ansi)
            .with_writer(RedactedLog::new(move || writer.clone(), redactor))
            .finish();
        tracing::subscriber::with_default(subscriber, log);
        let bytes = out.0.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn a_secret_never_reaches_the_log_whatever_it_came_in() {
        for ansi in [false, true] {
            let text = logged(ansi, || {
                let url = format!("rtmp://live.example/app/{KEY}");
                warn!(%url, "a server");
                warn!(url = url.as_str(), "a quoted server");
                warn!(stream_key = "short", "a named secret");
                warn!(token = %"hunter2", "another");
                warn!("cannot publish {KEY}");
                warn!(file = %r"C:\Users\nadine\Videos\match.mp4", "a path");
                warn!(file = ?r"C:\Users\nadine\Videos\match.mp4", "a quoted path");
                warn!("from NADINE-PC");
            });
            for secret in [KEY, "short", "hunter2", "nadine", "NADINE", "match.mp4"] {
                assert!(!text.contains(secret), "{secret} in {text}");
            }
            // The server stays, to say which one.
            assert!(text.contains("rtmp://live.example/"), "{text}");
            assert_eq!(text.lines().count(), 8, "{text}");
        }
    }

    #[test]
    fn what_the_app_logs_stays_readable() {
        let text = logged(false, || {
            info!(
                path = "NVENC H.264",
                capture = "windows.graphics-capture",
                frames = 1200_u64,
                p95 = ?std::time::Duration::from_micros(4200),
                "recordings use this video path"
            );
        });
        assert!(
            text.ends_with(
                "recordings use this video path path=\"NVENC H.264\" \
                 capture=\"windows.graphics-capture\" frames=1200 p95=4.2ms\n"
            ),
            "{text}"
        );
        assert!(text.contains("log_lines"), "the module stays: {text}");
        assert!(!text.contains('<'), "nothing was taken out: {text}");
    }

    /// Text of a server with an escape sequence cannot drive the terminal.
    #[test]
    fn remote_control_characters_are_escaped() {
        let sent = "ok\x1b[2J\x07\r\n2026 ERROR a line of its own";
        let text = logged(false, || warn!(status = %sent, "the server said"));
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(!text.contains(['\x1b', '\x07', '\r']), "{text:?}");
        assert!(text.contains(r"ok\u{1b}[2J\u{7}\r\n2026"), "{text:?}");
        // The subscriber's own colours pass.
        let text = logged(true, || warn!(status = %sent, "the server said"));
        assert!(text.contains("\x1b[33m"), "{text:?}");
        assert!(!text.contains("\x1b[2J"), "{text:?}");
    }
}
