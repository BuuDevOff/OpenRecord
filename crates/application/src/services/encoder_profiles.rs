//! Independent encoder profiles and shared encoded packets (TASK.md 7.6,
//! ADR-0124).
//!
//! Every output (a recording, a stream destination) names the
//! [`VideoProfile`] it needs: the picture it reads and every encoder
//! setting. Outputs whose profiles are equal are compatible and share one
//! encode; an output with a profile of its own gets an encoder of its own,
//! so a recording at constant quality and a stream at a bounded bitrate
//! never trade settings. [`plan_encoders`] says which encoders a set of
//! outputs needs; [`VideoEncodeHub`] runs them, opening an encoder for the
//! first output of a profile and joining later ones to it.
//!
//! The packets of one encode reach its outputs through a
//! [`PacketFanOut`], which gives each output its own bounded queue:
//!
//! - A [`Delivery::Lossy`] output never holds the others back. A packet
//!   that does not fit its queue is dropped for it alone and counted;
//!   after a dropped video packet it skips to the encoder's next
//!   keyframe, since the pictures in between may reference the one it
//!   lost. It does not ask the encoder for that keyframe: a keyframe
//!   costs every output of the encode bits, and one slow destination must
//!   not lower the others' quality.
//! - A [`Delivery::Reliable`] output (a recording) gets every packet from
//!   its first keyframe on; while its queue is full the encode waits for
//!   it, as a recording's muxer always held its encoder. With a stall
//!   limit ([`PacketFanOut::with_stall_limit`], ADR-0246) it waits at
//!   most that long while another output shares the encode: past it the
//!   reliable output is cut off, its queue ends after the packets it
//!   holds, it reads [`OutputEnd::Stalled`], and the others go on. A
//!   reliable output alone waits as long as it takes.
//! - An output that joins a running encode starts at a keyframe, which
//!   the hub asks the encoder for at once; the packets before it are
//!   counted as skipped.
//!
//! Every output learns how it ended ([`OutputTap::end`]): the encode's
//! pictures ended and the encoder's last packets were flushed to it, the
//! encoder failed (which ends every output of that encode and no other),
//! or it was cut off. An output that leaves drops its receiver: a send
//! waiting on its queue returns at once, so leaving never holds the
//! others.
//!
//! Audio packets carry no video codec and are independent, so an output
//! takes any of them; the fan-out works for an audio encode as well.
//! Packets are reference-counted: every output of an encode holds the
//! same bytes, never a copy.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver, SendTimeoutError, Sender, TrySendError};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp};
use tracing::{debug, warn};

use crate::cancellation::{cancellation_pair, Canceller};
use crate::ports::capture::{CapturedVideoFrame, VideoFrameReceiver};
use crate::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
pub use crate::services::audio_encode_hub::Delivery;
use crate::services::encode_loop::{
    spawn_encode_loop, EncodeLoopExit, EncodeLoopReport, EncodeSession,
};

mod placement;
mod sharing;
pub use placement::{mismatch_words, place_recording, RecordingPlacement, ON_STREAM_ENCODER};
pub use sharing::{recording_encode, RecordingEncode, RecordingVideo, SharingMismatch};

#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod sharing_tests;
#[cfg(test)]
mod tests;

/// Packets an encode loop may queue ahead of its fan-out thread.
const INTERNAL_QUEUE: usize = 16;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What makes two encoded video streams interchangeable: the picture fed
/// to the encoder and every setting of the encoder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoProfile {
    /// The pictures fed to the encoder, as the caller names them (a
    /// canvas, a scene). Outputs that read different pictures never
    /// share, whatever their settings.
    pub source: String,
    /// Encoder backend.
    pub backend: BackendId,
    /// Codec.
    pub codec: VideoCodec,
    /// Pixel format of the pictures fed to the encoder.
    pub input_pixel_format: PixelFormat,
    /// Encoded width in pixels.
    pub width: u32,
    /// Encoded height in pixels.
    pub height: u32,
    /// Frame rate.
    pub frame_rate: FrameRate,
    /// Color description.
    pub color_space: ColorSpace,
    /// Rate control and its parameters.
    pub rate_control: RateControlMode,
    /// Keyframe interval, B-frames and scene cuts.
    pub gop: GopConfig,
    /// Speed and quality preset.
    pub preset: QualityPreset,
    /// Latency mode.
    pub latency: LatencyMode,
}

