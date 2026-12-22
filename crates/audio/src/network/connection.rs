//! One connection to the server of a network sound (ADR-0323).
//!
//! A thread of its own connects, asks for the sound and reads it as it
//! comes. It plays the part of the device thread of the streams it feeds.
//! It takes the connection's lock to hand a piece over, which the
//! engine's control thread holds only to look at the connection and to
//! open or close a stream; the mixer never takes it.
//!
//! A connection is used once. It ends when the server does or falls
//! silent, when its last stream is closed, or when the engine has not
//! asked for it for a while; the next resolve makes a new one.

use std::io::{self, Read};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioInputSink, AudioStreamHandle, AudioStreamMetrics,
    InputPacket, PacketFlags, PendingAudioStream, StreamEnd, StreamFormat,
};
use openrecord_domain::audio_routing::NetworkSource;
use openrecord_media_core::MediaClock;

use super::http::{ask, Body, Trouble};
use super::timeline::{Place, Timeline};
use super::BACKEND;
use crate::control::now_ns;
use crate::files::wav::{decode, WavFormat};

/// How long a server has to accept, and between two parts of its answer.
const ANSWER: Duration = Duration::from_secs(5);

/// How long a read waits, so the thread sees a silence and a close.
const READ: Duration = Duration::from_millis(100);

/// A server that sends nothing for this long is gone.
const SILENT: Duration = Duration::from_secs(2);

/// A connection no stream uses is closed when the engine has not asked
/// for it in this long. It asks at least every second.
const FORGOTTEN: Duration = Duration::from_secs(10);

/// How long a server that sent something else than a live sound is left
/// alone.
const REFUSED: Duration = Duration::from_secs(10);

/// Pieces of a second of sound handed over at a time.
const PIECES: u32 = 200;

/// Loudest sample kept (+12 dB): what a mixer sends over full scale is
/// kept, what no mixer sends is not.
const LOUDEST: f32 = 4.0;

/// A stream the engine opened.
#[derive(Debug)]
struct Open {
    id: u64,
    sink: Box<dyn AudioInputSink>,
    metrics: AudioStreamMetrics,
    /// Device position of the connection its first frame has.
    from: Option<u64>,
}

#[derive(Debug)]
struct State {
    format: Option<StreamFormat>,
    asked: Instant,
    open: Vec<Open>,
    next_id: u64,
    /// The connection is closed, or is to close.
    over: bool,
    /// Why it gave no sound, or no more, and since when.
    trouble: Option<(Trouble, Instant)>,
}

/// A connection.
#[derive(Debug)]
pub struct Connection {
    endpoint: AudioEndpointId,
    state: Mutex<State>,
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
            endpoint,
            state: Mutex::new(State {
                format: None,
                asked: Instant::now(),
                open: Vec::new(),
                next_id: 0,
                over: false,
                trouble: None,
            }),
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

    /// The endpoint it was made for.
    pub fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether it is closed, or is to close.
    pub fn is_over(&self) -> bool {
        self.lock().over
    }

    /// What its server sent in place of a live sound, for the time it is
    /// not asked again: asking at every retry of the engine would only
    /// load it.
    pub fn refusal(&self) -> Option<Trouble> {
        let (trouble, since) = self.lock().trouble?;
        (trouble != Trouble::Gone && since.elapsed() < REFUSED).then_some(trouble)
    }

    /// Say that its sound is wanted; whether it comes now.
    pub fn ask(&self) -> bool {
        let mut state = self.lock();
        state.asked = Instant::now();
        state.format.is_some() && !state.over
    }

    /// Close it: its thread ends within [`READ`], or [`ANSWER`] while the
    /// server has not answered.
    pub fn close(&self) {
        self.lock().over = true;
    }

