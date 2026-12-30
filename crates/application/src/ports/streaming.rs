//! Stream output ports (TASK.md section 9, ADR-0023).
//!
//! Two directions meet here:
//!
//! - **Driven.** A [`PublishTransport`] (implemented by a streaming
//!   adapter, such as RTMP/RTMPS in `openrecord-streaming`) opens one
//!   [`PublishConnection`] to one destination. The connection is
//!   synchronous: it runs on the worker thread that owns it and never
//!   needs an async runtime. Everything above one socket (queues, the
//!   congestion policy, reconnects, status) belongs to the application.
//! - **Driving.** A [`StreamStatusPort`] gives the UI a snapshot of every
//!   destination that it can read without waiting, plus a bounded event
//!   channel.
//!
//! # Failures carry no text
//!
//! A [`PublishError`] holds a [`StreamFailure`] and a [`Retry`] hint and
//! nothing else. Server messages, socket error texts, URLs and stream
//! names never reach a failure, so a failure can be logged and shown as
//! it is (ADR-0014: a stream key pasted into a URL path cannot be told
//! apart from the path).
//!
//! # Framing contract for video encoders
//!
//! Each packet says how it is framed (`EncodedPacket::framing`): H.264
//! and HEVC NAL units behind Annex B start codes or behind 4-byte lengths
//! (ADR-0051). [`VideoTrackInfo::nal_framing`] says how to read the
//! length size of the decoder configuration: rewritten to 4 bytes for an
//! Annex B encoder, which may declare any size, and required to be 4 bytes
//! for a length-prefixed one. [`VideoTrackInfo::decoder_config`] is the
//! `avcC`, `hvcC` or `av1C` record that `VideoEncoder::codec_config`
//! already documents.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use crossbeam_channel::Receiver;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::{DestinationState, Protocol};
use openrecord_media_core::FrameRate;

use crate::cancellation::{cancellation_pair, CancellationToken, Canceller};
use crate::ports::encoding::{AudioCodec, EncodedPacket, VideoCodec};
use crate::services::destinations::PublishTarget;

// ---------------------------------------------------------------------------
// Stream layout and packets
// ---------------------------------------------------------------------------

/// How an H.264 or HEVC encoder delimits NAL units, which says what the
/// length size of its decoder configuration record means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NalFraming {
    /// Annex B start codes (`00 00 01` or `00 00 00 01`); the record's
    /// length size is not used and may be anything.
    AnnexB,
    /// Big-endian 4-byte length prefixes, which the record declares
    /// (`lengthSizeMinusOne` 3).
    LengthPrefixed,
}

/// The video track of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoTrackInfo {
    /// Codec of every video packet.
    pub codec: VideoCodec,
    /// Encoded width in pixels.
    pub width: u32,
    /// Encoded height in pixels.
    pub height: u32,
    /// Nominal frame rate.
    pub frame_rate: FrameRate,
    /// Target bitrate, when the encoder has one.
    pub bitrate_kbps: Option<u32>,
    /// Decoder configuration record: `avcC` for H.264, `hvcC` for HEVC,
    /// `av1C` for AV1 (its `configOBUs` may be empty).
    pub decoder_config: Bytes,
    /// Framing of the H.264 or HEVC encoder, for its decoder configuration;
    /// ignored for other codecs. Each packet carries its own framing.
    pub nal_framing: NalFraming,
}

/// One audio track of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrackInfo {
    /// Codec of every packet of the track.
    pub codec: AudioCodec,
    /// Sample rate in Hertz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u8,
    /// Target bitrate in kilobits per second.
    pub bitrate_kbps: u32,
    /// Decoder configuration record: the `AudioSpecificConfig` for AAC.
    pub decoder_config: Bytes,
}

/// Every track of a stream, fixed for the whole stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamLayout {
    /// The video track.
    pub video: VideoTrackInfo,
    /// Audio tracks, addressed by their index in [`Track::Audio`].
    pub audio: Vec<AudioTrackInfo>,
}