impl VideoProfile {
    /// The profile of `source` encoded by `backend` with `config`.
    #[must_use]
    pub fn new(source: impl Into<String>, backend: BackendId, config: &VideoEncoderConfig) -> Self {
        Self {
            source: source.into(),
            backend,
            codec: config.codec,
            input_pixel_format: config.input_pixel_format,
            width: config.width,
            height: config.height,
            frame_rate: config.frame_rate,
            color_space: config.color_space,
            rate_control: config.rate_control,
            gop: config.gop,
            preset: config.preset,
            latency: config.latency,
        }
    }

    /// The encoder settings of the profile.
    #[must_use]
    pub fn config(&self) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: self.codec,
            input_pixel_format: self.input_pixel_format,
            width: self.width,
            height: self.height,
            frame_rate: self.frame_rate,
            color_space: self.color_space,
            rate_control: self.rate_control,
            gop: self.gop,
            preset: self.preset,
            latency: self.latency,
        }
    }
}

/// One encoder a set of outputs needs, and the outputs it feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderAssignment<O> {
    /// The encoder's profile.
    pub profile: VideoProfile,
    /// The outputs that share it, in the order they were given.
    pub outputs: Vec<O>,
}

/// The encoders `outputs` need: one per distinct profile, shared by every
/// output that names it, in the order each profile first appears.
#[must_use]
pub fn plan_encoders<O>(
    outputs: impl IntoIterator<Item = (O, VideoProfile)>,
) -> Vec<EncoderAssignment<O>> {
    let mut plan: Vec<EncoderAssignment<O>> = Vec::new();
    for (output, profile) in outputs {
        match plan.iter_mut().find(|encoder| encoder.profile == profile) {
            Some(encoder) => encoder.outputs.push(output),
            None => plan.push(EncoderAssignment {
                profile,
                outputs: vec![output],
            }),
        }
    }
    plan
}

/// What one output of a fan-out received, read without stopping it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutputStats {
    /// Packets put in its queue.
    pub delivered: u64,
    /// Packets that did not fit its queue (lossy delivery only).
    pub dropped: u64,
    /// Video packets left out while it waited for a keyframe: before its
    /// first one, and after a dropped packet.
    pub skipped: u64,
}

/// How an output's queue ended.
#[derive(Debug, Clone)]
pub enum OutputEnd {
    /// The encode's pictures ended: the encoder was flushed and the
    /// output got every packet up to its last.
    Finished,
    /// A reliable output took no packet for the stall limit while
    /// another output shared the encode, and was cut off so that the
    /// others go on. Its queue ended after the packets it held.
    Stalled,
    /// The encoder failed; every output of this encode ended with it.
    Encoder(EncoderError),
}

#[derive(Debug, Default)]
struct OutputCounters {
    delivered: AtomicU64,
    dropped: AtomicU64,
    skipped: AtomicU64,
    /// Its next video packet must be a keyframe.
    awaiting_keyframe: AtomicBool,
    /// How its queue ended, once it has.
    end: Mutex<Option<OutputEnd>>,
}

impl OutputCounters {
    fn stats(&self) -> OutputStats {
        OutputStats {
            delivered: self.delivered.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
            skipped: self.skipped.load(Ordering::Relaxed),
        }
    }

    /// Say how the queue ended, unless it already did.
    fn ended(&self, end: OutputEnd) {
        lock(&self.end).get_or_insert(end);
    }
}

/// One output as the fan-out keeps it.
struct Output {
    id: u64,
    sender: Sender<EncodedPacket>,
    delivery: Delivery,
    counters: Arc<OutputCounters>,
}

/// An output as one offer sees it, outside the outputs' lock.
struct Target {
    id: u64,
    sender: Sender<EncodedPacket>,
    delivery: Delivery,
    counters: Arc<OutputCounters>,
    /// Its receiver has gone.
    gone: bool,
}

