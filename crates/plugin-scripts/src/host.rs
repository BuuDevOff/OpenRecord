//! What a script may ask: the host in both languages.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openrecord_plugins::protocol::{Call, Outcome, Refusal, MAX_TEXT_CHARS};
use openrecord_plugins::sdk::{PluginSession, SdkError};

use crate::asked;
use crate::clock::Clock;
use crate::files::Files;

/// Requests and log lines a script may send in a second. Open Record stops a
/// plugin that sends 200 messages, heartbeats included.
const REQUESTS_PER_SECOND: u32 = 100;
const LOGS_PER_SECOND: u32 = 50;

const INVALID: &str = "a text, a key or a number breaks a rule";

/// The most bytes of a text taken out of an engine, whose own limit does not
/// count what is made of it here: as much as a message holds.
pub(crate) const MOST_TEXT: usize = 64 * 1024;

/// The first [`MOST_TEXT`] bytes of a script's text.
pub(crate) fn start_of(text: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(&text[..text.len().min(MOST_TEXT)])
}

/// A script's text, unless it has more than [`MOST_TEXT`] bytes.
pub(crate) fn whole(text: &[u8]) -> Option<Cow<'_, str>> {
    (text.len() <= MOST_TEXT).then(|| start_of(text))
}

/// Said of a path that [`whole`] does not take.
pub(crate) const LONG_PATH: &str = "a path this long names no file of the package";

/// A script's number, when it is a whole one that fits.
fn number<T: TryFrom<u32>>(value: f64) -> Option<T> {
    let whole = value.fract() == 0.0 && (0.0..=65_535.0).contains(&value);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole and within 0 to 65535, as checked"
    )]
    let value = whole.then_some(value as u32)?;
    T::try_from(value).ok()
}

/// What `listen` asks: `listener`, the sound, then how many bands, points
/// and times a second.
pub(crate) fn listen_call(
    listener: f64,
    sound: Option<&str>,
    [bands, wave, per_second]: [f64; 3],
) -> Option<Call> {
    Some(Call::Listen {
        listener: number(listener)?,
        sound: sound?.to_owned(),
        bands: number(bands)?,
        wave: number(wave)?,
        per_second: number(per_second)?,
    })
}

/// What `stop_listening` asks.
pub(crate) fn stop_listening_call(listener: f64) -> Option<Call> {
    let listener = number(listener)?;
    Some(Call::StopListening { listener })
}

/// What the engines offer to the script.
pub(crate) trait Host {
    /// Show a notification. Whether it is.
    fn notify(&self, text: &str) -> Result<bool, String>;
    /// Keep `value` under `key`. Whether it is.
    fn store(&self, key: &str, value: &str) -> Result<bool, String>;
    /// Make the request `name`, written as `asked`. Whether it is done.
    fn request(&self, name: &str, asked: serde_json::Value) -> Result<bool, String>;
    /// What is kept under `key`.
    fn load(&self, key: &str) -> Option<String>;
    /// Write a log line.
    fn log(&self, text: &str);
    /// Listen to a sound of the mixer or stop: `call`, `None` when a number
    /// is none it takes. Whether it is done.
    fn listen(&self, call: Option<Call>) -> Result<bool, String>;
    /// Refuse `what`, asked with a text that [`whole`] does not take.
    fn too_long(&self, what: &str) -> bool {
        self.log(&format!("{what} was refused: {INVALID}"));
        false
    }
    /// Whether the user granted the permission `name`.
    fn holds(&self, name: &str) -> bool;
    fn files(&self) -> &Rc<Files>;
    fn clock(&self) -> &Clock;
    fn plugin_id(&self) -> &str;
    fn version(&self) -> &str;
}

/// How the connection ended while the script ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Over {
    /// Asked to stop: goodbye is still to say.
    Asked,
    /// The pipe closed or broke.
    Closed,
}

/// Counts events within a second.
#[derive(Debug, Default)]
struct Rate(Cell<Option<(Instant, u32)>>);

impl Rate {
    fn admits(&self, most: u32) -> bool {
        let now = Instant::now();
        let (since, count) = match self.0.get() {
            Some((since, count)) if now.duration_since(since) < Duration::from_secs(1) => {
                (since, count)
            }
            _ => (now, 0),
        };
        self.0.set(Some((since, count.saturating_add(1))));
        count < most
    }
}

