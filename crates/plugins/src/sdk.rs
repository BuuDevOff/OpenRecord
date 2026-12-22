//! The plugin side of protocol 1, for plugins written in Rust (ADR-0215,
//! ADR-0233). A plugin in another language does the same with the frames
//! of `docs/guide/plugin-sdk.md`.
//!
//! ```no_run
//! use openrecord_plugins::protocol::Call;
//! use openrecord_plugins::sdk::{Event, PluginSession};
//!
//! let stdin = std::io::stdin().lock();
//! let stdout = std::io::stdout().lock();
//! let mut session = PluginSession::connect(stdin, stdout, "org.example.hello", "1.0.0")?;
//! if session.holds("notify") {
//!     session.request(Call::Notify { text: "Hello".into() })?;
//! }
//! while let Event::Tick(_) = session.next_event()? {}
//! # Ok::<(), openrecord_plugins::sdk::SdkError>(())
//! ```
//!
//! [`PluginSession::connect`] waits for the host's `hello` and answers
//! `welcome`. [`PluginSession::request`] sends a request and waits for
//! its reply, answering heartbeats meanwhile. [`PluginSession::next_event`]
//! answers the next heartbeat and returns [`Event::Tick`], or says goodbye
//! when the host asks the plugin to stop and returns [`Event::Shutdown`].
//! Standard output belongs to the protocol: a plugin never prints there.

use std::io::{Read, Write};

use thiserror::Error;

use crate::protocol::{
    read_frame, write_frame, Call, HostMessage, Outcome, PluginMessage, ProtocolError,
    PROTOCOL_VERSION,
};

/// What ended or broke a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SdkError {
    /// A frame could not be read or written.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// The host closed the pipe.
    #[error("the host closed the connection")]
    Closed,
    /// The host speaks another protocol version.
    #[error("the host speaks another protocol version")]
    WrongProtocol,
    /// The host sent a message out of turn.
    #[error("the host sent a message out of turn")]
    Unexpected,
    /// The host asked the plugin to stop while it waited for a reply;
    /// goodbye was said.
    #[error("the host asked the plugin to stop")]
    Shutdown,
}

/// What the host did next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A heartbeat, already answered; `seq` grows by one each time, about
    /// once a second.
    Tick(u64),
    /// The host asked the plugin to stop and goodbye was said: exit now.
    Shutdown,
    /// The host closed the pipe: exit now.
    Closed,
}

/// A plugin's side of a connection to the host.
#[derive(Debug)]
pub struct PluginSession<R, W> {
    input: R,
    output: W,
    granted: Vec<String>,
    next_id: u64,
}

impl<R: Read, W: Write> PluginSession<R, W> {
    /// Wait for the host's `hello` on `input` and answer `welcome` on
    /// `output` with the manifest's identifier and version.
    pub fn connect(
        mut input: R,
        mut output: W,
        plugin_id: &str,
        plugin_version: &str,
    ) -> Result<Self, SdkError> {
        let granted = match read_frame::<_, HostMessage>(&mut input)? {
            Some(HostMessage::Hello {
                protocol, granted, ..
            }) if protocol == PROTOCOL_VERSION => granted,
            Some(HostMessage::Hello { .. }) => return Err(SdkError::WrongProtocol),
            Some(_) => return Err(SdkError::Unexpected),
            None => return Err(SdkError::Closed),
        };
        write_frame(
            &mut output,
            &PluginMessage::Welcome {
                protocol: PROTOCOL_VERSION,
                plugin_id: plugin_id.to_owned(),
                plugin_version: plugin_version.to_owned(),
            },
        )?;
        Ok(Self {
            input,
            output,
            granted,
            next_id: 1,
        })
    }

    /// The capabilities the host granted, by their manifest names
    /// (`storage` for storage).
    #[must_use]
    pub fn granted(&self) -> &[String] {
        &self.granted
    }