/// Why a [`StreamLayout`] cannot be streamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutProblem {
    /// The video width or height is zero.
    EmptyVideoFrame,
    /// The frame rate has a zero term.
    InvalidFrameRate,
    /// An audio track has a zero sample rate or no channel.
    InvalidAudioFormat,
    /// More audio tracks than [`Track::Audio`] can address.
    TooManyAudioTracks,
}

impl fmt::Display for LayoutProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyVideoFrame => "the video width or height is zero",
            Self::InvalidFrameRate => "the video frame rate is not valid",
            Self::InvalidAudioFormat => "an audio track has no sample rate or no channel",
            Self::TooManyAudioTracks => "a stream carries at most 256 audio tracks",
        })
    }
}

impl StreamLayout {
    /// Check the parts of the layout that do not depend on a protocol.
    pub fn validate(&self) -> Result<(), LayoutProblem> {
        if self.video.width == 0 || self.video.height == 0 {
            return Err(LayoutProblem::EmptyVideoFrame);
        }
        if !self.video.frame_rate.is_valid() {
            return Err(LayoutProblem::InvalidFrameRate);
        }
        if self.audio.len() > usize::from(u8::MAX) + 1 {
            return Err(LayoutProblem::TooManyAudioTracks);
        }
        if self
            .audio
            .iter()
            .any(|track| track.sample_rate == 0 || track.channels == 0)
        {
            return Err(LayoutProblem::InvalidAudioFormat);
        }
        Ok(())
    }
}

/// Which track a packet belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Track {
    /// The video track.
    Video,
    /// The audio track at this index of [`StreamLayout::audio`].
    Audio(u8),
}

/// One encoded packet on its way to the destinations.
#[derive(Debug, Clone)]
pub struct StreamPacket {
    /// Track of the packet.
    pub track: Track,
    /// The packet; its payload is shared, never copied, between
    /// destinations.
    pub packet: EncodedPacket,
    /// Whether no other frame references this one, so it may be dropped
    /// alone under congestion. Encoders that cannot tell leave it `false`.
    pub disposable: bool,
}

impl StreamPacket {
    /// A video packet that other frames may reference.
    #[must_use]
    pub fn video(packet: EncodedPacket) -> Self {
        Self {
            track: Track::Video,
            packet,
            disposable: false,
        }
    }

    /// A packet of audio track `index`.
    #[must_use]
    pub fn audio(index: u8, packet: EncodedPacket) -> Self {
        Self {
            track: Track::Audio(index),
            packet,
            disposable: false,
        }
    }

    /// Whether this is a video keyframe, where a decoder can start.
    #[must_use]
    pub fn is_video_keyframe(&self) -> bool {
        self.track == Track::Video && self.packet.is_keyframe
    }
}

/// What a transport can carry over one protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransportCaps {
    /// Video codecs the transport can publish.
    pub video: &'static [VideoCodec],
    /// Audio codecs the transport can publish.
    pub audio: &'static [AudioCodec],
    /// Audio tracks the transport carries; later tracks are not sent.
    pub max_audio_tracks: u8,
}

impl TransportCaps {
    /// Whether `codec` can be published.
    #[must_use]
    pub fn supports_video(&self, codec: VideoCodec) -> bool {
        self.video.contains(&codec)
    }

    /// Whether `codec` can be published.
    #[must_use]
    pub fn supports_audio(&self, codec: AudioCodec) -> bool {
        self.audio.contains(&codec)
    }

    /// How many audio tracks of `layout` the transport carries: the first
    /// ones, up to [`Self::max_audio_tracks`].
    #[must_use]
    pub fn carried_audio_tracks(&self, layout: &StreamLayout) -> usize {
        layout.audio.len().min(usize::from(self.max_audio_tracks))
    }

    /// Whether `track` is one the transport carries for `layout`.
    #[must_use]
    pub fn carries(&self, layout: &StreamLayout, track: Track) -> bool {
        match track {
            Track::Video => true,
            Track::Audio(index) => usize::from(index) < self.carried_audio_tracks(layout),
        }
    }

