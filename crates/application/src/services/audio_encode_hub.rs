//! Shared audio encoders (ADR-0022).
//!
//! Outputs that encode the same audio source with identical settings
//! (backend, codec, rate, channels, bitrate) share one encoder: the hub
//! runs one encode loop per [`AudioStreamKey`], whose thread hands every
//! subscriber the same reference-counted packets.
//!
//! - A [`Delivery::Reliable`] subscriber (a recording) gets every packet;
//!   while it is full the stream waits for it.
//! - A [`Delivery::Lossy`] subscriber (a live destination) never holds
//!   the stream back: a packet that does not fit its queue is dropped for
//!   it and counted.
//! - A subscriber that joins a running stream gets the packets produced
//!   from then on. AAC packets are independent, so it can start anywhere.
//! - The stream ends when its input closes (every subscriber's channel
//!   then closes after the last packet) or when every subscriber has
//!   gone, which stops the encoder.
//!
//! Which source is "the same" is the caller's choice of
//! [`AudioStreamKey::source`]: a live destination keys on the engine tap
//! it reads; a recording keys on its own trimmed stream, so it shares
//! only with outputs that have exactly its timeline.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use tracing::{debug, error};

use crate::cancellation::{cancellation_pair, CancellationToken};
use crate::ports::capture::AudioFrameReceiver;
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort,
};
use crate::services::encode_loop::{
    run_encode_loop_into, EncodeLoopExit, EncodeLoopReport, PacketOutput,
};

/// Packets a [`Delivery::Reliable`] subscriber may be behind on top of what
/// it asked for, before the encoder waits for it.
const RELIABLE_MARGIN: usize = 16;

/// What makes two encoded audio streams interchangeable.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AudioStreamKey {
    /// The audio fed to the encoder: an engine tap for live outputs, a
    /// recording's own trimmed track for a recording.
    pub source: String,
    /// Encoder backend.
    pub backend: BackendId,
    /// Codec.
    pub codec: AudioCodec,
    /// Sample rate in hertz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u8,
    /// Average bitrate in kbit/s.
    pub bitrate_kbps: u32,
}

impl AudioStreamKey {
    /// The key of `source` encoded by `backend` with `config`.
    #[must_use]
    pub fn new(source: impl Into<String>, backend: BackendId, config: &AudioEncoderConfig) -> Self {
        Self {
            source: source.into(),
            backend,
            codec: config.codec,
            sample_rate: config.sample_rate,
            channels: config.channels,
            bitrate_kbps: config.bitrate_kbps,
        }
    }

    /// The encoder settings of the key.
    #[must_use]
    pub fn config(&self) -> AudioEncoderConfig {
        AudioEncoderConfig {
            codec: self.codec,
            sample_rate: self.sample_rate,
            channels: self.channels,
            bitrate_kbps: self.bitrate_kbps,
        }
    }
}

/// How a subscriber receives packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Every packet; the stream waits while the subscriber is full.
    Reliable,
    /// Packets that fit; the rest are dropped for this subscriber and
    /// counted.
    Lossy,
}

#[derive(Clone)]
struct Subscriber {
    id: u64,
    sender: Sender<EncodedPacket>,
    delivery: Delivery,
    dropped: Arc<AtomicU64>,
}

struct StreamState {
    key: AudioStreamKey,
    codec_config: Option<Bytes>,
    delay_samples: u32,
    subscribers: Mutex<Vec<Subscriber>>,
    /// Grows, after the list did, with every subscriber that joins.
    joins: AtomicU64,
    next_id: AtomicU64,
    closed: AtomicBool,
    packets: AtomicU64,
    report: Mutex<Option<EncodeLoopReport>>,
}

impl StreamState {
    /// Add a subscriber unless the stream has closed.
    fn join(
        self: &Arc<Self>,
        delivery: Delivery,
        capacity: usize,
        shared: bool,
    ) -> Option<AudioSubscription> {
        let mut subscribers = self.subscribers();
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        let (sender, packets) = bounded(match delivery {
            Delivery::Reliable => capacity.saturating_add(RELIABLE_MARGIN),
            Delivery::Lossy => capacity.max(1),
        });
        let dropped = Arc::new(AtomicU64::new(0));
        subscribers.push(Subscriber {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            sender,
            delivery,
            dropped: Arc::clone(&dropped),
        });
        self.joins.fetch_add(1, Ordering::Release);
        Some(AudioSubscription {
            packets,
            codec_config: self.codec_config.clone(),
            delay_samples: self.delay_samples,
            shared,
            handle: AudioStreamHandle {
                dropped,
                stream: Arc::clone(self),
            },
        })
    }