/// Hands every packet of one encode to each of its outputs through the
/// output's own bounded queue; see the module documentation. One thread
/// offers packets; outputs join and leave from any thread.
pub struct PacketFanOut {
    outputs: Mutex<Vec<Output>>,
    /// Reused by the offering thread so that an offer allocates nothing
    /// once warm.
    scratch: Mutex<Vec<Target>>,
    next_id: AtomicU64,
    closed: AtomicBool,
    packets: AtomicU64,
    keyframe_wanted: Arc<AtomicBool>,
    /// How long a reliable output may hold the others back.
    stall_limit: Option<Duration>,
}

impl std::fmt::Debug for PacketFanOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PacketFanOut")
            .field("outputs", &self.outputs())
            .field("packets", &self.packets())
            .field("closed", &self.is_closed())
            .finish_non_exhaustive()
    }
}

impl Default for PacketFanOut {
    fn default() -> Self {
        Self::new()
    }
}

impl PacketFanOut {
    /// A fan-out with no output yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            outputs: Mutex::new(Vec::new()),
            scratch: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            keyframe_wanted: Arc::new(AtomicBool::new(false)),
            stall_limit: None,
        }
    }

    /// This fan-out with a stall limit: a reliable output whose queue
    /// stays full for `limit` while another output is attached is cut off
    /// ([`OutputEnd::Stalled`]). Without one, a reliable output holds the
    /// others for as long as it takes.
    #[must_use]
    pub fn with_stall_limit(mut self, limit: Duration) -> Self {
        self.stall_limit = Some(limit);
        self
    }

    /// The flag set when an output joined after packets had gone out and
    /// waits for a keyframe; the encoder's side clears it when it asks for
    /// one.
    #[must_use]
    pub fn keyframe_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.keyframe_wanted)
    }

    /// Add an output with a queue of `capacity` packets (at least one),
    /// unless the fan-out has closed. Its video starts at the next
    /// keyframe; when packets have already gone out, a keyframe is asked
    /// for.
    pub fn join(
        &self,
        delivery: Delivery,
        capacity: usize,
    ) -> Option<(Receiver<EncodedPacket>, OutputTap)> {
        let mut outputs = lock(&self.outputs);
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        let (sender, packets) = bounded(capacity.max(1));
        let counters = Arc::new(OutputCounters::default());
        counters.awaiting_keyframe.store(true, Ordering::Relaxed);
        outputs.push(Output {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            sender,
            delivery,
            counters: Arc::clone(&counters),
        });
        if self.packets.load(Ordering::Acquire) > 0 {
            self.keyframe_wanted.store(true, Ordering::Release);
        }
        Some((packets, OutputTap { counters }))
    }

    /// Hand `packet` to every output: a lossy one drops it when its queue
    /// is full, a reliable one waits for room, up to the stall limit when
    /// there is one and another output is attached. Outputs whose receiver
    /// has gone, and reliable outputs past the stall limit, are removed.
    /// Returns how many outputs remain; when none does, the fan-out closes
    /// and takes no more outputs.
    pub fn offer(&self, packet: &EncodedPacket) -> usize {
        self.packets.fetch_add(1, Ordering::AcqRel);
        let mut targets = lock(&self.scratch);
        targets.clear();
        targets.extend(lock(&self.outputs).iter().map(|output| Target {
            id: output.id,
            sender: output.sender.clone(),
            delivery: output.delivery,
            counters: Arc::clone(&output.counters),
            gone: false,
        }));
        let mut gone = false;
        let stall_limit = self.stall_limit.filter(|_| targets.len() > 1);
        for target in targets.iter_mut() {
            target.gone = !deliver(target, packet, stall_limit);
            gone |= target.gone;
        }
        let mut outputs = lock(&self.outputs);
        if gone {
            outputs.retain(|output| {
                !targets
                    .iter()
                    .any(|target| target.gone && target.id == output.id)
            });
        }
        // Drop the senders cloned for this offer, so that a closed
        // fan-out holds no queue open.
        targets.clear();
        if outputs.is_empty() {
            self.closed.store(true, Ordering::Release);
        }
        outputs.len()
    }

    /// Close the fan-out: every output's queue ends after the packets it
    /// holds, and no output joins any more.
    pub fn close(&self) {
        let mut outputs = lock(&self.outputs);
        self.closed.store(true, Ordering::Release);
        outputs.clear();
    }

    /// [`Self::close`], telling every output still attached how it
    /// ended before its queue ends.
    fn close_with(&self, end: &OutputEnd) {
        let mut outputs = lock(&self.outputs);
        self.closed.store(true, Ordering::Release);
        for output in outputs.iter() {
            output.counters.ended(end.clone());
        }
        outputs.clear();
    }

    /// Outputs attached now.
    #[must_use]
    pub fn outputs(&self) -> usize {
        lock(&self.outputs).len()
    }

    /// Packets offered so far.
    #[must_use]
    pub fn packets(&self) -> u64 {
        self.packets.load(Ordering::Acquire)
    }

    /// Whether the fan-out has closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