    /// Check the codecs of the video track and of every carried audio
    /// track. Audio tracks past the carried ones are ignored.
    pub fn check(&self, layout: &StreamLayout) -> Result<(), StreamFailure> {
        if !self.supports_video(layout.video.codec) {
            return Err(StreamFailure::UnsupportedCodec);
        }
        let carried = self.carried_audio_tracks(layout);
        let mut refused = layout.audio[..carried]
            .iter()
            .map(|track| track.codec)
            .filter(|codec| !self.supports_audio(*codec));
        match refused.next() {
            None => {}
            // The pipeline encodes a stream in AAC wherever it can
            // (ADR-0424).
            Some(AudioCodec::Opus) if self.supports_audio(AudioCodec::Aac) => {
                return Err(StreamFailure::NoAacEncoder);
            }
            Some(_) => return Err(StreamFailure::UnsupportedCodec),
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Failures
// ---------------------------------------------------------------------------

/// Why a destination could not publish. Each value has a fixed text; no
/// value carries data from the network, a URL or a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamFailure {
    /// The destination has no usable server URL or stream key.
    NotConfigured,
    /// No transport is available for the destination's protocol.
    UnsupportedProtocol,
    /// The protocol cannot carry the stream's codecs.
    UnsupportedCodec,
    /// The protocol takes its sound in AAC, and this computer has no AAC
    /// encoder.
    NoAacEncoder,
    /// The server URL does not fit the protocol.
    InvalidServerUrl,
    /// The server name could not be resolved.
    HostNotFound,
    /// The server refused the connection or could not be reached.
    ConnectionRefused,
    /// The server did not answer in time.
    TimedOut,
    /// The connection was closed or reset.
    ConnectionLost,
    /// The network did not accept data for too long.
    Stalled,
    /// The server certificate failed verification.
    Certificate,
    /// The TLS session failed for another reason.
    Tls,
    /// The protocol handshake failed.
    Handshake,
    /// The server rejected the connection or the stream.
    Rejected,
    /// The server broke the protocol.
    Protocol,
    /// The plugin that takes the stream does not run.
    PluginNotRunning,
    /// The plugin took nothing for too long.
    PluginBehind,
    /// The plugin does not take streams, or takes another channel's.
    PluginRefused,
    /// A bug or an unexpected state in Open Record.
    Internal,
}

impl StreamFailure {
    /// Every value, for exhaustive tests and documentation.
    pub const ALL: [Self; 19] = [
        Self::NotConfigured,
        Self::UnsupportedProtocol,
        Self::UnsupportedCodec,
        Self::NoAacEncoder,
        Self::InvalidServerUrl,
        Self::HostNotFound,
        Self::ConnectionRefused,
        Self::TimedOut,
        Self::ConnectionLost,
        Self::Stalled,
        Self::Certificate,
        Self::Tls,
        Self::Handshake,
        Self::Rejected,
        Self::Protocol,
        Self::PluginNotRunning,
        Self::PluginBehind,
        Self::PluginRefused,
        Self::Internal,
    ];

    /// The fixed text shown for this failure.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotConfigured => "the destination has no usable server URL or stream key",
            Self::UnsupportedProtocol => "this protocol is not supported yet",
            Self::UnsupportedCodec => "the protocol cannot carry the stream's codecs",
            Self::NoAacEncoder => "this computer has no AAC encoder for the sound",
            Self::InvalidServerUrl => "the server URL is not valid for this protocol",
            Self::HostNotFound => "the server name could not be resolved",
            Self::ConnectionRefused => "the server refused the connection or could not be reached",
            Self::TimedOut => "the server did not answer in time",
            Self::ConnectionLost => "the connection was lost",
            Self::Stalled => "the network stopped accepting data",
            Self::Certificate => "the server certificate could not be verified",
            Self::Tls => "the secure connection failed",
            Self::Handshake => "the server did not complete the protocol handshake",
            Self::Rejected => "the server rejected the stream; check the stream key",
            Self::Protocol => "the server sent data that breaks the protocol",
            Self::PluginNotRunning => "the plugin is not running",
            Self::PluginBehind => "the plugin does not keep up with the stream",
            Self::PluginRefused => {
                "the plugin may not take the stream, or already takes another channel's"
            }
            Self::Internal => "an internal error stopped the stream",
        }
    }
}

