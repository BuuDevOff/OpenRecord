//! One connection to the server of a network sound (ADR-0323).
//!
//! A thread of its own connects, asks for the sound and reads it as it
//! comes, for the streams open on it ([`FanOut`]).
//!
//! A connection is used once. It ends when the server does or falls
//! silent, and when its sound is not wanted any more; the next resolve
//! makes a new one.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointId, StreamFormat};
use openrecord_domain::audio_routing::NetworkSource;
use openrecord_media_core::MediaClock;

use super::http::{ask, Body, Trouble};
use super::timeline::Timeline;
use super::BACKEND;
use crate::control::now_ns;
use crate::fan_out::{FanOut, Piece};
use crate::files::wav::{decode, WavFormat};

/// How long a server has to accept, and between two parts of its answer.
const ANSWER: Duration = Duration::from_secs(5);

/// How long a read waits, so the thread sees a silence and a close.
const READ: Duration = Duration::from_millis(100);

/// A server that sends nothing for this long is gone.
const SILENT: Duration = Duration::from_secs(2);

/// How long a server that sent something else than a live sound is left
/// alone.
const REFUSED: Duration = Duration::from_secs(10);

/// Pieces of a second of sound handed over at a time.
const PIECES: u32 = 200;

/// Loudest sample kept (+12 dB): what a mixer sends over full scale is
/// kept, what no mixer sends is not.
const LOUDEST: f32 = 4.0;

/// A connection.
#[derive(Debug)]
pub struct Connection {
    sound: Arc<FanOut>,
    /// Why it gave no sound, or no more, and since when.
    trouble: Mutex<Option<(Trouble, Instant)>>,
}

impl Connection {
    /// Connect to `source`, on a thread of its own: this returns at once.
    ///
    /// # Errors
    ///
    /// The thread cannot start.
    pub fn start(
        endpoint: AudioEndpointId,
        source: NetworkSource,
        clock: Arc<dyn MediaClock>,
    ) -> Result<Arc<Self>, AudioDeviceError> {
        let connection = Arc::new(Self {
            sound: FanOut::new(endpoint),
            trouble: Mutex::new(None),
        });
        let own = Arc::clone(&connection);
        std::thread::Builder::new()
            .name("openrecord-audio-network".into())
            .spawn(move || {
                let trouble = own.run(&source, clock.as_ref()).err();
                own.end(trouble);
            })
            .map_err(|error| AudioDeviceError::Backend {
                backend: BACKEND,
                message: format!("the thread did not start: {}", error.kind()),
            })?;
        Ok(connection)
    }

    /// The sound it receives. Closed, its thread ends within [`READ`], or
    /// [`ANSWER`] while the server has not answered.
    pub fn sound(&self) -> &Arc<FanOut> {
        &self.sound
    }

    fn trouble(&self) -> MutexGuard<'_, Option<(Trouble, Instant)>> {
        self.trouble.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What its server sent in place of a live sound, for the time it is
    /// not asked again: asking at every retry of the engine would only
    /// load it.
    pub fn refusal(&self) -> Option<Trouble> {
        let (trouble, since) = (*self.trouble())?;
        (trouble != Trouble::Gone && since.elapsed() < REFUSED).then_some(trouble)
    }

    /// Connect, ask and read until there is nothing more, or no use.
    fn run(&self, source: &NetworkSource, clock: &dyn MediaClock) -> Result<(), Trouble> {
        let server = connect(source)?;
        let server = Server {
            stream: server,
            sound: Arc::clone(&self.sound),
        };
        let (mut body, wav) = ask(server, source)?;
        body.server().stream.set_read_timeout(Some(READ))?;
        let frames = (wav.sample_rate / PIECES).max(1);
        self.sound.comes_in(format_of(&wav, frames));

        let mut timeline = Timeline::new(wav.sample_rate);
        let mut bytes = vec![0_u8; frames as usize * wav.block_align];
        let mut samples = vec![0.0_f32; frames as usize * usize::from(wav.channels)];
        while self.sound.wanted() {
            fill(&mut body, &mut bytes)?;
            let now = now_ns(clock);
            let place = timeline.place(frames, now).ok_or(Trouble::NotLive)?;
            decode(wav.sample, &bytes, &mut samples);
            for sample in &mut samples {
                *sample = sample.clamp(-LOUDEST, LOUDEST);
            }
            self.sound.deliver(Piece {
                samples: &samples,
                frames,
                position: place.position,
                capture_ns: place.capture_ns,
            });
        }
        Ok(())
    }

    /// The thread is done: tell the streams still open.
    fn end(&self, trouble: Option<Trouble>) {
        *self.trouble() = trouble.map(|trouble| (trouble, Instant::now()));
        self.sound.end();
    }
}

/// The server, read while its sound is wanted: once it is not, the next
/// read fails, however slowly the bytes come and whatever they are.
#[derive(Debug)]
struct Server<S> {
    stream: S,
    sound: Arc<FanOut>,
}

impl<S: Read> Read for Server<S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.sound.wanted() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        self.stream.read(out)
    }
}

impl<S: Write> Write for Server<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Fill `piece` from `body`, or say that the server is gone: it went,
/// fell silent, or its sound is not wanted any more ([`Server`]).
fn fill<S: Read>(body: &mut Body<Server<S>>, piece: &mut [u8]) -> Result<(), Trouble> {
    let mut filled = 0;
    let mut last = Instant::now();
    while filled < piece.len() {
        match body.read(&mut piece[filled..]) {
            Ok(0) => return Err(Trouble::Gone),
            Ok(read) => {
                filled += read;
                last = Instant::now();
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                if last.elapsed() >= SILENT {
                    return Err(Trouble::Gone);
                }
            }
            Err(_) => return Err(Trouble::Gone),
        }
    }
    Ok(())
}

/// A connection to the server of `source`: the first of its addresses
/// that accepts.
fn connect(source: &NetworkSource) -> Result<TcpStream, Trouble> {
    for address in (source.host(), source.port()).to_socket_addrs()? {
        if let Ok(server) = TcpStream::connect_timeout(&address, ANSWER) {
            server.set_read_timeout(Some(ANSWER))?;
            server.set_write_timeout(Some(ANSWER))?;
            return Ok(server);
        }
    }
    Err(Trouble::Gone)
}

fn format_of(wav: &WavFormat, frames: u32) -> StreamFormat {
    StreamFormat {
        sample_rate: wav.sample_rate,
        channels: wav.channels,
        channel_mask: wav.channel_mask,
        encoding: wav.sample.encoding(),
        buffer_frames: wav.sample_rate / 10,
        device_period: Duration::from_nanos(
            u64::from(frames) * 1_000_000_000 / u64::from(wav.sample_rate),
        ),
    }
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