    fn subscribers(&self) -> MutexGuard<'_, Vec<Subscriber>> {
        self.subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// One subscriber's view of a shared encoded stream.
pub struct AudioSubscription {
    /// Encoded packets; closes after the last one.
    pub packets: Receiver<EncodedPacket>,
    /// Codec configuration record of the stream (the AAC
    /// `AudioSpecificConfig`).
    pub codec_config: Option<Bytes>,
    /// Encoder delay of the stream, in samples.
    pub delay_samples: u32,
    /// Whether this subscription joined a stream that was already
    /// running.
    pub shared: bool,
    /// Counters of the subscription and its stream.
    pub handle: AudioStreamHandle,
}

impl std::fmt::Debug for AudioSubscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioSubscription")
            .field("source", &self.handle.stream.key.source)
            .field("shared", &self.shared)
            .field("delay_samples", &self.delay_samples)
            .finish_non_exhaustive()
    }
}

/// Counters of a subscription and of its shared stream. Keep it after
/// handing the packet receiver to a consumer: it holds no receiver, so
/// it never keeps a stream waiting for a reader that has gone.
#[derive(Clone)]
pub struct AudioStreamHandle {
    dropped: Arc<AtomicU64>,
    stream: Arc<StreamState>,
}

impl std::fmt::Debug for AudioStreamHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioStreamHandle")
            .field("source", &self.stream.key.source)
            .field("dropped", &self.dropped_packets())
            .finish_non_exhaustive()
    }
}

impl AudioStreamHandle {
    /// Packets dropped for this subscriber because its queue was full
    /// (lossy delivery only).
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Packets the stream has produced so far, for every subscriber.
    #[must_use]
    pub fn stream_packets(&self) -> u64 {
        self.stream.packets.load(Ordering::Relaxed)
    }

    /// Subscribers of the stream right now.
    #[must_use]
    pub fn subscribers(&self) -> usize {
        self.stream.subscribers().len()
    }

    /// What the stream's encode loop did, once it has stopped.
    #[must_use]
    pub fn encode_report(&self) -> Option<EncodeLoopReport> {
        self.stream
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// What an encoder announces before its first packet: its codec
/// configuration record and its delay in samples.
pub type EncoderRecord = (Option<Bytes>, u32);

/// Runs shared audio encoders.
pub struct AudioEncodeHub {
    encoding: Arc<dyn EncodingPort>,
    streams: Mutex<HashMap<AudioStreamKey, Weak<StreamState>>>,
    /// What the encoders opened so far announced, by their settings alone
    /// (the key's source is empty): a handful, however many recordings.
    records: Mutex<HashMap<AudioStreamKey, EncoderRecord>>,
}

impl std::fmt::Debug for AudioEncodeHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEncodeHub")
            .field("streams", &self.active_streams())
            .finish_non_exhaustive()
    }
}

impl AudioEncodeHub {
    /// A hub that opens encoders through `encoding`.
    #[must_use]
    pub fn new(encoding: Arc<dyn EncodingPort>) -> Self {
        Self {
            encoding,
            streams: Mutex::new(HashMap::new()),
            records: Mutex::new(HashMap::new()),
        }
    }

    /// What an encoder of `key` announces, whatever its source: the one an
    /// encoder with the same settings gave before, else one is opened,
    /// asked and let go of.
    ///
    /// # Errors
    ///
    /// Why an encoder with these settings does not open.
    pub async fn record_of(&self, key: &AudioStreamKey) -> Result<EncoderRecord, EncoderError> {
        let settings = settings_of(key);
        let known = self.records().get(&settings).cloned();
        if let Some(record) = known {
            return Ok(record);
        }
        let encoder = self
            .encoding
            .open_audio_encoder(&key.backend, key.config())
            .await?;
        let record = (encoder.codec_config(), encoder.delay_samples());
        self.records().insert(settings, record.clone());
        Ok(record)
    }