impl fmt::Display for StreamFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Whether trying again may help.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Retry {
    /// A new connection may succeed.
    Allowed,
    /// The same attempt would fail the same way.
    Never,
}

/// A failure of a [`PublishTransport`] or a [`PublishConnection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublishError {
    /// What went wrong.
    pub failure: StreamFailure,
    /// Whether a new connection may succeed.
    pub retry: Retry,
}

impl PublishError {
    /// A failure with an explicit retry hint.
    #[must_use]
    pub const fn new(failure: StreamFailure, retry: Retry) -> Self {
        Self { failure, retry }
    }

    /// A failure a new connection may overcome.
    #[must_use]
    pub const fn retryable(failure: StreamFailure) -> Self {
        Self::new(failure, Retry::Allowed)
    }

    /// A failure a new connection would repeat.
    #[must_use]
    pub const fn fatal(failure: StreamFailure) -> Self {
        Self::new(failure, Retry::Never)
    }

    /// Whether a new connection may succeed.
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self.retry, Retry::Allowed)
    }
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.failure, f)
    }
}

impl std::error::Error for PublishError {}

// ---------------------------------------------------------------------------
// Abort
// ---------------------------------------------------------------------------

/// Something that makes a blocked operation return, such as a socket
/// shutdown.
pub trait Interrupt: Send + Sync {
    /// Make every blocked operation of the owner return soon. Called at
    /// most once per registration, from any thread.
    fn interrupt(&self);
}

/// Stops one destination's connection attempt or connection from another
/// thread.
///
/// The worker that owns a connection hands the signal to
/// [`PublishTransport::connect`]; the adapter checks
/// [`Self::is_aborted`] between steps and may
/// [`register`](Self::register) an [`Interrupt`] for the operation it is
/// blocked in. [`Self::abort`] calls the registered interrupt; registering
/// after an abort interrupts at once. Clones share the same state.
#[derive(Clone)]
pub struct AbortSignal {
    shared: Arc<AbortShared>,
}

struct AbortShared {
    token: CancellationToken,
    state: Mutex<AbortState>,
}

struct AbortState {
    /// `None` once aborted.
    canceller: Option<Canceller>,
    interrupt: Option<(u64, Arc<dyn Interrupt>)>,
    next_registration: u64,
}

impl AbortSignal {
    /// A signal that has not been aborted.
    #[must_use]
    pub fn new() -> Self {
        let (canceller, token) = cancellation_pair();
        Self {
            shared: Arc::new(AbortShared {
                token,
                state: Mutex::new(AbortState {
                    canceller: Some(canceller),
                    interrupt: None,
                    next_registration: 0,
                }),
            }),
        }
    }

    /// Abort: cancel the token and call the registered interrupt, if any.
    /// Aborting again does nothing.
    pub fn abort(&self) {
        let (canceller, interrupt) = {
            let mut state = self.state();
            (state.canceller.take(), state.interrupt.take())
        };
        if let Some(canceller) = canceller {
            canceller.cancel();
        }
        if let Some((_, interrupt)) = interrupt {
            interrupt.interrupt();
        }
    }

    /// Whether [`Self::abort`] was called.
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.shared.token.is_cancelled()
    }

    /// Token cancelled by [`Self::abort`], for waits in
    /// `crossbeam_channel::select!`.
    #[must_use]
    pub fn token(&self) -> &CancellationToken {
        &self.shared.token
    }

    /// Register `interrupt` until the returned guard is dropped. It
    /// replaces any interrupt registered before. When the signal is
    /// already aborted, `interrupt` is called at once.
    pub fn register(&self, interrupt: Arc<dyn Interrupt>) -> InterruptRegistration {
        let mut state = self.state();
        let id = state.next_registration;
        state.next_registration = id.wrapping_add(1);
        if state.canceller.is_none() {
            drop(state);
            interrupt.interrupt();
        } else {
            let previous = state.interrupt.replace((id, interrupt));
            drop(state);
            drop(previous);
        }
        InterruptRegistration {
            signal: self.clone(),
            id,
        }
    }

    fn state(&self) -> MutexGuard<'_, AbortState> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for AbortSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AbortSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AbortSignal")
            .field("aborted", &self.is_aborted())
            .finish()
    }
}

