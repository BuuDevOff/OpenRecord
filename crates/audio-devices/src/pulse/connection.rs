//! A connection to the sound server, and requests answered in turn.
//!
//! Every connection says who it is and shares no memory with the server,
//! which then sends sound through the socket. Requests wait for their
//! answer, with a limit, so a server that hangs never hangs the caller.

use std::ffi::{CStr, CString};
use std::io::{self, ErrorKind};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{AudioDeviceError, StreamEnd};
use pulseaudio::protocol::{
    encode_command_message, AuthParams, AuthReply, Command, CommandReply, CommandTag, Prop, Props,
    ProtocolError, PulseError, SetClientNameReply, SubscriptionEvent, SubscriptionEventFacility,
    SubscriptionEventType, SubscriptionMask, TagStructReader, MAX_VERSION, MIN_VERSION,
};
use rustix::event::{PollFd, PollFlags};

use super::address::Environment;
use super::wire::{self, Inbox, Message};
use super::BACKEND_ID;

/// Longest wait for an answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Room for the messages received. Lists of devices are longer than
/// this only on unusual computers; the inbox then grows.
const INBOX_BYTES: usize = 64 * 1024;

/// The name the server shows for this program.
const CLIENT_NAME: &CStr = c"Open Record";

/// Why a request failed.
#[derive(Debug)]
pub(super) enum Failure {
    /// No server answers where one would listen.
    Unreachable,
    /// The server is there and refuses this program.
    Refused(PulseError),
    /// The server answered with an error.
    Server(PulseError),
    /// The connection ended or misbehaved.
    Connection(io::Error),
    /// The answer could not be read.
    Protocol(ProtocolError),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Connection(error)
    }
}

impl Failure {
    /// As an error of the port, `what` being what was tried.
    pub(super) fn into_error(self, what: &str) -> AudioDeviceError {
        let message = match self {
            Self::Unreachable => return no_server(),
            Self::Refused(error) => {
                return AudioDeviceError::Unsupported(format!(
                    "the sound server (PulseAudio or PipeWire) refused the connection: {error}"
                ))
            }
            Self::Server(PulseError::NoEntity) => return AudioDeviceError::NotFound,
            Self::Server(PulseError::Killed) => return AudioDeviceError::DeviceLost,
            Self::Connection(error) if is_closed(&error) => return AudioDeviceError::DeviceLost,
            Self::Server(error) => error.to_string(),
            Self::Connection(error) => error.to_string(),
            Self::Protocol(error) => error.to_string(),
        };
        AudioDeviceError::Backend {
            backend: BACKEND_ID,
            message: format!("{what}: {message}"),
        }
    }
}

/// What every call answers while no sound server runs.
pub(super) fn no_server() -> AudioDeviceError {
    AudioDeviceError::Unsupported(
        "no sound server is running: start PipeWire (with pipewire-pulse) or PulseAudio".into(),
    )
}

/// Whether `error` means the server closed the connection.
fn is_closed(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
    )
}

/// The end of a stream whose connection failed with `error`. A server
/// that stopped took its devices with it.
pub(super) fn stream_end(error: &io::Error) -> StreamEnd {
    if is_closed(error) {
        StreamEnd::DeviceLost
    } else {
        StreamEnd::Failed(error.raw_os_error().unwrap_or(libc::EPROTO))
    }
}

/// A connection. Dropping it ends its streams.
#[derive(Debug)]
pub(super) struct Connection {
    pub(super) socket: UnixStream,
    pub(super) inbox: Inbox,
    /// The version both sides speak.
    pub(super) version: u16,
    next_seq: u32,
    /// Whether the server reported a change since
    /// [`take_changed`](Self::take_changed).
    changed: bool,
}

impl Connection {
    /// Connect to the server of the user's session.
    pub(super) fn open() -> Result<Self, Failure> {
        Self::open_in(&Environment::of_process())
    }

    pub(super) fn open_in(environment: &Environment) -> Result<Self, Failure> {
        let socket = environment
            .sockets()
            .into_iter()
            .find_map(|path| UnixStream::connect(path).ok())
            .ok_or(Failure::Unreachable)?;
        socket.set_nonblocking(true)?;
        let mut connection = Self {
            socket,
            inbox: Inbox::new(INBOX_BYTES),
            version: MAX_VERSION,
            next_seq: 0,
            changed: false,
        };
        let refused = |failure| match failure {
            Failure::Server(error) => Failure::Refused(error),
            other => other,
        };
        let auth: AuthReply = connection
            .request(&Command::Auth(AuthParams {
                version: MAX_VERSION,
                supports_shm: false,
                supports_memfd: false,
                cookie: environment.cookie(),
            }))
            .map_err(refused)?;
        if auth.version < MIN_VERSION {
            return Err(Failure::Refused(PulseError::Version));
        }
        connection.version = auth.version.min(MAX_VERSION);
        let _: SetClientNameReply = connection
            .request(&Command::SetClientName(client_properties()))
            .map_err(refused)?;
        Ok(connection)
    }

    /// The number of the next request.
    pub(super) fn sequence(&mut self) -> u32 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    /// Send `command` and wait for its answer.
    pub(super) fn request<R: CommandReply>(&mut self, command: &Command) -> Result<R, Failure> {
        let version = self.version;
        self.roundtrip(command, |mut body| {
            TagStructReader::new(&mut body, version).read()
        })
    }

    /// Send `command` and wait until the server did it.
    pub(super) fn acknowledge(&mut self, command: &Command) -> Result<(), Failure> {
        self.roundtrip(command, |_| Ok(()))
    }