    fn records(&self) -> MutexGuard<'_, HashMap<AudioStreamKey, EncoderRecord>> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where the encoders come from, for one opened apart from the shared
    /// streams.
    #[must_use]
    pub fn encoding(&self) -> &Arc<dyn EncodingPort> {
        &self.encoding
    }

    /// Streams running now.
    #[must_use]
    pub fn active_streams(&self) -> usize {
        self.streams
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter_map(Weak::upgrade)
            .filter(|stream| !stream.closed.load(Ordering::Acquire))
            .count()
    }

    fn running(&self, key: &AudioStreamKey) -> Option<Arc<StreamState>> {
        self.streams
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .and_then(Weak::upgrade)
            .filter(|stream| !stream.closed.load(Ordering::Acquire))
    }

    /// Subscribe to the stream of `key`, starting it when none runs:
    /// `open_input` is then called for the audio to encode, and the
    /// encoder is opened through the encoding port. `capacity` is the
    /// subscriber's packet queue; a [`Delivery::Reliable`] one gets a little
    /// more, so that a short stall does not hold the encoder.
    pub async fn subscribe<F>(
        &self,
        key: AudioStreamKey,
        delivery: Delivery,
        capacity: usize,
        open_input: F,
    ) -> Result<AudioSubscription, EncoderError>
    where
        F: FnOnce() -> Result<AudioFrameReceiver, EncoderError>,
    {
        if let Some(stream) = self.running(&key) {
            if let Some(subscription) = stream.join(delivery, capacity, true) {
                debug!(source = %key.source, "joined a shared audio encoder");
                return Ok(subscription);
            }
        }
        let encoder = self
            .encoding
            .open_audio_encoder(&key.backend, key.config())
            .await?;
        let frames = open_input()?;
        let state = Arc::new(StreamState {
            key: key.clone(),
            codec_config: encoder.codec_config(),
            delay_samples: encoder.delay_samples(),
            subscribers: Mutex::new(Vec::new()),
            joins: AtomicU64::new(0),
            next_id: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            report: Mutex::new(None),
        });
        let record = (state.codec_config.clone(), state.delay_samples);
        self.records().insert(settings_of(&key), record);
        let subscription = state
            .join(delivery, capacity, false)
            .ok_or_else(|| EncoderError::InitializationFailed("stream closed at once".into()))?;
        let running = Arc::clone(&state);
        std::thread::Builder::new()
            .name(format!("openrecord-audio-encode-{}", key.source))
            .spawn(move || run_stream(&running, encoder, &frames))
            .map_err(|error| {
                EncoderError::InitializationFailed(format!("audio encoder thread: {error}"))
            })?;
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        // A recording names its streams after itself, so the names never
        // come back: those whose stream has ended are forgotten here, or
        // the list grows by every track of every recording.
        streams.retain(|_, stream| stream.strong_count() > 0);
        streams.insert(key, Arc::downgrade(&state));
        drop(streams);
        Ok(subscription)
    }
}

/// `key` without its source: the settings of its encoder.
fn settings_of(key: &AudioStreamKey) -> AudioStreamKey {
    AudioStreamKey {
        source: String::new(),
        ..key.clone()
    }
}

/// The subscribers of a stream, as its encode loop hands them packets.
struct FanOut {
    state: Arc<StreamState>,
    /// The subscribers as of [`StreamState::joins`] `seen`, so that a packet
    /// takes no lock and nobody waits for one while a send blocks.
    targets: Vec<Subscriber>,
    seen: u64,
}

impl FanOut {
    /// Take the subscribers that joined since the last packet.
    fn catch_up(&mut self) {
        // Read first: one that joins meanwhile is taken with the next packet
        // again, never missed.
        let joins = self.state.joins.load(Ordering::Acquire);
        if joins != self.seen {
            self.seen = joins;
            self.targets.clone_from(&self.state.subscribers());
        }
    }
}