    /// Whether the host granted the capability named `name`.
    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.granted.iter().any(|held| held == name)
    }

    /// Ask the host to do `call` and wait for its answer, answering
    /// heartbeats meanwhile. A refusal is an answer, not an error.
    pub fn request(&mut self, call: Call) -> Result<Outcome, SdkError> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(&mut self.output, &PluginMessage::Request { id, call })?;
        loop {
            match self.read()? {
                HostMessage::Reply {
                    id: answered,
                    outcome,
                } if answered == id => return Ok(outcome),
                HostMessage::Ping { seq } => self.pong(seq)?,
                HostMessage::Shutdown {} => {
                    self.goodbye()?;
                    return Err(SdkError::Shutdown);
                }
                HostMessage::Reply { .. } | HostMessage::Hello { .. } => {
                    return Err(SdkError::Unexpected)
                }
            }
        }
    }

    /// Send a log line; the host keeps it only in developer mode.
    pub fn log(&mut self, text: &str) -> Result<(), SdkError> {
        write_frame(
            &mut self.output,
            &PluginMessage::Log {
                text: text.to_owned(),
            },
        )?;
        Ok(())
    }

    /// Wait for the host's next message: answer a heartbeat, or say
    /// goodbye to a shutdown.
    pub fn next_event(&mut self) -> Result<Event, SdkError> {
        match self.read() {
            Ok(HostMessage::Ping { seq }) => {
                self.pong(seq)?;
                Ok(Event::Tick(seq))
            }
            Ok(HostMessage::Shutdown {}) => {
                self.goodbye()?;
                Ok(Event::Shutdown)
            }
            Ok(HostMessage::Reply { .. } | HostMessage::Hello { .. }) => Err(SdkError::Unexpected),
            Err(SdkError::Closed) => Ok(Event::Closed),
            Err(error) => Err(error),
        }
    }

    fn read(&mut self) -> Result<HostMessage, SdkError> {
        read_frame::<_, HostMessage>(&mut self.input)?.ok_or(SdkError::Closed)
    }

    fn pong(&mut self, seq: u64) -> Result<(), SdkError> {
        write_frame(&mut self.output, &PluginMessage::Pong { seq })?;
        Ok(())
    }

    fn goodbye(&mut self) -> Result<(), SdkError> {
        write_frame(&mut self.output, &PluginMessage::Goodbye {})?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::protocol::Refusal;

    fn frames(messages: &[HostMessage]) -> Cursor<Vec<u8>> {
        let mut bytes = Vec::new();
        for message in messages {
            write_frame(&mut bytes, message).unwrap();
        }
        Cursor::new(bytes)
    }

    fn sent(bytes: &[u8]) -> Vec<PluginMessage> {
        let mut input = Cursor::new(bytes);
        let mut out = Vec::new();
        while let Some(message) = read_frame::<_, PluginMessage>(&mut input).unwrap() {
            out.push(message);
        }
        out
    }

    fn hello(protocol: u32) -> HostMessage {
        HostMessage::Hello {
            protocol,
            host_api: "0.1.0".into(),
            plugin_id: "org.example.hello".into(),
            granted: vec!["notify".into()],
        }
    }

    #[test]
    fn a_session_welcomes_requests_ticks_and_says_goodbye() {
        let input = frames(&[
            hello(PROTOCOL_VERSION),
            HostMessage::Ping { seq: 1 },
            HostMessage::Reply {
                id: 1,
                outcome: Outcome::Done,
            },
            HostMessage::Reply {
                id: 2,
                outcome: Outcome::Refused(Refusal::NotGranted),
            },
            HostMessage::Ping { seq: 2 },
            HostMessage::Shutdown {},
        ]);
        let mut output = Vec::new();
        let mut session =
            PluginSession::connect(input, &mut output, "org.example.hello", "1.0.0").unwrap();
        assert!(session.holds("notify"));
        assert!(!session.holds("storage"));
        assert_eq!(session.granted(), ["notify".to_owned()]);
        let notify = Call::Notify { text: "hi".into() };
        assert_eq!(session.request(notify.clone()), Ok(Outcome::Done));
        let store = Call::Store {
            key: "k".into(),
            value: "v".into(),
        };
        assert_eq!(
            session.request(store.clone()),
            Ok(Outcome::Refused(Refusal::NotGranted))
        );
        session.log("working").unwrap();
        assert_eq!(session.next_event(), Ok(Event::Tick(2)));
        assert_eq!(session.next_event(), Ok(Event::Shutdown));
        assert_eq!(session.next_event(), Ok(Event::Closed));
        assert_eq!(
            sent(&output),
            vec![
                PluginMessage::Welcome {
                    protocol: PROTOCOL_VERSION,
                    plugin_id: "org.example.hello".into(),
                    plugin_version: "1.0.0".into(),
                },
                PluginMessage::Request {
                    id: 1,
                    call: notify
                },
                PluginMessage::Pong { seq: 1 },
                PluginMessage::Request { id: 2, call: store },
                PluginMessage::Log {
                    text: "working".into()
                },
                PluginMessage::Pong { seq: 2 },
                PluginMessage::Goodbye {},
            ]
        );
    }

    #[test]
    fn a_host_out_of_turn_ends_the_session() {
        let mut output = Vec::new();
        assert_eq!(
            PluginSession::connect(frames(&[hello(2)]), &mut output, "a.b", "1.0.0").err(),
            Some(SdkError::WrongProtocol)
        );
        assert_eq!(
            PluginSession::connect(frames(&[]), &mut output, "a.b", "1.0.0").err(),
            Some(SdkError::Closed)
        );
        assert_eq!(
            PluginSession::connect(
                frames(&[HostMessage::Ping { seq: 1 }]),
                &mut output,
                "a.b",
                "1.0.0"
            )
            .err(),
            Some(SdkError::Unexpected)
        );
        let input = frames(&[hello(PROTOCOL_VERSION), HostMessage::Shutdown {}]);
        let mut output = Vec::new();
        let mut session = PluginSession::connect(input, &mut output, "a.b", "1.0.0").unwrap();
        assert_eq!(
            session.request(Call::Notify { text: "x".into() }),
            Err(SdkError::Shutdown)
        );
        assert_eq!(sent(&output).last(), Some(&PluginMessage::Goodbye {}));
        let input = frames(&[
            hello(PROTOCOL_VERSION),
            HostMessage::Reply {
                id: 9,
                outcome: Outcome::Done,
            },
        ]);
        let mut session = PluginSession::connect(input, Vec::new(), "a.b", "1.0.0").unwrap();
        assert_eq!(
            session.request(Call::Notify { text: "x".into() }),
            Err(SdkError::Unexpected)
        );
    }
}
