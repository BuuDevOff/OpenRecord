//! The sound of a recording played in the Library tab (ADR-0354):
//! [`ClipSoundPlayer`] opens the first audio track of a file and plays it
//! on the default listening device.
//!
//! It is no part of the engine: a stream of its own goes straight to the
//! device, so what is played here enters no mix, no track and no
//! destination. (A recording of the computer's sound does hear it, as it
//! hears any program.) The device is open only while the file plays.
//!
//! Three threads take part:
//!
//! - the player's, which starts, stops and asks where the ear is;
//! - the feeder, which decodes ahead into a lock-free ring;
//! - the device's, on which [`Output::on_render`] copies from the ring.
//!   Real time: it does not allocate, lock, log or block.
//!
//! What is heard now is not what the device was last given: the frames
//! wait in its buffer first. [`Output`] notes when the start of the file
//! would have been heard, had it played from there, and
//! [`ClipSound::clock`] counts from that.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioFlow, AudioOutputSource, AudioRenderHandle,
    EndpointSelector, RenderBuffer, RenderFormat, StreamEnd,
};
use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};
use openrecord_application::ports::audio_engine::{AudioFileDecoder, DecodedAudio};
use openrecord_application::ports::clip_player::{ClipSound, ClipSounds, SoundClock};
use rtrb::{Consumer, Producer, RingBuffer};
use tracing::{error, warn};

const CHANNELS: usize = DECODED_CHANNELS as usize;
/// Samples decoded ahead: half a second.
const RING_SAMPLES: usize = DECODED_RATE as usize / 2 * CHANNELS;
/// Samples decoded at a time: 20 ms.
const CHUNK_SAMPLES: usize = DECODED_RATE as usize / 50 * CHANNELS;
/// Chunks decoded before the device starts, so that it starts with sound.
const FIRST_CHUNKS: usize = 5;
/// How long the feeder waits for room in the ring.
const FEED_EVERY: Duration = Duration::from_millis(10);
/// The most the gain changes from one frame to the next: from silence to
/// the loudest in 10 ms, so that no change clicks.
const GAIN_STEP: f32 = 1.0 / 480.0;
/// No frame was given to the device yet.
const NOT_STARTED: i64 = i64::MIN;

/// Opens the sound of files, to be heard on the default listening device.
pub struct ClipSoundPlayer {
    devices: Arc<dyn AudioDeviceBackend>,
    files: Arc<dyn AudioFileDecoder>,
}

impl fmt::Debug for ClipSoundPlayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipSoundPlayer").finish_non_exhaustive()
    }
}

impl ClipSoundPlayer {
    /// Reads files with `files` and plays them on the default render
    /// device of `devices`.
    #[must_use]
    pub fn new(devices: Arc<dyn AudioDeviceBackend>, files: Arc<dyn AudioFileDecoder>) -> Self {
        Self { devices, files }
    }
}

impl ClipSounds for ClipSoundPlayer {
    fn open(&self, path: &Path) -> Result<Box<dyn ClipSound>, String> {
        Ok(Box::new(FileSound {
            devices: Arc::clone(&self.devices),
            audio: Some(self.files.open(path)?),
            heard: Arc::new(Heard::new()),
            playing: None,
        }))
    }
}

/// What the device thread and the feeder tell the player.
struct Heard {
    /// The instants below count from here.
    base: Instant,
    /// The gain asked for, as the bits of an `f32`.
    gain: AtomicU32,
    /// When frame 0 of the file would have been heard, in nanoseconds
    /// from `base`; [`NOT_STARTED`] before the device asked for a frame.
    origin_ns: AtomicI64,
    /// The frame of the file after the last one given to the device.
    given: AtomicU64,
    /// The frame of the file after the last one decoded.
    decoded: AtomicU64,
    /// Whether nothing more will be decoded.
    all_decoded: AtomicBool,
    /// Whether the device ended on its own.
    lost: AtomicBool,
    /// Asks the feeder to end.
    stop: AtomicBool,
}