/// Put `packet` in `target`'s queue as its delivery says, a reliable
/// output waiting at most `stall_limit` when one is given; false when the
/// output's receiver has gone or it was cut off.
fn deliver(target: &Target, packet: &EncodedPacket, stall_limit: Option<Duration>) -> bool {
    let counters = &target.counters;
    let video = packet.video_codec.is_some();
    if video && !packet.is_keyframe && counters.awaiting_keyframe.load(Ordering::Relaxed) {
        counters.skipped.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    let sent = match target.delivery {
        Delivery::Reliable => match stall_limit {
            None => target.sender.send(packet.clone()).is_ok(),
            Some(limit) => match target.sender.send_timeout(packet.clone(), limit) {
                Ok(()) => true,
                Err(SendTimeoutError::Timeout(_)) => {
                    warn!("a reliable output stalled; cut off so the others go on");
                    counters.ended(OutputEnd::Stalled);
                    return false;
                }
                Err(SendTimeoutError::Disconnected(_)) => false,
            },
        },
        Delivery::Lossy => match target.sender.try_send(packet.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                counters.dropped.fetch_add(1, Ordering::Relaxed);
                if video {
                    counters.awaiting_keyframe.store(true, Ordering::Relaxed);
                }
                return true;
            }
            Err(TrySendError::Disconnected(_)) => false,
        },
    };
    if sent {
        counters.delivered.fetch_add(1, Ordering::Relaxed);
        if video {
            counters.awaiting_keyframe.store(false, Ordering::Relaxed);
        }
    }
    sent
}

/// The counters of one output of a fan-out. It holds no receiver, so
/// keeping it never holds an encode open for a reader that has gone.
#[derive(Debug, Clone)]
pub struct OutputTap {
    counters: Arc<OutputCounters>,
}

impl OutputTap {
    /// What the output received so far.
    #[must_use]
    pub fn stats(&self) -> OutputStats {
        self.counters.stats()
    }

    /// How its queue ended; `None` while it runs, and for an output that
    /// left on its own.
    #[must_use]
    pub fn end(&self) -> Option<OutputEnd> {
        lock(&self.counters.end).clone()
    }
}

/// The encoder, making the next frame a keyframe when an output that
/// joined asked for one.
struct KeyframeOnRequest {
    encoder: Box<dyn VideoEncoder + Send>,
    wanted: Arc<AtomicBool>,
    requests: Arc<AtomicU64>,
}

impl EncodeSession for KeyframeOnRequest {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        if self.wanted.swap(false, Ordering::AcqRel) {
            self.encoder.request_keyframe();
            self.requests.fetch_add(1, Ordering::Relaxed);
        }
        VideoEncoder::feed(self.encoder.as_mut(), &input.frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        VideoEncoder::drain(self.encoder.as_mut(), out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        VideoEncoder::flush(self.encoder.as_mut(), out)
    }

    fn input_pts(&self, input: &CapturedVideoFrame) -> Option<Timestamp> {
        Some(input.frame.pts())
    }
}

/// One running encode and its outputs.
struct SharedEncode {
    profile: VideoProfile,
    codec_config: Option<Bytes>,
    fan: PacketFanOut,
    keyframe_requests: Arc<AtomicU64>,
    report: Mutex<Option<EncodeLoopReport>>,
}

/// One output's view of a shared video encode.
pub struct VideoSubscription {
    /// Encoded packets, from a keyframe on; closes after the last one.
    pub packets: Receiver<EncodedPacket>,
    /// Codec configuration record of the encode (`avcC`, `hvcC`, `av1C`).
    pub codec_config: Option<Bytes>,
    /// Whether this output joined an encode that was already running.
    pub shared: bool,
    /// Counters of the output and of its encode.
    pub handle: VideoOutputHandle,
}

impl std::fmt::Debug for VideoSubscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoSubscription")
            .field("shared", &self.shared)
            .field("handle", &self.handle)
            .finish_non_exhaustive()
    }
}