/// Keeps an [`Interrupt`] registered with an [`AbortSignal`]; dropping it
/// unregisters the interrupt and releases what it holds.
pub struct InterruptRegistration {
    signal: AbortSignal,
    id: u64,
}

impl Drop for InterruptRegistration {
    fn drop(&mut self) {
        let removed = {
            let mut state = self.signal.state();
            match &state.interrupt {
                Some((id, _)) if *id == self.id => state.interrupt.take(),
                _ => None,
            }
        };
        drop(removed);
    }
}

impl fmt::Debug for InterruptRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InterruptRegistration")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

// ---------------------------------------------------------------------------
// Driven port: transports and connections
// ---------------------------------------------------------------------------

/// Opens publishing connections over one or more protocols. Implemented
/// by streaming adapters.
pub trait PublishTransport: Send + Sync + fmt::Debug {
    /// What the transport can carry over `protocol`, or `None` when it
    /// does not implement the protocol.
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps>;

    /// What the transport can carry to `target`. By default what it
    /// carries over the target's protocol; a transport whose reach
    /// depends on the platform behind the target narrows or widens it
    /// here, as RTMP does for the audio tracks a platform takes
    /// (ADR-0181). The streaming service plans each destination with this.
    fn target_capabilities(&self, target: &PublishTarget) -> Option<TransportCaps> {
        self.capabilities(target.protocol)
    }

    /// Connect to `target` and complete the protocol's setup, so the
    /// returned connection is ready for media. Blocks the calling thread;
    /// returns early with an error once `abort` is aborted.
    ///
    /// Fails without any network I/O for a protocol or codec the
    /// transport does not support and for a URL it cannot use.
    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError>;
}

/// One live publishing connection, owned and driven by one thread.
///
/// The first packet given to [`Self::send`] on a new connection should be
/// a video keyframe; a connection skips earlier packets.
pub trait PublishConnection: Send + fmt::Debug {
    /// Send one packet. Also handles messages the server sent since the
    /// last call. Blocks while the network does not accept data, up to
    /// the transport's stall timeout.
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError>;

    /// Handle messages the server sent, without blocking. Call it when no
    /// packet was sent for a while (every 100 ms is enough).
    fn service(&mut self) -> Result<(), PublishError>;

    /// Unpublish and close the connection cleanly.
    fn finish(self: Box<Self>) -> Result<(), PublishError>;

    /// Bytes of protocol payload written since the connection opened,
    /// excluding any TLS overhead.
    fn bytes_sent(&self) -> u64;

    /// Whether the receiver asked for a keyframe since the last call,
    /// because it lost a picture or someone began to watch (WebRTC,
    /// ADR-0312). The encoder is shared, so a connection answers `true`
    /// once every few seconds at most. Protocols that never ask keep this
    /// default.
    fn take_keyframe_request(&mut self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Driving port: status
// ---------------------------------------------------------------------------

/// Live state of one destination, with what the UI shows for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    /// Not started.
    Idle,
    /// First connection in progress.
    Connecting,
    /// Publishing.
    Live {
        /// Bitrate measured over the last update interval.
        bitrate_kbps: u32,
        /// Video frames dropped by the congestion policy so far.
        dropped_frames: u64,
        /// Whether the destination is dropping frames right now.
        congested: bool,
    },
    /// Waiting before a reconnection attempt.
    Reconnecting {
        /// 1-based attempt number.
        attempt: u32,
        /// Delay before the attempt starts.
        next_delay: Duration,
        /// Why the previous connection ended.
        reason: StreamFailure,
    },
    /// Draining and closing.
    Stopping,
    /// Closed on request. Terminal.
    Stopped,
    /// Gave up. Terminal.
    Failed {
        /// The last failure.
        reason: StreamFailure,
    },
}

impl LinkStatus {
    /// The domain lifecycle state this status belongs to.
    #[must_use]
    pub const fn state(self) -> DestinationState {
        match self {
            Self::Idle => DestinationState::Idle,
            Self::Connecting => DestinationState::Connecting,
            Self::Live { .. } => DestinationState::Live,
            Self::Reconnecting { attempt, .. } => DestinationState::Reconnecting { attempt },
            Self::Stopping => DestinationState::Stopping,
            Self::Stopped => DestinationState::Stopped,
            Self::Failed { .. } => DestinationState::Failed,
        }
    }

