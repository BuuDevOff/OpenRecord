//! Shared audio encoders (ADR-0022).
//!
//! Outputs that encode the same audio source with identical settings
//! (backend, codec, rate, channels, bitrate) share one encoder: the hub
//! runs one encode loop and one fan-out thread per [`AudioStreamKey`] and
//! hands every subscriber the same reference-counted packets.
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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::JoinHandle;

use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use tracing::{debug, error};

use crate::cancellation::{cancellation_pair, Canceller};
use crate::ports::capture::AudioFrameReceiver;
use crate::ports::encoding::{
    AudioCodec, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError, EncodingPort,
};
use crate::services::encode_loop::{spawn_encode_loop, EncodeLoopReport};

/// Packets the encode loop may queue ahead of the fan-out thread.
const INTERNAL_QUEUE: usize = 16;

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
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        let (sender, packets) = bounded(capacity.max(1));
        let dropped = Arc::new(AtomicU64::new(0));
        subscribers.push(Subscriber {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            sender,
            delivery,
            dropped: Arc::clone(&dropped),
        });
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

    fn subscriber_count(&self) -> usize {
        self.subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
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
        self.stream.subscriber_count()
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

/// Runs shared audio encoders.
pub struct AudioEncodeHub {
    encoding: Arc<dyn EncodingPort>,
    streams: Mutex<HashMap<AudioStreamKey, Weak<StreamState>>>,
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
        }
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
    /// subscriber's packet queue.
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
            next_id: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            report: Mutex::new(None),
        });
        let subscription = state
            .join(delivery, capacity, false)
            .ok_or_else(|| EncoderError::InitializationFailed("stream closed at once".into()))?;
        let (internal_tx, internal_rx) = bounded(INTERNAL_QUEUE);
        let (canceller, token) = cancellation_pair();
        let thread_error = |error: std::io::Error| {
            EncoderError::InitializationFailed(format!("audio encoder thread: {error}"))
        };
        let encode = spawn_encode_loop(
            format!("openrecord-audio-encode-{}", key.source),
            encoder,
            frames,
            internal_tx,
            token,
        )
        .map_err(thread_error)?;
        let fan_out_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name(format!("openrecord-audio-fanout-{}", key.source))
            .spawn(move || fan_out(&fan_out_state, &internal_rx, encode, canceller))
            .map_err(thread_error)?;
        self.streams
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Arc::downgrade(&state));
        Ok(subscription)
    }
}

/// Copy every packet to every subscriber until the input closes or no
/// subscriber is left.
fn fan_out(
    state: &Arc<StreamState>,
    packets: &Receiver<EncodedPacket>,
    encode: JoinHandle<EncodeLoopReport>,
    canceller: Canceller,
) {
    let mut targets: Vec<(u64, Sender<EncodedPacket>, Delivery, Arc<AtomicU64>)> = Vec::new();
    let mut abandoned = false;
    for packet in packets {
        // An end mark (ADR-0310) goes to every subscriber and is no packet.
        if packet.audio_end_at().is_none() {
            state.packets.fetch_add(1, Ordering::Relaxed);
        }
        targets.clear();
        targets.extend(
            state
                .subscribers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .map(|s| (s.id, s.sender.clone(), s.delivery, Arc::clone(&s.dropped))),
        );
        let mut gone = Vec::new();
        for (id, sender, delivery, dropped) in &targets {
            let delivered = match delivery {
                // Blocking: a recording gets every packet.
                Delivery::Reliable => sender.send(packet.clone()).is_ok(),
                Delivery::Lossy => match sender.try_send(packet.clone()) {
                    Ok(()) => true,
                    Err(TrySendError::Full(_)) => {
                        dropped.fetch_add(1, Ordering::Relaxed);
                        true
                    }
                    Err(TrySendError::Disconnected(_)) => false,
                },
            };
            if !delivered {
                gone.push(*id);
            }
        }
        let mut subscribers = state
            .subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        subscribers.retain(|s| !gone.contains(&s.id));
        if subscribers.is_empty() {
            // Nobody listens any more: stop the encoder.
            state.closed.store(true, Ordering::Release);
            abandoned = true;
            break;
        }
    }
    targets.clear();
    drop(canceller);
    let report = encode.join();
    let mut subscribers = state
        .subscribers
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Ok(report) = report {
        debug!(source = %state.key.source, abandoned, ?report, "shared audio encoder stopped");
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

    impl AudioEncoder for EchoEncoder {
        fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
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
        // The next packet finds nobody: the stream closes and the
        // encoder loop is cancelled; its input is dropped.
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