/// Counters of one output and of the encode it shares. Keep it after
/// handing the packet receiver to a consumer.
#[derive(Clone)]
pub struct VideoOutputHandle {
    tap: OutputTap,
    encode: Arc<SharedEncode>,
}

impl std::fmt::Debug for VideoOutputHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoOutputHandle")
            .field("stats", &self.stats())
            .field("outputs", &self.outputs())
            .finish_non_exhaustive()
    }
}

impl VideoOutputHandle {
    /// What this output received so far.
    #[must_use]
    pub fn stats(&self) -> OutputStats {
        self.tap.stats()
    }

    /// How this output's queue ended; see [`OutputTap::end`].
    #[must_use]
    pub fn end(&self) -> Option<OutputEnd> {
        self.tap.end()
    }

    /// The profile of the encode this output reads.
    #[must_use]
    pub fn profile(&self) -> &VideoProfile {
        &self.encode.profile
    }

    /// Packets the encode produced so far, for every output.
    #[must_use]
    pub fn encode_packets(&self) -> u64 {
        self.encode.fan.packets()
    }

    /// Outputs of the encode right now.
    #[must_use]
    pub fn outputs(&self) -> usize {
        self.encode.fan.outputs()
    }

    /// Keyframes asked of the encoder for outputs that joined it.
    #[must_use]
    pub fn keyframe_requests(&self) -> u64 {
        self.encode.keyframe_requests.load(Ordering::Relaxed)
    }

    /// What the encode loop did, once it has stopped.
    #[must_use]
    pub fn encode_report(&self) -> Option<EncodeLoopReport> {
        lock(&self.encode.report).clone()
    }
}

/// Runs one video encoder per distinct [`VideoProfile`] and shares its
/// packets between the outputs that name it.
pub struct VideoEncodeHub {
    encoding: Arc<dyn EncodingPort>,
    encodes: Mutex<HashMap<VideoProfile, Weak<SharedEncode>>>,
    /// The stall limit of every encode it starts.
    stall_limit: Option<Duration>,
}

impl std::fmt::Debug for VideoEncodeHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoEncodeHub")
            .field("encoders", &self.active_encoders())
            .finish_non_exhaustive()
    }
}

impl VideoEncodeHub {
    /// A hub that opens encoders through `encoding`.
    #[must_use]
    pub fn new(encoding: Arc<dyn EncodingPort>) -> Self {
        Self {
            encoding,
            encodes: Mutex::new(HashMap::new()),
            stall_limit: None,
        }
    }

    /// This hub with a stall limit on every encode it starts; see
    /// [`PacketFanOut::with_stall_limit`].
    #[must_use]
    pub fn with_stall_limit(mut self, limit: Duration) -> Self {
        self.stall_limit = Some(limit);
        self
    }

    /// Encoders running now.
    #[must_use]
    pub fn active_encoders(&self) -> usize {
        let mut encodes = lock(&self.encodes);
        encodes.retain(|_, encode| encode.strong_count() > 0);
        encodes
            .values()
            .filter_map(Weak::upgrade)
            .filter(|encode| !encode.fan.is_closed())
            .count()
    }

    fn running(&self, profile: &VideoProfile) -> Option<Arc<SharedEncode>> {
        lock(&self.encodes)
            .get(profile)
            .and_then(Weak::upgrade)
            .filter(|encode| !encode.fan.is_closed())
    }