    /// The failure behind a reconnection or a failed state.
    #[must_use]
    pub const fn reason(self) -> Option<StreamFailure> {
        match self {
            Self::Reconnecting { reason, .. } | Self::Failed { reason } => Some(reason),
            _ => None,
        }
    }
}

/// Counters of one destination since its stream started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct OutputCounters {
    /// Protocol payload bytes written, over every connection.
    pub bytes_sent: u64,
    /// Video frames sent.
    pub video_frames_sent: u64,
    /// Audio packets sent.
    pub audio_packets_sent: u64,
    /// Disposable video frames dropped under congestion.
    pub dropped_disposable: u64,
    /// Video frames dropped with the rest of their group of pictures, or
    /// while waiting for a keyframe after the queue was cleared.
    pub dropped_gop: u64,
    /// Audio packets dropped when the queue was cleared because it held
    /// too many bytes, or while waiting for the next keyframe after that.
    /// The congestion policy never drops audio alone.
    pub dropped_audio: u64,
    /// Packets discarded while the destination was not live: connecting,
    /// reconnecting, stopped or failed, waiting for the first keyframe of
    /// a new connection, or still queued when a connection was lost.
    pub discarded_offline: u64,
    /// Packets refused as invalid (unknown track, time going backwards).
    pub rejected: u64,
    /// Times the congestion policy started dropping, including each time
    /// the queue was cleared for holding too many bytes.
    pub congestion_events: u64,
    /// Successful reconnections.
    pub reconnects: u64,
    /// Media duration waiting in the queue, in milliseconds.
    pub queued_ms: u64,
    /// Bytes waiting in the queue.
    pub queued_bytes: u64,
}

impl OutputCounters {
    /// Video frames dropped by the congestion policy.
    #[must_use]
    pub const fn dropped_frames(&self) -> u64 {
        self.dropped_disposable.saturating_add(self.dropped_gop)
    }
}

/// Status and counters of one destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinationStatus {
    /// The destination.
    pub destination: DestinationId,
    /// Its live state.
    pub status: LinkStatus,
    /// Its counters.
    pub counters: OutputCounters,
    /// How long its current connection has been publishing, read when
    /// the status was taken; `None` unless [`LinkStatus::Live`]. A
    /// reconnection starts it again.
    pub live_for: Option<Duration>,
}

/// Read side of the stream output, for the UI. Never blocks on a worker.
pub trait StreamStatusPort: Send + Sync {
    /// The latest status of every destination of the current or last
    /// stream, in the user's order.
    fn statuses(&self) -> Vec<DestinationStatus>;

    /// A bounded channel of status updates. Updates are dropped when the
    /// receiver falls behind; [`Self::statuses`] always has the latest.
    fn subscribe(&self) -> Receiver<DestinationStatus>;
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::ports::encoding::PacketFraming;

    #[derive(Default)]
    struct CountingInterrupt(AtomicUsize);

