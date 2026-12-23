//! One sound given to every stream the engine opened on it: what a
//! source that is no device, received or made on a thread of its own
//! (ADR-0323, ADR-0342), needs to stand behind the device port.
//!
//! The thread plays the part of the device thread of the streams it
//! feeds. It takes the lock here to hand a piece over, which the engine's
//! control thread holds only to look at the sound and to open or close a
//! stream; the mixer never takes it.
//!
//! A sound is used once. It is over when its thread says so, when its
//! last stream is closed, or when the engine has not asked for it for a
//! while; the next resolve makes a new one.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioInputSink, AudioStreamHandle, AudioStreamMetrics,
    InputPacket, PacketFlags, PendingAudioStream, StreamEnd, StreamFormat,
};

/// A sound no stream uses is over when the engine has not asked for it in
/// this long. It asks at least every second.
const FORGOTTEN: Duration = Duration::from_secs(10);

/// A stream the engine opened.
#[derive(Debug)]
struct Open {
    id: u64,
    sink: Box<dyn AudioInputSink>,
    metrics: AudioStreamMetrics,
    /// Position in the sound its first frame has.
    from: Option<u64>,
}

#[derive(Debug)]
struct State {
    format: Option<StreamFormat>,
    asked: Instant,
    open: Vec<Open>,
    next_id: u64,
    /// The sound is over, or is to be.
    over: bool,
}

/// A piece of the sound.
#[derive(Debug, Clone, Copy)]
pub struct Piece<'a> {
    /// The samples, interleaved; none for silence.
    pub samples: &'a [f32],
    /// Frames of it, silent or not.
    pub frames: u32,
    /// Position of its first frame in the sound.
    pub position: u64,
    /// When that frame was heard, on the media clock.
    pub capture_ns: i64,
}

/// A sound and the streams open on it.
#[derive(Debug)]
pub struct FanOut {
    endpoint: AudioEndpointId,
    state: Mutex<State>,
}

impl FanOut {
    /// The sound of `endpoint`, just asked for, with no format yet.
    #[must_use]
    pub fn new(endpoint: AudioEndpointId) -> Arc<Self> {
        Arc::new(Self {
            endpoint,
            state: Mutex::new(State {
                format: None,
                asked: Instant::now(),
                open: Vec::new(),
                next_id: 0,
                over: false,
            }),
        })
    }

    /// The endpoint it was made for.
    #[must_use]
    pub fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether it is over, or is to be.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.lock().over
    }

    /// Say that the sound is wanted; whether it comes now.
    pub fn ask(&self) -> bool {
        let mut state = self.lock();
        state.asked = Instant::now();
        state.format.is_some() && !state.over
    }

    /// Whether its thread is to go on.
    #[must_use]
    pub fn wanted(&self) -> bool {
        let state = self.lock();
        !state.over && (!state.open.is_empty() || state.asked.elapsed() < FORGOTTEN)
    }

    /// Ask its thread to end.
    pub fn close(&self) {
        self.lock().over = true;
    }

    /// The sound comes, in `format`: streams may open on it.
    pub fn comes_in(&self, format: StreamFormat) {
        self.lock().format = Some(format);
    }

    /// Hand `piece` to every stream.
    pub fn deliver(&self, piece: Piece<'_>) {
        let mut state = self.lock();
        let Some(channels) = state.format.map(|format| format.channels) else {
            return;
        };
        let silent = piece.samples.is_empty();
        for open in &mut state.open {
            // Each stream counts its frames from its own start.
            let from = *open.from.get_or_insert(piece.position);
            open.metrics.packets += 1;
            open.metrics.frames += u64::from(piece.frames);
            open.metrics.silent_packets += u64::from(silent);
            open.sink.on_packet(InputPacket {
                samples: piece.samples,
                channels,
                frames: piece.frames,
                device_position: piece.position - from,
                capture_time_ns: piece.capture_ns,
                flags: if silent {
                    PacketFlags::SILENT
                } else {
                    PacketFlags::NONE
                },
            });
        }
    }

    /// The thread is done: tell the streams still open that the device
    /// is lost.
    pub fn end(&self) {
        let mut state = self.lock();
        state.over = true;
        for open in &mut state.open {
            open.sink.on_stream_end(StreamEnd::DeviceLost);
        }
    }

    /// A stream of the sound.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::NotFound`] while there is none.
    pub fn open(self: &Arc<Self>) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let format = {
            let state = self.lock();
            state.format.filter(|_| !state.over)
        };
        Ok(Box::new(Pending {
            sound: Arc::clone(self),
            format: format.ok_or(AudioDeviceError::NotFound)?,
        }))
    }

    /// Take the stream `id` off the sound, which is over with its last
    /// one; whether the stream had ended already.
    fn take(&self, id: u64) -> Option<(Open, bool)> {
        let mut state = self.lock();
        let at = state.open.iter().position(|open| open.id == id)?;
        let ended = state.over;
        let open = state.open.remove(at);
        state.over |= state.open.is_empty();
        Some((open, ended))
    }
}

/// A stream of a sound that comes, not started.
#[derive(Debug)]
struct Pending {
    sound: Arc<FanOut>,
    format: StreamFormat,
}

impl PendingAudioStream for Pending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let id = {
            let mut state = self.sound.lock();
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
        Ok(Box::new(Handle {
            sound: self.sound,
            format: self.format,
            id,
            stopped: AtomicBool::new(false),
        }))
    }
}

/// A stream that runs.
#[derive(Debug)]
struct Handle {
    sound: Arc<FanOut>,
    format: StreamFormat,
    id: u64,
    stopped: AtomicBool,
}

impl AudioStreamHandle for Handle {
    fn endpoint(&self) -> &AudioEndpointId {
        self.sound.endpoint()
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let state = self.sound.lock();
        let open = state.open.iter().find(|open| open.id == self.id);
        open.map_or_else(Default::default, |open| open.metrics)
    }

    fn has_ended(&self) -> bool {
        self.sound.is_over()
    }

    fn stop(self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
        self.stopped.store(true, Ordering::Relaxed);
        let (mut open, ended) = self.sound.take(self.id)?;
        if !ended {
            open.sink.on_stream_end(StreamEnd::Stopped);
        }
        Some(open.sink)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !*self.stopped.get_mut() {
            drop(self.sound.take(self.id));
        }
    }
}