/// The script's side of the connection.
pub(crate) struct Link<R, W> {
    pub(crate) session: RefCell<PluginSession<R, W>>,
    pub(crate) over: Cell<Option<Over>>,
    pub(crate) files: Rc<Files>,
    pub(crate) clock: Clock,
    pub(crate) plugin_id: String,
    pub(crate) version: String,
    /// The plugin's data folder.
    pub(crate) working_dir: PathBuf,
    requests: Rate,
    logs: Rate,
}

impl<R: Read, W: Write> Link<R, W> {
    pub(crate) fn new(
        session: PluginSession<R, W>,
        files: Rc<Files>,
        clock: Clock,
        (plugin_id, version): (String, String),
        working_dir: PathBuf,
    ) -> Self {
        Self {
            session: RefCell::new(session),
            over: Cell::new(None),
            files,
            clock,
            plugin_id,
            version,
            working_dir,
            requests: Rate::default(),
            logs: Rate::default(),
        }
    }

    /// Ask for `call` while the script waits, its clock stopped.
    fn ask(&self, what: &str, call: Call) -> Result<bool, String> {
        if self.over.get().is_some() {
            return Err("Open Record is stopping this plugin".to_owned());
        }
        let asked = if self.requests.admits(REQUESTS_PER_SECOND) {
            self.clock
                .stopped(|| self.session.borrow_mut().request(call))
        } else {
            Ok(Outcome::Refused(Refusal::OverQuota))
        };
        let refusal = match asked {
            Ok(Outcome::Done) => return Ok(true),
            Ok(Outcome::Refused(refusal)) => refusal,
            // A text too long for a message.
            // An answer to nothing a script asks.
            Ok(_) => Refusal::Failed,
            Err(SdkError::Protocol(openrecord_plugins::protocol::ProtocolError::TooLarge(_))) => {
                Refusal::Invalid
            }
            Err(SdkError::Shutdown) => {
                self.over.set(Some(Over::Asked));
                return Err("Open Record is stopping this plugin".to_owned());
            }
            Err(_) => {
                self.over.set(Some(Over::Closed));
                return Err("the connection to Open Record is closed".to_owned());
            }
        };
        let why = match refusal {
            Refusal::NotGranted => "the plugin does not hold this permission",
            Refusal::OverQuota => "over the limit",
            Refusal::Invalid => INVALID,
            _ => "Open Record could not do it",
        };
        self.log(&format!("{what} was refused: {why}"));
        Ok(false)
    }
}

impl<R: Read, W: Write> Host for Link<R, W> {
    fn notify(&self, text: &str) -> Result<bool, String> {
        let text = text.to_owned();
        self.ask("notify", Call::Notify { text })
    }

    fn store(&self, key: &str, value: &str) -> Result<bool, String> {
        let (key, value) = (key.to_owned(), value.to_owned());
        self.ask("store", Call::Store { key, value })
    }

    fn request(&self, name: &str, asked: serde_json::Value) -> Result<bool, String> {
        match asked::read(name, asked) {
            Ok(call) => self.ask(name, call),
            Err(why) => {
                self.log(&format!("{name} was refused: {why}"));
                Ok(false)
            }
        }
    }

    fn listen(&self, call: Option<Call>) -> Result<bool, String> {
        match call {
            Some(call) => self.ask("listen", call),
            None => Ok(self.too_long("listen")),
        }
    }

    fn load(&self, key: &str) -> Option<String> {
        self.session.borrow().load(&self.working_dir, key)
    }

    fn log(&self, text: &str) {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            if self.over.get().is_some() || !self.logs.admits(LOGS_PER_SECOND) {
                return;
            }
            let line = line.chars().map(|c| if c.is_control() { ' ' } else { c });
            let line: String = line.take(MAX_TEXT_CHARS).collect();
            let sent = self.clock.stopped(|| self.session.borrow_mut().log(&line));
            if sent.is_err() {
                self.over.set(Some(Over::Closed));
            }
        }
    }

    fn holds(&self, name: &str) -> bool {
        self.session.borrow().holds(name)
    }

    fn files(&self) -> &Rc<Files> {
        &self.files
    }

    fn clock(&self) -> &Clock {
        &self.clock
    }

    fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    fn version(&self) -> &str {
        &self.version
    }
}