    impl Interrupt for CountingInterrupt {
        fn interrupt(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl CountingInterrupt {
        fn count(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn layout(video: VideoCodec, audio: &[AudioCodec]) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec: video,
                width: 1280,
                height: 720,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: Some(4_000),
                decoder_config: Bytes::from_static(&[1, 2, 3]),
                nal_framing: NalFraming::AnnexB,
            },
            audio: audio
                .iter()
                .map(|&codec| AudioTrackInfo {
                    codec,
                    sample_rate: 48_000,
                    channels: 2,
                    bitrate_kbps: 160,
                    decoder_config: Bytes::from_static(&[0x11, 0x90]),
                })
                .collect(),
        }
    }

    const RTMP_LIKE: TransportCaps = TransportCaps {
        video: &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1],
        audio: &[AudioCodec::Aac],
        max_audio_tracks: 1,
    };

    #[test]
    fn every_failure_has_a_fixed_distinct_text() {
        let mut seen = HashSet::new();
        for failure in StreamFailure::ALL {
            let text = failure.to_string();
            assert_eq!(text, failure.message());
            assert_ne!(text, "");
            assert!(!text.contains('{'), "{failure:?} looks like a template");
            assert!(seen.insert(text), "{failure:?} repeats another text");
            let error = PublishError::fatal(failure);
            assert_eq!(error.to_string(), failure.message());
        }
        assert_eq!(seen.len(), 19);
    }

    #[test]
    fn retry_hints_are_kept() {
        assert!(PublishError::retryable(StreamFailure::TimedOut).is_retryable());
        assert!(!PublishError::fatal(StreamFailure::Certificate).is_retryable());
        assert_eq!(
            PublishError::new(StreamFailure::Rejected, Retry::Never),
            PublishError::fatal(StreamFailure::Rejected)
        );
    }

    #[test]
    fn link_statuses_map_to_domain_states() {
        let cases = [
            (LinkStatus::Idle, DestinationState::Idle),
            (LinkStatus::Connecting, DestinationState::Connecting),
            (
                LinkStatus::Live {
                    bitrate_kbps: 6_000,
                    dropped_frames: 3,
                    congested: true,
                },
                DestinationState::Live,
            ),
            (
                LinkStatus::Reconnecting {
                    attempt: 4,
                    next_delay: Duration::from_secs(8),
                    reason: StreamFailure::Stalled,
                },
                DestinationState::Reconnecting { attempt: 4 },
            ),
            (LinkStatus::Stopping, DestinationState::Stopping),
            (LinkStatus::Stopped, DestinationState::Stopped),
            (
                LinkStatus::Failed {
                    reason: StreamFailure::Rejected,
                },
                DestinationState::Failed,
            ),
        ];
        for (status, state) in cases {
            assert_eq!(status.state(), state, "{status:?}");
        }
        assert_eq!(
            LinkStatus::Live {
                bitrate_kbps: 0,
                dropped_frames: 0,
                congested: false
            }
            .reason(),
            None
        );
        assert_eq!(
            LinkStatus::Failed {
                reason: StreamFailure::Tls
            }
            .reason(),
            Some(StreamFailure::Tls)
        );
    }

    #[test]
    fn dropped_frames_sum_the_video_drops() {
        let counters = OutputCounters {
            dropped_disposable: 4,
            dropped_gop: 30,
            discarded_offline: 100,
            ..OutputCounters::default()
        };
        assert_eq!(counters.dropped_frames(), 34);
    }

    #[test]
    fn abort_calls_the_registered_interrupt_once() {
        let signal = AbortSignal::new();
        let interrupt = Arc::new(CountingInterrupt::default());
        let _registration = signal.register(interrupt.clone());
        assert!(!signal.is_aborted());
        assert_eq!(interrupt.count(), 0);
        signal.abort();
        assert!(signal.is_aborted());
        assert!(signal.token().is_cancelled());
        assert_eq!(interrupt.count(), 1);
        signal.abort();
        assert_eq!(interrupt.count(), 1);
    }

    #[test]
    fn registering_after_an_abort_interrupts_at_once() {
        let signal = AbortSignal::new();
        signal.clone().abort();
        let interrupt = Arc::new(CountingInterrupt::default());
        let _registration = signal.register(interrupt.clone());
        assert_eq!(interrupt.count(), 1);
    }