    /// Subscribe an output to the encode of `profile`, starting it when
    /// none runs: `open_input` is then called for the pictures to encode
    /// and the encoder is opened through the encoding port. `capacity` is
    /// the output's packet queue.
    ///
    /// # Errors
    ///
    /// The encoder did not open, `open_input` failed, or a thread did not
    /// start.
    pub async fn subscribe<F>(
        &self,
        profile: VideoProfile,
        delivery: Delivery,
        capacity: usize,
        open_input: F,
    ) -> Result<VideoSubscription, EncoderError>
    where
        F: FnOnce() -> Result<VideoFrameReceiver, EncoderError>,
    {
        if let Some(encode) = self.running(&profile) {
            if let Some((packets, tap)) = encode.fan.join(delivery, capacity) {
                debug!(
                    codec = ?profile.codec,
                    rate = ?profile.rate_control.kind(),
                    "an output joined a shared video encoder"
                );
                return Ok(VideoSubscription {
                    packets,
                    codec_config: encode.codec_config.clone(),
                    shared: true,
                    handle: VideoOutputHandle { tap, encode },
                });
            }
        }
        let encoder = self
            .encoding
            .open_video_encoder(&profile.backend, profile.config())
            .await?;
        let frames = open_input()?;
        let fan = match self.stall_limit {
            Some(limit) => PacketFanOut::new().with_stall_limit(limit),
            None => PacketFanOut::new(),
        };
        let encode = Arc::new(SharedEncode {
            profile: profile.clone(),
            codec_config: encoder.codec_config(),
            fan,
            keyframe_requests: Arc::new(AtomicU64::new(0)),
            report: Mutex::new(None),
        });
        let (packets, tap) = encode
            .fan
            .join(delivery, capacity)
            .ok_or_else(|| EncoderError::InitializationFailed("encode closed at once".into()))?;
        let (internal_tx, internal_rx) = bounded(INTERNAL_QUEUE);
        let (canceller, token) = cancellation_pair();
        let thread_error = |error: std::io::Error| {
            EncoderError::InitializationFailed(format!("video encoder thread: {error}"))
        };
        let session = KeyframeOnRequest {
            encoder,
            wanted: encode.fan.keyframe_flag(),
            requests: Arc::clone(&encode.keyframe_requests),
        };
        let encode_thread = spawn_encode_loop(
            "openrecord-shared-video-encode",
            session,
            frames,
            internal_tx,
            token,
        )
        .map_err(thread_error)?;
        let fan_out = Arc::clone(&encode);
        std::thread::Builder::new()
            .name("openrecord-shared-video-fanout".into())
            .spawn(move || run_fan_out(&fan_out, internal_rx, encode_thread, canceller))
            .map_err(thread_error)?;
        lock(&self.encodes).insert(profile, Arc::downgrade(&encode));
        Ok(VideoSubscription {
            packets,
            codec_config: encode.codec_config.clone(),
            shared: false,
            handle: VideoOutputHandle { tap, encode },
        })
    }
}

/// Offer every packet of the encode to its outputs until the pictures end
/// or no output is left, then stop the encoder and close every queue,
/// telling each output still attached how the encode ended.
fn run_fan_out(
    encode: &SharedEncode,
    packets: Receiver<EncodedPacket>,
    encode_thread: JoinHandle<EncodeLoopReport>,
    canceller: Canceller,
) {
    let mut abandoned = false;
    for packet in &packets {
        if encode.fan.offer(&packet) == 0 {
            // Nobody reads any more: stop the encoder.
            abandoned = true;
            break;
        }
    }
    canceller.cancel();
    // The encode loop may be waiting for room in this queue.
    drop(packets);
    let end = if let Ok(report) = encode_thread.join() {
        debug!(abandoned, ?report, "shared video encoder stopped");
        let end = match &report.exit {
            EncodeLoopExit::InputClosed => Some(OutputEnd::Finished),
            EncodeLoopExit::Failed(error) => Some(OutputEnd::Encoder(error.clone())),
            // Nobody reads any more.
            EncodeLoopExit::OutputClosed | EncodeLoopExit::Cancelled => None,
        };
        *lock(&encode.report) = Some(report);
        end
    } else {
        warn!("shared video encode thread panicked");
        Some(OutputEnd::Encoder(EncoderError::BackendError {
            backend: encode.profile.backend.clone(),
            message: "the encode thread panicked".into(),
        }))
    };
    match end {
        Some(end) => encode.fan.close_with(&end),
        None => encode.fan.close(),
    }
}
