//! The browser's process and the DevTools protocol over its two pipes.
//!
//! `--remote-debugging-pipe` reads commands from descriptor 3 and writes
//! answers and events to descriptor 4, each a JSON object that ends with a
//! NUL. No port is opened: only the holder of the pipes drives the
//! browser, and the browser ends when they close.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::find::Program;

/// Longest message read: a picture of the largest page that would not
/// compress at all, in base 64.
const MOST: u64 = 128 * 1024 * 1024;

/// How long the browser has to end by itself once it is told to.
const LAST_WORDS: Duration = Duration::from_secs(2);

/// Moves the pipes the shell was given as its input and output to where
/// the browser looks for them, and becomes the browser.
const HAND_OVER: &str = "exec \"$@\" 3<&0 4>&1 </dev/null >/dev/null";

/// What the browser said: the answer to a command, or an event.
#[derive(Debug)]
pub(super) struct Message {
    /// The number of the command it answers.
    pub answers: Option<u64>,
    /// The name of the event; empty for an answer.
    pub event: String,
    /// The target it is about; empty for the browser itself.
    pub session: String,
    /// The answer, or what the event says.
    pub body: Value,
    /// Whether the command failed.
    pub refused: bool,
}

impl Message {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut value: Value = serde_json::from_slice(bytes).ok()?;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let refused = value.get("error").is_some();
        Some(Self {
            answers: value["id"].as_u64(),
            event: text(&value["method"]),
            session: text(&value["sessionId"]),
            body: if value.get("method").is_some() {
                value["params"].take()
            } else {
                value["result"].take()
            },
            refused,
        })
    }

    /// The text at `pointer` in what it says; empty when there is none.
    pub(super) fn text(&self, pointer: &str) -> &str {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// A running browser. Dropping it ends it.
#[derive(Debug)]
pub(super) struct Browser {
    process: Child,
    /// To the thread that writes: a browser that does not read blocks
    /// nothing else. Its drop closes the pipe.
    outbox: Option<Sender<Vec<u8>>>,
    /// What it says; disconnected once it ended.
    pub inbox: Receiver<Message>,
    last: u64,
}

impl Browser {
    /// Start `program` with `flags`, its files in `profile` only.
    pub(super) fn start(
        program: &Program,
        flags: &[String],
        profile: &Path,
        variables: &[(&str, String)],
    ) -> io::Result<Self> {
        let mut process = Command::new("/bin/sh")
            .args(["-c", HAND_OVER, "sh"])
            .arg(program.command())
            .args(flags)
            .env_clear()
            .envs(variables.iter().map(|(name, value)| (name, value)))
            .current_dir(profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipes = process.stdin.take().zip(process.stdout.take());
        let (outbox, letters) = mpsc::channel::<Vec<u8>>();
        let (sender, inbox) = mpsc::channel();
        // Ends the process if one of the threads does not start.
        let browser = Self {
            process,
            outbox: Some(outbox),
            inbox,
            last: 0,
        };
        let (mut input, output) =
            pipes.ok_or_else(|| io::Error::other("a browser without its pipes"))?;
        thread::Builder::new()
            .name("page-devtools-write".to_owned())
            .spawn(move || {
                for letter in letters {
                    if input.write_all(&letter).is_err() {
                        break;
                    }
                }
            })?;
        thread::Builder::new()
            .name("page-devtools-read".to_owned())
            .spawn(move || {
                let mut output = BufReader::with_capacity(256 * 1024, output);
                while let Some(message) = next_message(&mut output) {
                    if sender.send(message).is_err() {
                        break;
                    }
                }
            })?;
        Ok(browser)
    }

    /// Give a command to `session` (empty: the browser itself), and return
    /// the number its answer will have.
    pub(super) fn ask(&mut self, session: &str, method: &str, params: &Value) -> u64 {
        self.last += 1;
        let mut command = json!({ "id": self.last, "method": method, "params": params });
        if !session.is_empty() {
            command["sessionId"] = session.into();
        }
        let mut letter = command.to_string().into_bytes();
        letter.push(0);
        if let Some(outbox) = &self.outbox {
            let _ = outbox.send(letter);
        }
        self.last
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.ask("", "Browser.close", &json!({}));
        self.outbox = None;
        let until = Instant::now() + LAST_WORDS;
        while Instant::now() < until {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The next message of `output`; `None` at its end, or after something
/// that is not of the protocol.
fn next_message(output: &mut impl BufRead) -> Option<Message> {
    let mut bytes = Vec::new();
    output.by_ref().take(MOST).read_until(0, &mut bytes).ok()?;
    (bytes.pop() == Some(0)).then_some(())?;
    Message::parse(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_events_are_told_apart() {
        let said = b"{\"id\":7,\"result\":{\"data\":\"AA\"},\"sessionId\":\"S\"}\0\
            {\"method\":\"Page.frameNavigated\",\"params\":{\"frame\":{\"id\":\"F\"}}}\0\
            {\"id\":8,\"error\":{\"code\":-1}}\0cut";
        let mut output = &said[..];
        let answer = next_message(&mut output).unwrap();
        assert_eq!((answer.answers, answer.session.as_str()), (Some(7), "S"));
        assert_eq!((answer.text("/data"), answer.refused), ("AA", false));
        let event = next_message(&mut output).unwrap();
        assert_eq!(event.answers, None);
        assert_eq!(event.event, "Page.frameNavigated");
        assert_eq!(event.text("/frame/id"), "F");
        assert_eq!(event.text("/frame/url"), "");
        assert!(next_message(&mut output).unwrap().refused);
        assert!(next_message(&mut output).is_none(), "cut");
        assert!(next_message(&mut &b"nonsense\0"[..]).is_none());
    }
}