    fn roundtrip<R>(
        &mut self,
        command: &Command,
        read: impl FnOnce(&[u8]) -> Result<R, ProtocolError>,
    ) -> Result<R, Failure> {
        let seq = self.sequence();
        let mut bytes = Vec::new();
        encode_command_message(&mut bytes, seq, command, self.version)
            .map_err(Failure::Protocol)?;
        wire::send(&self.socket, &bytes)?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            while let Some(message) = self.inbox.next()? {
                let Message::Control {
                    tag,
                    seq: answered,
                    body,
                } = message
                else {
                    continue;
                };
                if tag == CommandTag::SubscribeEvent as u32 {
                    self.changed = true;
                } else if answered == seq && tag == CommandTag::Reply as u32 {
                    return read(body).map_err(Failure::Protocol);
                } else if answered == seq && tag == CommandTag::Error as u32 {
                    return Err(Failure::Server(server_error(body)));
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::Connection(ErrorKind::TimedOut.into()));
            }
            if wire::wait(&mut [PollFd::new(&self.socket, PollFlags::IN)], left)? {
                self.inbox.receive(&self.socket)?;
            }
        }
    }

    /// Read what arrived and note whether it reports a change.
    pub(super) fn receive_events(&mut self) -> io::Result<()> {
        while self.inbox.receive(&self.socket)? {
            while let Some(message) = self.inbox.next()? {
                if let Message::Control { tag, .. } = message {
                    self.changed |= tag == CommandTag::SubscribeEvent as u32;
                }
            }
        }
        Ok(())
    }

    /// Whether the server reported a change since the last call.
    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// The device of a stream, whose removal ends it.
///
/// PulseAudio ends the streams of a device that goes away. PipeWire's
/// session manager may keep them instead, without a device or on another
/// one, so a stream also listens for the removal itself.
#[derive(Debug, Clone, Copy)]
pub(super) struct Device {
    facility: SubscriptionEventFacility,
    index: u32,
}

impl Device {
    pub(super) fn output(index: u32) -> Self {
        Self {
            facility: SubscriptionEventFacility::Sink,
            index,
        }
    }

    pub(super) fn input(index: u32) -> Self {
        Self {
            facility: SubscriptionEventFacility::Source,
            index,
        }
    }

    /// What a stream has to be told to notice.
    pub(super) fn events() -> Command {
        Command::Subscribe(SubscriptionMask::SINK | SubscriptionMask::SOURCE)
    }

    /// Whether message `tag` says this device was removed. Real time.
    pub(super) fn is_removed(self, tag: u32, body: &[u8]) -> bool {
        let mut body = body;
        tag == CommandTag::SubscribeEvent as u32
            && TagStructReader::new(&mut body, 0)
                .read::<SubscriptionEvent>()
                .is_ok_and(|event| {
                    event.event_type == SubscriptionEventType::Removed
                        && event.event_facility == self.facility
                        && event.index == Some(self.index)
                })
    }
}

/// The error an error message carries.
pub(super) fn server_error(body: &[u8]) -> PulseError {
    let mut body = body;
    TagStructReader::new(&mut body, 0)
        .read_enum()
        .unwrap_or(PulseError::Unknown)
}

/// Who this program is, for the server's volume controls and for other
/// programs that list what plays.
fn client_properties() -> Props {
    let mut properties = Props::new();
    properties.set(Prop::ApplicationName, CLIENT_NAME);
    if let Ok(id) = CString::new(std::process::id().to_string()) {
        properties.set(Prop::ApplicationProcessId, id);
    }
    let binary = std::env::current_exe().ok().and_then(|path| {
        let name = path.file_name()?.to_str()?.to_owned();
        CString::new(name).ok()
    });
    if let Some(binary) = binary {
        properties.set(Prop::ApplicationProcessBinary, binary);
    }
    properties
}

/// The properties of a stream called `name` in the server's volume
/// controls.
pub(super) fn stream_properties(name: &CStr) -> Props {
    let mut properties = client_properties();
    properties.set(Prop::MediaName, name);
    properties
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_server_the_error_says_what_to_start() {
        let environment = Environment {
            server: Some("unix:/nonexistent/openrecord-test/native".into()),
            ..Environment::default()
        };
        let failure = Connection::open_in(&environment).unwrap_err();
        assert!(matches!(failure, Failure::Unreachable));
        let AudioDeviceError::Unsupported(sentence) = failure.into_error("connect") else {
            panic!("not the error of a missing server");
        };
        assert!(sentence.contains("PipeWire"), "{sentence}");
    }

    #[test]
    fn only_the_removal_of_its_own_device_ends_a_stream() {
        let event = |kind: u8, index: u8| [b'L', 0, 0, 0, kind, b'L', 0, 0, 0, index];
        let tag = CommandTag::SubscribeEvent as u32;
        let output = Device::output(4);
        assert!(output.is_removed(tag, &event(0x20, 4)));
        assert!(!output.is_removed(tag, &event(0x20, 5)), "another");
        assert!(!output.is_removed(tag, &event(0x10, 4)), "changed");
        assert!(!output.is_removed(tag, &event(0x21, 4)), "an input");
        assert!(Device::input(4).is_removed(tag, &event(0x21, 4)));
        assert!(!output.is_removed(CommandTag::Reply as u32, &event(0x20, 4)));
        assert!(!output.is_removed(tag, &[]));
    }

    #[test]
    fn a_closed_connection_is_a_lost_device() {
        assert_eq!(
            stream_end(&ErrorKind::UnexpectedEof.into()),
            StreamEnd::DeviceLost
        );
        assert_eq!(
            stream_end(&io::Error::from_raw_os_error(libc::EIO)),
            StreamEnd::Failed(libc::EIO)
        );
        assert_eq!(
            Failure::Server(PulseError::NoEntity).into_error("open"),
            AudioDeviceError::NotFound
        );
    }
}