impl PacketOutput for FanOut {
    /// Copy `packet` to every subscriber; the loop stops once none is left.
    fn put(
        &mut self,
        packet: EncodedPacket,
        _cancel: &CancellationToken,
    ) -> Result<(), EncodeLoopExit> {
        // An end mark (ADR-0310) goes to every subscriber and is no packet.
        if packet.audio_end_at().is_none() {
            self.state.packets.fetch_add(1, Ordering::Relaxed);
        }
        self.catch_up();
        let before = self.targets.len();
        let state = &self.state;
        self.targets.retain(|target| {
            let delivered = match target.delivery {
                // Blocking: a recording gets every packet.
                Delivery::Reliable => target.sender.send(packet.clone()).is_ok(),
                Delivery::Lossy => match target.sender.try_send(packet.clone()) {
                    Ok(()) => true,
                    Err(TrySendError::Full(_)) => {
                        target.dropped.fetch_add(1, Ordering::Relaxed);
                        true
                    }
                    Err(TrySendError::Disconnected(_)) => false,
                },
            };
            if !delivered {
                state.subscribers().retain(|s| s.id != target.id);
            }
            delivered
        });
        if self.targets.len() < before {
            // Under the lock, so that nobody joins a stream that closes.
            let subscribers = self.state.subscribers();
            if subscribers.is_empty() {
                self.state.closed.store(true, Ordering::Release);
                return Err(EncodeLoopExit::OutputClosed);
            }
        }
        Ok(())
    }
}