    #[test]
    fn dropping_a_registration_releases_the_interrupt() {
        let signal = AbortSignal::new();
        let first = Arc::new(CountingInterrupt::default());
        let registration = signal.register(first.clone());
        assert_eq!(Arc::strong_count(&first), 2);
        drop(registration);
        assert_eq!(Arc::strong_count(&first), 1);
        signal.abort();
        assert_eq!(first.count(), 0);
    }

    #[test]
    fn a_stale_registration_does_not_remove_its_replacement() {
        let signal = AbortSignal::new();
        let first = Arc::new(CountingInterrupt::default());
        let second = Arc::new(CountingInterrupt::default());
        let stale = signal.register(first.clone());
        let _current = signal.register(second.clone());
        assert_eq!(
            Arc::strong_count(&first),
            1,
            "replaced interrupts are released"
        );
        drop(stale);
        signal.abort();
        assert_eq!(first.count(), 0);
        assert_eq!(second.count(), 1);
    }

    #[test]
    fn caps_check_codecs_and_carried_audio_tracks() {
        assert_eq!(
            RTMP_LIKE.check(&layout(VideoCodec::H264, &[AudioCodec::Aac])),
            Ok(())
        );
        assert_eq!(RTMP_LIKE.check(&layout(VideoCodec::Av1, &[])), Ok(()));
        assert_eq!(
            RTMP_LIKE.check(&layout(VideoCodec::Vp9, &[AudioCodec::Aac])),
            Err(StreamFailure::UnsupportedCodec)
        );
        assert_eq!(
            RTMP_LIKE.check(&layout(VideoCodec::H264, &[AudioCodec::Opus])),
            Err(StreamFailure::NoAacEncoder)
        );
        // A second track is not carried, so its codec does not matter.
        let two = layout(VideoCodec::Hevc, &[AudioCodec::Aac, AudioCodec::Opus]);
        assert_eq!(RTMP_LIKE.check(&two), Ok(()));
        assert_eq!(RTMP_LIKE.carried_audio_tracks(&two), 1);
        assert!(RTMP_LIKE.carries(&two, Track::Video));
        assert!(RTMP_LIKE.carries(&two, Track::Audio(0)));
        assert!(!RTMP_LIKE.carries(&two, Track::Audio(1)));
        assert!(!RTMP_LIKE.carries(&layout(VideoCodec::H264, &[]), Track::Audio(0)));
    }

    #[test]
    fn layouts_are_validated() {
        assert_eq!(
            layout(VideoCodec::H264, &[AudioCodec::Aac]).validate(),
            Ok(())
        );
        let mut empty = layout(VideoCodec::H264, &[]);
        empty.video.height = 0;
        assert_eq!(empty.validate(), Err(LayoutProblem::EmptyVideoFrame));
        let mut rate = layout(VideoCodec::H264, &[]);
        rate.video.frame_rate = FrameRate { num: 30, den: 0 };
        assert_eq!(rate.validate(), Err(LayoutProblem::InvalidFrameRate));
        let mut silent = layout(VideoCodec::H264, &[AudioCodec::Aac]);
        silent.audio[0].channels = 0;
        assert_eq!(silent.validate(), Err(LayoutProblem::InvalidAudioFormat));
        let many = layout(VideoCodec::H264, &[AudioCodec::Aac; 257]);
        assert_eq!(many.validate(), Err(LayoutProblem::TooManyAudioTracks));
        assert_eq!(
            layout(VideoCodec::H264, &[AudioCodec::Aac; 256]).validate(),
            Ok(())
        );
    }

    #[test]
    fn packets_know_their_track() {
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from_static(&[0, 0, 0, 1, 0x65]),
            pts: Timestamp::new(0, 1_000),
            dts: Timestamp::new(0, 1_000),
            is_keyframe: true,
        };
        assert!(StreamPacket::video(packet.clone()).is_video_keyframe());
        let audio = StreamPacket::audio(0, packet);
        assert_eq!(audio.track, Track::Audio(0));
        assert!(!audio.is_video_keyframe());
    }
}