    /// A stream of its sound.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::NotFound`] while there is none.
    pub fn open(self: Arc<Self>) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let format = {
            let state = self.lock();
            state.format.filter(|_| !state.over)
        };
        let format = format.ok_or(AudioDeviceError::NotFound)?;
        Ok(Box::new(PendingNetwork {
            connection: self,
            format,
        }))
    }

    /// Whether the connection is to go on.
    fn wanted(&self) -> bool {
        let state = self.lock();
        !state.over && (!state.open.is_empty() || state.asked.elapsed() < FORGOTTEN)
    }

    /// Connect, ask and read until there is nothing more, or no use.
    fn run(&self, source: &NetworkSource, clock: &dyn MediaClock) -> Result<(), Trouble> {
        let server = connect(source)?;
        let (mut body, wav) = ask(server, source)?;
        body.server().set_read_timeout(Some(READ))?;
        let frames = (wav.sample_rate / PIECES).max(1);
        self.lock().format = Some(format_of(&wav, frames));

        let mut timeline = Timeline::new(wav.sample_rate);
        let mut bytes = vec![0_u8; frames as usize * wav.block_align];
        let mut samples = vec![0.0_f32; frames as usize * usize::from(wav.channels)];
        while self.wanted() {
            if !self.fill(&mut body, &mut bytes)? {
                break;
            }
            let now = now_ns(clock);
            let place = timeline.place(frames, now).ok_or(Trouble::NotLive)?;
            decode(wav.sample, &bytes, &mut samples);
            for sample in &mut samples {
                *sample = sample.clamp(-LOUDEST, LOUDEST);
            }
            self.deliver(&samples, wav.channels, frames, place);
        }
        Ok(())
    }

    /// Fill `piece`; `false` when the connection is not wanted any more.
    fn fill(&self, body: &mut Body<TcpStream>, piece: &mut [u8]) -> Result<bool, Trouble> {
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
                    if !self.wanted() {
                        return Ok(false);
                    }
                }
                Err(_) => return Err(Trouble::Gone),
            }
        }
        Ok(true)
    }

    fn deliver(&self, samples: &[f32], channels: u16, frames: u32, place: Place) {
        for open in &mut self.lock().open {
            // Each stream counts its frames from its own start.
            let from = *open.from.get_or_insert(place.position);
            open.metrics.packets += 1;
            open.metrics.frames += u64::from(frames);
            open.sink.on_packet(InputPacket {
                samples,
                channels,
                frames,
                device_position: place.position - from,
                capture_time_ns: place.capture_ns,
                flags: PacketFlags::NONE,
            });
        }
    }

    /// The thread is done: tell the streams still open.
    fn end(&self, trouble: Option<Trouble>) {
        let mut state = self.lock();
        state.over = true;
        state.trouble = trouble.map(|trouble| (trouble, Instant::now()));
        for open in &mut state.open {
            open.sink.on_stream_end(StreamEnd::DeviceLost);
        }
    }

    /// Take the stream `id` off the connection, which closes with its
    /// last one; whether the stream had ended already.
    fn take(&self, id: u64) -> Option<(Open, bool)> {
        let mut state = self.lock();
        let at = state.open.iter().position(|open| open.id == id)?;
        let ended = state.over;
        let open = state.open.remove(at);
        state.over |= state.open.is_empty();
        Some((open, ended))
    }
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

/// A stream of a sound that comes, not started.
#[derive(Debug)]
struct PendingNetwork {
    connection: Arc<Connection>,
    format: StreamFormat,
}

impl PendingAudioStream for PendingNetwork {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let id = {
            let mut state = self.connection.lock();
            if state.over {
                return Err(AudioDeviceError::DeviceLost);
            }
            let id = state.next_id;
            state.next_id += 1;
            state.open.push(Open {
                id,
                sink,
                metrics: AudioStreamMetrics::default(),
                from: None,
            });
            id
        };
        Ok(Box::new(NetworkHandle {
            connection: self.connection,
            format: self.format,
            id,
            stopped: AtomicBool::new(false),
        }))
    }
}

/// A stream being received.
#[derive(Debug)]
struct NetworkHandle {
    connection: Arc<Connection>,
    format: StreamFormat,
    id: u64,
    stopped: AtomicBool,
}

impl AudioStreamHandle for NetworkHandle {
    fn endpoint(&self) -> &AudioEndpointId {
        self.connection.endpoint()
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let state = self.connection.lock();
        let open = state.open.iter().find(|open| open.id == self.id);
        open.map_or_else(Default::default, |open| open.metrics)
    }

    fn has_ended(&self) -> bool {
        self.connection.lock().over
    }

    fn stop(self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
        self.stopped.store(true, Ordering::Relaxed);
        let (mut open, ended) = self.connection.take(self.id)?;
        if !ended {
            open.sink.on_stream_end(StreamEnd::Stopped);
        }
        Some(open.sink)
    }
}

impl Drop for NetworkHandle {
    fn drop(&mut self) {
        if !*self.stopped.get_mut() {
            drop(self.connection.take(self.id));
        }
    }
}