/// Encode the stream of `state` and hand its packets to its subscribers,
/// until its input closes or no subscriber is left.
fn run_stream(
    state: &Arc<StreamState>,
    encoder: Box<dyn AudioEncoder + Send>,
    frames: &AudioFrameReceiver,
) {
    // Nothing cancels the loop: a subscriber that leaves ends its send.
    let (_canceller, token) = cancellation_pair();
    let output = FanOut {
        state: Arc::clone(state),
        targets: Vec::new(),
        seen: 0,
    };
    // A panic must still end every subscriber's stream, below.
    let report = std::panic::catch_unwind(AssertUnwindSafe(|| {
        run_encode_loop_into(encoder, frames, output, &token)
    }));
    let mut subscribers = state.subscribers();
    if let Ok(report) = report {
        debug!(source = %state.key.source, ?report, "shared audio encoder stopped");
        *state.report.lock().unwrap_or_else(PoisonError::into_inner) = Some(report);
    } else {
        error!(source = %state.key.source, "audio encode thread panicked");
    }
    state.closed.store(true, Ordering::Release);
    // Dropping the senders ends every subscriber's stream.
    subscribers.clear();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use async_trait::async_trait;
    use crossbeam_channel::bounded;
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

    use super::*;
    use crate::errors::ApplicationError;
    use crate::ports::capture::{CaptureSourceId, CapturedAudioFrame};
    use crate::ports::encoding::{
        AudioEncoder, BackendDescriptor, PacketFraming, VideoEncoder, VideoEncoderConfig,
    };

    /// One packet per frame, stamped with the frame's time; counts opens.
    #[derive(Debug)]
    struct EchoEncoder {
        config: AudioEncoderConfig,
        pending: Vec<EncodedPacket>,
    }

    impl EchoEncoder {
        /// The samples of a frame this encoder panics at.
        const PANICS_AT: u32 = u32::MAX;
    }

    impl AudioEncoder for EchoEncoder {
        fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
            assert_ne!(frame.samples_per_channel, Self::PANICS_AT);
            self.pending.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from_static(&[1, 2, 3]),
                pts: frame.pts,
                dts: frame.pts,
                is_keyframe: true,
            });
            Ok(())
        }

        fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            out.append(&mut self.pending);
            Ok(())
        }

        fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            self.drain(out)
        }

        fn config(&self) -> &AudioEncoderConfig {
            &self.config
        }

        fn codec_config(&self) -> Option<Bytes> {
            Some(Bytes::from_static(&[0x11, 0x90]))
        }

        fn delay_samples(&self) -> u32 {
            7
        }
    }

    #[derive(Debug, Default)]
    struct EchoPort {
        opened: AtomicU64,
    }

    #[async_trait]
    impl EncodingPort for EchoPort {
        async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
            Ok(Vec::new())
        }

        async fn open_video_encoder(
            &self,
            _backend: &BackendId,
            _config: VideoEncoderConfig,
        ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
            Err(EncoderError::UnsupportedConfig("audio only".into()))
        }

        async fn open_audio_encoder(
            &self,
            _backend: &BackendId,
            config: AudioEncoderConfig,
        ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
            self.opened.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(EchoEncoder {
                config,
                pending: Vec::new(),
            }))
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        futures::executor::block_on(future)
    }

    fn config(bitrate_kbps: u32) -> AudioEncoderConfig {
        AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps,
        }
    }

    fn frame(index: i64) -> CapturedAudioFrame {
        let pts = Timestamp::new(index * 480, 48_000);
        CapturedAudioFrame {
            frame: AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Stereo,
                sample_rate: 48_000,
                samples_per_channel: 480,
                data: Arc::from(vec![0_u8; 480 * 8]),
                pts,
            },
            source: CaptureSourceId::new("test"),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    }

    fn key(source: &str, bitrate_kbps: u32) -> AudioStreamKey {
        AudioStreamKey::new(source, BackendId::new("echo"), &config(bitrate_kbps))
    }

    #[test]
    fn identical_settings_share_one_encoder_and_its_packets() {
        let port = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
        let (input, frames) = bounded(64);
        let first =
            block_on(hub.subscribe(key("tap-1", 160), Delivery::Reliable, 64, || Ok(frames)))
                .unwrap();
        let second = block_on(
            hub.subscribe(key("tap-1", 160), Delivery::Reliable, 64, || {
                panic!("a running stream is joined, not reopened")
            }),
        )
        .unwrap();
        // Different settings: a stream of its own.
        let (other_input, other_frames) = bounded(64);
        let third = block_on(
            hub.subscribe(key("tap-1", 128), Delivery::Reliable, 64, || {
                Ok(other_frames)
            }),
        )
        .unwrap();
        assert_eq!(port.opened.load(Ordering::Relaxed), 2);
        assert!(!first.shared && second.shared && !third.shared);
        assert_eq!(first.delay_samples, 7);
        assert_eq!(second.codec_config.as_deref(), Some(&[0x11, 0x90][..]));
        assert_eq!(hub.active_streams(), 2);
        assert_eq!(first.handle.subscribers(), 2);

        for index in 0..5 {
            input.send(frame(index)).unwrap();
        }
        drop(input);
        drop(other_input);
        let a: Vec<_> = first.packets.iter().collect();
        let b: Vec<_> = second.packets.iter().collect();
        assert_eq!(a.len(), 5);
        assert_eq!(b.len(), 5);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.pts, y.pts);
            assert_eq!(x.data.as_ptr(), y.data.as_ptr(), "the same bytes, shared");
        }
        assert_eq!(third.packets.iter().count(), 0);
        let report = first.handle.encode_report().expect("report after the end");
        assert_eq!(report.frames_encoded, 5);
        assert_eq!(first.handle.stream_packets(), 5);
        assert_eq!(hub.active_streams(), 0);
    }

    #[test]
    fn what_an_encoder_announces_is_asked_of_one_encoder() {
        let port = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
        let announced = (Some(Bytes::from_static(&[0x11, 0x90])), 7);
        // Nobody opened one yet: one is opened for it, once.
        for source in ["a", "b"] {
            let record = block_on(hub.record_of(&key(source, 160))).unwrap();
            assert_eq!(record, announced);
        }
        assert_eq!(port.opened.load(Ordering::Relaxed), 1);
        assert_eq!(hub.active_streams(), 0);
        // A stream that runs already said it; other settings say their own.
        let (_input, frames) = bounded(1);
        let _stream =
            block_on(hub.subscribe(key("c", 128), Delivery::Reliable, 1, || Ok(frames))).unwrap();
        block_on(hub.record_of(&key("d", 128))).unwrap();
        assert_eq!(port.opened.load(Ordering::Relaxed), 2);
        block_on(hub.record_of(&key("d", 96))).unwrap();
        assert_eq!(port.opened.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn the_streams_that_ended_are_forgotten() {
        let port: Arc<dyn EncodingPort> = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(port);
        // A recording names its streams after itself: each is new.
        for recording in 0..20 {
            let (input, frames) = bounded(4);
            let source = format!("program-{recording}-track-1");
            let stream =
                block_on(hub.subscribe(key(&source, 160), Delivery::Reliable, 4, || Ok(frames)))
                    .unwrap();
            drop(input);
            // The encoder's thread ends with its input, and with it the
            // stream.
            assert_eq!(stream.packets.iter().count(), 0);
            let ended = std::time::Instant::now();
            while stream.handle.encode_report().is_none() {
                assert!(ended.elapsed() < Duration::from_secs(10));
                std::thread::yield_now();
            }
            drop(stream);
        }
        std::thread::sleep(Duration::from_millis(50));
        let (_input, frames) = bounded(4);
        let _last = block_on(hub.subscribe(key("last", 160), Delivery::Reliable, 4, || Ok(frames)))
            .unwrap();
        let known = hub.streams.lock().unwrap().len();
        assert!(
            known <= 2,
            "{known} streams are remembered after twenty have ended"
        );
    }

    #[test]
    fn a_subscriber_that_joins_later_gets_the_packets_from_then_on() {
        let port: Arc<dyn EncodingPort> = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(port);
        let (input, frames) = bounded(64);
        let first = block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 64, || Ok(frames)))
            .unwrap();
        input.send(frame(0)).unwrap();
        assert_eq!(first.packets.recv().unwrap().pts.ticks, 0);
        let second =
            block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 64, || unreachable!()))
                .unwrap();
        input.send(frame(1)).unwrap();
        assert_eq!(second.packets.recv().unwrap().pts.ticks, 480);
        // One leaves: the other goes on.
        drop(first.packets);
        input.send(frame(2)).unwrap();
        assert_eq!(second.packets.recv().unwrap().pts.ticks, 960);
        assert_eq!(second.handle.subscribers(), 1);
        drop(input);
        assert_eq!(second.packets.iter().count(), 0);
        assert_eq!(second.handle.stream_packets(), 3);
    }

    #[test]
    fn a_panic_of_the_encoder_ends_every_subscribers_stream() {
        let port: Arc<dyn EncodingPort> = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(port);
        let (input, frames) = bounded(64);
        let subscription =
            block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 64, || Ok(frames)))
                .unwrap();
        let mut broken = frame(0);
        broken.frame.samples_per_channel = EchoEncoder::PANICS_AT;
        input.send(broken).unwrap();
        assert_eq!(subscription.packets.iter().count(), 0);
        assert!(subscription.handle.encode_report().is_none());
        assert_eq!(hub.active_streams(), 0);
    }

    #[test]
    fn lossy_subscribers_drop_and_never_hold_the_stream_back() {
        let port: Arc<dyn EncodingPort> = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(port);
        let (input, frames) = bounded(64);
        let recording =
            block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 64, || Ok(frames)))
                .unwrap();
        let live = block_on(hub.subscribe(key("tap", 160), Delivery::Lossy, 2, || unreachable!()))
            .unwrap();
        for index in 0..10 {
            input.send(frame(index)).unwrap();
        }
        drop(input);
        assert_eq!(recording.packets.iter().count(), 10, "reliable gets all");
        let received = live.packets.iter().count();
        assert!(received >= 2, "{received}");
        assert_eq!(
            u64::try_from(received).unwrap() + live.handle.dropped_packets(),
            10
        );
    }

    #[test]
    fn the_encoder_stops_when_every_subscriber_leaves() {
        let port: Arc<dyn EncodingPort> = Arc::new(EchoPort::default());
        let hub = AudioEncodeHub::new(port);
        let (input, frames) = bounded(64);
        let subscription =
            block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 1, || Ok(frames))).unwrap();
        let stream = Arc::clone(&subscription.handle.stream);
        drop(subscription);
        // The next packet finds nobody: the stream closes, the encoder
        // loop ends and its input is dropped.
        input.send(frame(0)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while stream
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
        {
            assert!(std::time::Instant::now() < deadline, "stream did not stop");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(stream.closed.load(Ordering::Acquire));
        assert_eq!(hub.active_streams(), 0);
        // A new subscriber starts a new stream.
        let (_input, frames) = bounded(1);
        let again =
            block_on(hub.subscribe(key("tap", 160), Delivery::Reliable, 1, || Ok(frames))).unwrap();
        assert!(!again.shared);
    }
}