impl Heard {
    fn new() -> Self {
        Self {
            base: Instant::now(),
            gain: AtomicU32::new(1.0_f32.to_bits()),
            origin_ns: AtomicI64::new(NOT_STARTED),
            given: AtomicU64::new(0),
            decoded: AtomicU64::new(0),
            all_decoded: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    /// Before playing from `frame`. No other thread runs.
    fn reset(&self, frame: u64) {
        self.origin_ns.store(NOT_STARTED, Ordering::Release);
        self.given.store(frame, Ordering::Release);
        self.decoded.store(frame, Ordering::Release);
        self.all_decoded.store(false, Ordering::Release);
        self.lost.store(false, Ordering::Release);
        self.stop.store(false, Ordering::Release);
    }

    fn now_ns(&self) -> i64 {
        i64::try_from(self.base.elapsed().as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Nanoseconds of `frames` frames.
fn frames_ns(frames: u64) -> u64 {
    let ns = u128::from(frames) * 1_000_000_000 / u128::from(DECODED_RATE);
    u64::try_from(ns).unwrap_or(u64::MAX)
}

/// The frame playing at `ns` nanoseconds.
fn frame_at(ns: u64) -> u64 {
    let frame = u128::from(ns) * u128::from(DECODED_RATE) / 1_000_000_000;
    u64::try_from(frame).unwrap_or(u64::MAX)
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// The sound of one file.
struct FileSound {
    devices: Arc<dyn AudioDeviceBackend>,
    /// The file, unless the feeder has it.
    audio: Option<Box<dyn DecodedAudio>>,
    heard: Arc<Heard>,
    playing: Option<Playing>,
}

/// What runs while the file plays.
struct Playing {
    device: Box<dyn AudioRenderHandle>,
    feeder: JoinHandle<Box<dyn DecodedAudio>>,
}

impl fmt::Debug for FileSound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileSound")
            .field("playing", &self.playing.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for FileSound {
    fn drop(&mut self) {
        self.pause();
    }
}

/// Why the device is not heard, for the user.
fn refusal(error: &AudioDeviceError) -> String {
    match error {
        AudioDeviceError::NoDefaultEndpoint(_) | AudioDeviceError::NotFound => {
            "No listening device was found."
        }
        _ => "The listening device could not be opened.",
    }
    .to_owned()
}

impl FileSound {
    fn start(&mut self, audio: &mut Box<dyn DecodedAudio>, from: u64) -> Result<Started, String> {
        audio.seek(from)?;
        self.heard.reset(from);
        let (ring, samples) = RingBuffer::new(RING_SAMPLES);
        let mut feed = Feed {
            ring,
            chunk: vec![0.0; CHUNK_SAMPLES],
            heard: Arc::clone(&self.heard),
        };
        for _ in 0..FIRST_CHUNKS {
            if !feed.decode(audio.as_mut()) {
                break;
            }
        }
        if self.heard.decoded.load(Ordering::Acquire) == from {
            // The sound is over before this point: no device is needed.
            return Ok(Started::Nothing);
        }
        let open = || {
            let endpoint = self
                .devices
                .resolve(&EndpointSelector::Default(AudioFlow::Render))?;
            let format = RenderFormat::new(DECODED_RATE, DECODED_CHANNELS);
            let pending = self.devices.open_render(&endpoint.info.id, format)?;
            if !format.matches(pending.format()) {
                return Err(AudioDeviceError::UnsupportedFormat(
                    "the device takes another format".to_owned(),
                ));
            }
            let buffer_frames = pending.format().buffer_frames;
            pending.start(Box::new(Output {
                ring: samples,
                heard: Arc::clone(&self.heard),
                buffer_frames: u64::from(buffer_frames),
                gain: 0.0,
            }))
        };
        let device = open().map_err(|error| {
            warn!(%error, "a clip's sound cannot be heard");
            refusal(&error)
        })?;
        Ok(Started::Device(device, feed))
    }
}

enum Started {
    Nothing,
    Device(Box<dyn AudioRenderHandle>, Feed),
}

impl ClipSound for FileSound {
    fn play(&mut self, from_ns: u64) -> Result<(), String> {
        const STOPPED: &str = "The sound of this video stopped.";
        self.pause();
        let mut audio = self.audio.take().ok_or_else(|| STOPPED.to_owned())?;
        match self.start(&mut audio, frame_at(from_ns)) {
            Ok(Started::Nothing) => {
                self.audio = Some(audio);
                Ok(())
            }
            Ok(Started::Device(device, feed)) => {
                let spawned = std::thread::Builder::new()
                    .name("openrecord-clip-sound".to_owned())
                    .spawn(move || feed.run(audio));
                match spawned {
                    Ok(feeder) => {
                        self.playing = Some(Playing { device, feeder });
                        Ok(())
                    }
                    Err(error) => {
                        // The file went with the thread that never ran.
                        warn!(%error, "could not start the thread of a clip's sound");
                        drop(device.stop());
                        Err(STOPPED.to_owned())
                    }
                }
            }
            Err(reason) => {
                self.audio = Some(audio);
                Err(reason)
            }
        }
    }

    fn pause(&mut self) {
        let Some(Playing { device, feeder }) = self.playing.take() else {
            return;
        };
        self.heard.stop.store(true, Ordering::Release);
        feeder.thread().unpark();
        drop(device.stop());
        if let Ok(audio) = feeder.join() {
            self.audio = Some(audio);
        } else {
            error!("the thread of a clip's sound panicked");
        }
    }

    fn set_volume(&mut self, volume: f32) {
        let volume = if volume.is_finite() { volume } else { 0.0 };
        self.heard
            .gain
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Release);
    }

    fn clock(&self) -> SoundClock {
        let Some(playing) = &self.playing else {
            return SoundClock::Over;
        };
        let heard = &self.heard;
        if heard.lost.load(Ordering::Acquire) || playing.device.has_ended() {
            return SoundClock::Over;
        }
        let origin = heard.origin_ns.load(Ordering::Acquire);
        if origin == NOT_STARTED {
            return SoundClock::Starting;
        }
        let given = heard.given.load(Ordering::Acquire);
        let at = u64::try_from(heard.now_ns().saturating_sub(origin)).unwrap_or(0);
        // What was not given to the device cannot be heard.
        let limit = frames_ns(given);
        if at >= limit
            && heard.all_decoded.load(Ordering::Acquire)
            && given >= heard.decoded.load(Ordering::Acquire)
        {
            return SoundClock::Over;
        }
        SoundClock::At(at.min(limit))
    }
}

/// The feeder's side: decodes into the ring.
struct Feed {
    ring: Producer<f32>,
    chunk: Vec<f32>,
    heard: Arc<Heard>,
}

impl Feed {
    /// Decode one chunk; `false` once there is nothing more. The ring has
    /// room for it.
    fn decode(&mut self, audio: &mut dyn DecodedAudio) -> bool {
        let frames = match audio.read(&mut self.chunk) {
            Ok(frames) => frames.min(self.chunk.len() / CHANNELS),
            Err(reason) => {
                warn!(%reason, "the sound of a clip stopped");
                0
            }
        };
        for &sample in &self.chunk[..frames * CHANNELS] {
            // Room was checked: nothing is lost.
            let _ = self.ring.push(sample);
        }
        self.heard
            .decoded
            .fetch_add(frames as u64, Ordering::AcqRel);
        let more = frames * CHANNELS == self.chunk.len();
        if !more {
            self.heard.all_decoded.store(true, Ordering::Release);
        }
        more
    }

    /// The feeder's thread, until it is told to stop. Gives the file back.
    fn run(mut self, mut audio: Box<dyn DecodedAudio>) -> Box<dyn DecodedAudio> {
        let mut more = !self.heard.all_decoded.load(Ordering::Acquire);
        while !self.heard.stop.load(Ordering::Acquire) {
            if more && self.ring.slots() >= CHUNK_SAMPLES {
                more = self.decode(audio.as_mut());
            } else {
                std::thread::park_timeout(FEED_EVERY);
            }
        }
        audio
    }
}

/// The device's side: copies from the ring.
struct Output {
    ring: Consumer<f32>,
    heard: Arc<Heard>,
    /// Frames the device holds after each request.
    buffer_frames: u64,
    /// The gain of the last frame.
    gain: f32,
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl AudioOutputSource for Output {
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
        let asked = f32::from_bits(self.heard.gain.load(Ordering::Acquire));
        let ready = self.ring.slots() / CHANNELS;
        let mut filled = 0_u32;
        for frame in buffer
            .samples
            .as_chunks_mut::<CHANNELS>()
            .0
            .iter_mut()
            .take(ready)
        {
            self.gain += (asked - self.gain).clamp(-GAIN_STEP, GAIN_STEP);
            for sample in frame {
                *sample = self.ring.pop().unwrap_or(0.0) * self.gain;
            }
            filled += 1;
        }
        if filled > 0 {
            let given = self
                .heard
                .given
                .fetch_add(u64::from(filled), Ordering::AcqRel)
                + u64::from(filled);
            // The last frame given is heard once the device has played
            // what it holds.
            let origin = self
                .heard
                .now_ns()
                .saturating_add(signed(frames_ns(self.buffer_frames)))
                .saturating_sub(signed(frames_ns(given)));
            self.heard.origin_ns.store(origin, Ordering::Release);
        }
        filled
    }

    fn on_stream_end(&mut self, _: StreamEnd) {
        self.heard.lost.store(true, Ordering::Release);
    }
}
