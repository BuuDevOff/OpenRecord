//! Audio tracks of a recording (ADR-0022).
//!
//! Each recorded track reads an engine tap ([`TapId::Track`]), is trimmed
//! to the video's timeline by the *gate* thread and encoded through the
//! [`AudioEncodeHub`](crate::services::audio_encode_hub::AudioEncodeHub).
//!
//! Sample-accurate start and end: the video encode loop runs behind an
//! [`OriginProbe`], which reports the time of the first frame it feeds
//! (`T0`, the file's presentation origin) and, when it flushes, the end
//! of the last frame (`E`). The gate holds tap blocks until `T0` is
//! known, drops what lies before it, cuts the block that contains it at
//! the exact sample, forwards everything up to `E`, cuts there too and
//! closes the track. Tap blocks are stamped on the same media clock as
//! the video (ADR-0007, ADR-0019), so the first audio sample of every
//! track is presented with the first video frame and every track ends
//! with the last one.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Select, Sender};
use openrecord_domain::audio_routing::{AudioCodecChoice, MixRef, ValidatedRouting};
use openrecord_media_core::{AudioFrame, ChannelLayout, FrameRate, SampleFormat, Timestamp};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::audio_engine::{AudioEnginePort, TapConfig, TapId, ENGINE_SAMPLE_RATE};
use crate::ports::capture::{CapturedAudioFrame, CapturedVideoFrame};
use crate::ports::encoding::{
    AudioCodec, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
};
use crate::ports::muxing::AudioTrackConfig;
use crate::services::audio_encode_hub::{
    AudioEncodeHub, AudioStreamHandle, AudioStreamKey, Delivery,
};
use crate::services::encode_loop::{EncodeLoopExit, EncodeLoopReport, EncodeSession};
use crate::services::pause::PauseTimeline;
use crate::services::recording::RecordingError;

mod lossless;
mod on_demand;
mod track_layouts;

use on_demand::{in_layout, JoinedTrack, JoinedTracks, OpenedTrack};
pub(crate) use on_demand::{JoinedPackets, LateTracks};

pub use lossless::port_codec;

/// Samples per channel of an AAC-LC packet.
pub const AAC_FRAME_SAMPLES: u32 = 1024;

/// Bitrate of a streamed mix that is not a recorded track, in kbps.
pub const STREAM_BITRATE_KBPS: u32 = 160;

/// Most audio tracks in a recording (ADR-0022): the routing limit.
pub const MAX_RECORDED_AUDIO_TRACKS: usize = 32;

/// One recorded audio track.
#[derive(Debug, Clone)]
pub struct AudioTrackPlan {
    /// The engine tap the track reads.
    pub tap: TapId,
    /// Track name written to the container.
    pub name: String,
    /// ISO 639-2/T language code.
    pub language: [u8; 3],
    /// Whether players select this track by default.
    pub default: bool,
    /// Encoder settings.
    pub encoder: AudioEncoderConfig,
    /// Samples per channel in one encoded packet.
    pub frame_samples: u32,
}

impl AudioTrackPlan {
    /// Whether a stream can carry this track's packets: AAC, mono or
    /// stereo. An Opus or lossless track is recorded only; a stream that
    /// reads its mix gets an AAC track of its own.
    #[must_use]
    pub fn streamable(&self) -> bool {
        self.encoder.codec == AudioCodec::Aac && (1..=2).contains(&self.encoder.channels)
    }
}

/// The audio side of a recording.
#[derive(Debug, Clone)]
pub struct AudioRecordingPlan {
    /// Audio encoder backend of the AAC tracks.
    pub backend: BackendId,
    /// Backends of the Opus, FLAC and PCM tracks, by the tap each reads: a
    /// lossless backend names its sample format (ADR-0226). A routing
    /// records a track once and a stream's own tracks are AAC, so the tap
    /// names the track ([`backend_of`](Self::backend_of)).
    pub track_backends: Vec<(TapId, BackendId)>,
    /// Backend of the Opus tracks a stream has for destinations that take
    /// no AAC (ADR-0312); `None` without such a track.
    pub opus_backend: Option<BackendId>,
    /// Tracks, in file order (after the video track).
    pub tracks: Vec<AudioTrackPlan>,
    /// Tap settings.
    pub tap: TapConfig,
    /// Engine blocks the gate may queue for each encoder.
    pub encoder_queue_blocks: usize,
    /// Packets each audio track may queue for the muxer.
    pub packet_queue_capacity: usize,
    /// Engine blocks held per track while the video catches up (audio is
    /// forwarded only as far as the video has been fed, so it can be cut
    /// at the video's last frame). Beyond it, before the first video
    /// frame the oldest block is dropped; after it, the oldest block is
    /// forwarded anyway and the end may no longer be cut to the sample.
    /// Both are counted.
    pub hold_blocks: usize,
    /// After the video ended, how long the gate waits for the audio that
    /// reaches the video's end before it closes the tracks anyway.
    pub end_grace: Duration,
}

impl AudioRecordingPlan {
    /// Default queue sizes and timings for `tracks` encoded by `backend`.
    #[must_use]
    pub fn new(backend: BackendId, tracks: Vec<AudioTrackPlan>) -> Self {
        Self {
            backend,
            track_backends: Vec::new(),
            opus_backend: None,
            tracks,
            tap: TapConfig::default(),
            encoder_queue_blocks: 50,
            packet_queue_capacity: 64,
            hold_blocks: 1000,
            end_grace: Duration::from_secs(2),
        }
    }

    /// The recorded tracks of a validated routing document, in their
    /// route order, encoded by `backend` at the engine rate with each
    /// track's layout and bitrate. The default playback track is the
    /// default; without one, the first.
    ///
    /// Each track's layout is read here, once: it is the track's channel
    /// count in the file for the whole recording (ADR-0138). A layout
    /// changed while the recording runs reaches the next recording; until
    /// then the track's tap keeps the layout it opened with.
    ///
    /// Fails on a codec this layer does not know, and on an Opus, FLAC or
    /// PCM track: [`from_routing_with`](Self::from_routing_with) takes them. A
    /// track the encoder cannot take (a 7.1 track, a bitrate that does
    /// not suit its layout) is planned as it is and refused by
    /// [`validate`](Self::validate), so a plan that keeps only the
    /// streamed mix still starts.
    pub fn from_routing(routing: &ValidatedRouting, backend: BackendId) -> Result<Self, String> {
        Self::from_routing_with(routing, backend, &|_, _| None)
    }

    /// [`from_routing`](Self::from_routing) with Opus, FLAC and PCM tracks
    /// (ADR-0226, ADR-0310): `backends` gives the backend that encodes a
    /// codec in samples of the given bits (16, 24, or 32 for float PCM; 0
    /// for Opus, which has none) and the samples per channel of its
    /// packets, `None` when there is none. Which container takes them is
    /// checked when the recording starts (ADR-0070).
    pub fn from_routing_with(
        routing: &ValidatedRouting,
        backend: BackendId,
        backends: &dyn Fn(AudioCodec, u32) -> Option<(BackendId, u32)>,
    ) -> Result<Self, String> {
        let document = routing.document();
        let routes = &document.routes;
        let default = routes
            .default_playback
            .or_else(|| routes.recording.first().map(|route| route.track));
        let mut tracks = Vec::with_capacity(routes.recording.len());
        let mut track_backends = Vec::new();
        for route in &routes.recording {
            let Some(track) = document.track(route.track) else {
                continue;
            };
            let choice = route.encoding.codec;
            let missing = || format!("no audio encoder for {}", choice.name());
            let codec = port_codec(choice).ok_or_else(missing)?;
            let frame_samples = if codec == AudioCodec::Aac {
                AAC_FRAME_SAMPLES
            } else {
                let bits = choice.sample_bits().unwrap_or(0);
                let (track_backend, frame_samples) = backends(codec, bits).ok_or_else(missing)?;
                track_backends.push((TapId::Track(track.id), track_backend));
                frame_samples
            };
            let mut language = *b"und";
            if let Some(code) = track.language.as_str().as_bytes().get(..3) {
                language.copy_from_slice(code);
            }
            tracks.push(AudioTrackPlan {
                tap: TapId::Track(track.id),
                name: track.name.clone(),
                language,
                default: Some(track.id) == default,
                encoder: AudioEncoderConfig {
                    codec,
                    sample_rate: ENGINE_SAMPLE_RATE,
                    channels: track.layout.channel_count(),
                    bitrate_kbps: route.encoding.bitrate_kbps,
                },
                frame_samples,
            });
        }
        Ok(Self {
            track_backends,
            ..Self::new(backend, tracks)
        })
    }

    /// Add the mix the routing streams (ADR-0075) and return its index:
    /// a track recorded in AAC is streamed as it is, a bus, a track that
    /// is not recorded or one recorded in Opus, FLAC or PCM gets a track of
    /// its own after the recorded ones, AAC at [`STREAM_BITRATE_KBPS`].
    /// Without a streaming mix, or when it has more than two channels or
    /// there is no room for it, the default track is streamed, through a
    /// track of its own too when it is not AAC; `None` when none of them
    /// is mono or stereo.
    pub fn add_stream(&mut self, routing: &ValidatedRouting) -> Option<usize> {
        let document = routing.document();
        let recorded = |tap: TapId| {
            self.tracks
                .iter()
                .position(|track| track.tap == tap && track.encoder.codec == AudioCodec::Aac)
        };
        let extra = match document.routes.streaming {
            Some(MixRef::Track(id)) => match recorded(TapId::Track(id)) {
                Some(index) => return self.stereo(index),
                None => document
                    .track(id)
                    .map(|track| (TapId::Track(id), track.name.clone(), track.layout)),
            },
            Some(MixRef::Bus(id)) => document
                .bus(id)
                .map(|bus| (TapId::Bus(id), bus.name.clone(), bus.layout)),
            None => None,
        };
        if let Some((tap, name, layout)) = extra {
            if let Some(index) = self.push_stream(tap, name, layout.channel_count()) {
                return Some(index);
            }
        }
        let default = self.tracks.iter().position(|track| track.default)?;
        if self.tracks[default].encoder.codec != AudioCodec::Aac {
            let track = &self.tracks[default];
            let (tap, name, channels) = (track.tap, track.name.clone(), track.encoder.channels);
            return self.push_stream(tap, name, channels);
        }
        self.stereo(default)
    }

    /// Add an AAC track of `channels` channels at [`STREAM_BITRATE_KBPS`]
    /// that reads `tap`, for a stream. `None` when it is not mono or
    /// stereo or the plan is full.
    fn push_stream(&mut self, tap: TapId, name: String, channels: u8) -> Option<usize> {
        if !(1..=2).contains(&channels) || self.tracks.len() >= MAX_RECORDED_AUDIO_TRACKS {
            return None;
        }
        self.tracks.push(AudioTrackPlan {
            tap,
            name,
            language: *b"und",
            default: false,
            encoder: AudioEncoderConfig {
                codec: AudioCodec::Aac,
                sample_rate: ENGINE_SAMPLE_RATE,
                channels,
                bitrate_kbps: STREAM_BITRATE_KBPS,
            },
            frame_samples: AAC_FRAME_SAMPLES,
        });
        Some(self.tracks.len() - 1)
    }

    /// The backend that encodes `track`: for an Opus, FLAC or PCM track the
    /// one of its tap ([`track_backends`](Self::track_backends)),
    /// otherwise the plan's.
    #[must_use]
    pub fn backend_of(&self, track: &AudioTrackPlan) -> &BackendId {
        if track.encoder.codec == AudioCodec::Opus {
            // By codec, not by tap: a FLAC track may read the same mix.
            if let Some(backend) = &self.opus_backend {
                return backend;
            }
        }
        if track.encoder.codec != AudioCodec::Aac {
            if let Some((_, backend)) = self
                .track_backends
                .iter()
                .find(|(tap, _)| *tap == track.tap)
            {
                return backend;
            }
        }
        &self.backend
    }

    fn stereo(&self, index: usize) -> Option<usize> {
        self.tracks[index].streamable().then_some(index)
    }

    /// Check the plan's own consistency and, for AAC and Opus tracks, that the
    /// encoder takes each track's channel count and bitrate (ADR-0081,
    /// [`check_encodable`]), so a recording whose routing has a track the
    /// encoder refuses fails here, before any tap or encoder opens, and
    /// names the track. Other encoder settings are checked by the encoder
    /// when it opens.
    pub fn validate(&self) -> Result<(), String> {
        if self.tracks.is_empty() || self.tracks.len() > MAX_RECORDED_AUDIO_TRACKS {
            return Err(format!(
                "a recording holds 1 to {MAX_RECORDED_AUDIO_TRACKS} audio tracks, not {}",
                self.tracks.len()
            ));
        }
        if self.tracks.iter().filter(|track| track.default).count() > 1 {
            return Err("at most one audio track is the default".into());
        }
        for track in &self.tracks {
            if track.encoder.sample_rate != ENGINE_SAMPLE_RATE {
                return Err(format!(
                    "track {} must be encoded at the engine rate {ENGINE_SAMPLE_RATE} Hz",
                    track.name
                ));
            }
            if track.frame_samples == 0 {
                return Err(format!("track {} has no packet size", track.name));
            }
            check_encodable(track)?;
        }
        if self.encoder_queue_blocks == 0 || self.packet_queue_capacity == 0 {
            return Err("audio queues need room for at least one item".into());
        }
        Ok(())
    }

    /// Container settings of track `index`, from its encoder's
    /// configuration record and delay.
    #[must_use]
    pub fn container_track(
        &self,
        index: usize,
        codec_config: Option<bytes::Bytes>,
        delay_samples: u32,
    ) -> AudioTrackConfig {
        let track = &self.tracks[index];
        let bitrate = track.encoder.bitrate_kbps.saturating_mul(1000);
        AudioTrackConfig {
            codec: track.encoder.codec,
            sample_rate: track.encoder.sample_rate,
            channels: track.encoder.channels,
            timescale: track.encoder.sample_rate,
            codec_config,
            priming_samples: delay_samples,
            frame_samples: track.frame_samples,
            name: track.name.clone(),
            language: track.language,
            default: track.default,
            avg_bitrate: bitrate,
            max_bitrate: bitrate,
        }
    }
}

/// The routing layout with `channels` channels.
pub(crate) fn layout_of(channels: u8) -> Option<ChannelLayout> {
    [
        ChannelLayout::Mono,
        ChannelLayout::Stereo,
        ChannelLayout::FivePointOne,
        ChannelLayout::SevenPointOne,
    ]
    .into_iter()
    .find(|layout| layout.channel_count() == channels)
}

/// A layout as the routing names it.
fn layout_name(layout: ChannelLayout) -> &'static str {
    match layout {
        ChannelLayout::Mono => "mono",
        ChannelLayout::Stereo => "stereo",
        ChannelLayout::FivePointOne => "5.1",
        ChannelLayout::SevenPointOne => "7.1",
    }
}

/// Whether the encoder of an AAC or Opus track takes its channel count and
/// its bitrate: the limits the routing document checks
/// ([`encoding_issues`](openrecord_domain::audio_routing::encoding_issues),
/// ADR-0081), checked again on the plan because a plan reaches the
/// recording without its document. Tracks in other codecs are left to
/// their encoder.
///
/// # Errors
///
/// What the encoder would refuse, naming the track.
pub fn check_encodable(track: &AudioTrackPlan) -> Result<(), String> {
    let codec = match track.encoder.codec {
        AudioCodec::Aac => AudioCodecChoice::AacLc,
        AudioCodec::Opus => AudioCodecChoice::Opus,
        AudioCodec::Flac | AudioCodec::Pcm => return Ok(()),
    };
    let channels = track.encoder.channels;
    let Some(layout) = layout_of(channels) else {
        return Err(format!(
            "track {} has {channels} channels, which {} cannot encode",
            track.name,
            codec.name()
        ));
    };
    if !codec.accepts_layout(layout) {
        return Err(format!(
            "track {} is {}, which {} cannot encode",
            track.name,
            layout_name(layout),
            codec.name()
        ));
    }
    let bitrates = codec.bitrates_kbps(layout);
    if !bitrates.contains(&track.encoder.bitrate_kbps) {
        let taken: Vec<String> = bitrates.iter().map(ToString::to_string).collect();
        return Err(format!(
            "track {} is recorded at {} kbit/s, which {} does not accept for {}: \
             it takes {} kbit/s",
            track.name,
            track.encoder.bitrate_kbps,
            codec.name(),
            layout_name(layout),
            taken.join(", ")
        ));
    }
    Ok(())
}

/// What a recording needs for its audio tracks.
pub struct RecordingAudio {
    /// The tracks and their settings.
    pub plan: AudioRecordingPlan,
    /// The running engine whose taps the tracks read. It must stamp its
    /// blocks on the recording's media clock.
    pub engine: Arc<dyn AudioEnginePort>,
    /// The shared audio encoders.
    pub hub: Arc<AudioEncodeHub>,
}

impl std::fmt::Debug for RecordingAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingAudio")
            .field("plan", &self.plan)
            .finish_non_exhaustive()
    }
}

/// What one recorded audio track did.
#[derive(Debug, Clone)]
pub struct AudioTrackReport {
    /// Track name.
    pub name: String,
    /// What the gate forwarded and trimmed.
    pub gate: AudioGateTrackReport,
    /// Packets the track's encoder produced.
    pub packets: u64,
    /// What its encode loop did, once stopped.
    pub encode: Option<EncodeLoopReport>,
}

/// What the audio side of a recording did.
#[derive(Debug, Clone)]
pub struct AudioRecordingReport {
    /// The gate's report.
    pub gate: AudioGateReport,
    /// Per track, in file order.
    pub tracks: Vec<AudioTrackReport>,
}

// ---------------------------------------------------------------------------
// Video timeline probe
// ---------------------------------------------------------------------------

/// What the video side tells the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineEvent {
    /// Time of the first video frame fed to the encoder: the file's
    /// presentation origin.
    Origin(Timestamp),
    /// End of the video fed so far (the newest frame's time plus one
    /// frame): audio is not forwarded past it, so it can still be cut
    /// where the video ends.
    Progress(Timestamp),
    /// End of the last video frame (its time plus one frame).
    End(Timestamp),
}

/// Unknown, in a [`TimelineState`] slot.
const UNKNOWN: i64 = i64::MIN;

/// The video's timeline in engine samples, published by the video encode
/// thread and read by the gate. Atomics and a one-slot wake channel
/// instead of a queue of events: the video thread never blocks on the
/// gate and nothing grows while the gate is busy.
///
/// Sound comes after the picture it plays with, so the gate seldom holds
/// any when a picture passes: it is woken for its progress only while it
/// does. The progress and `holding` are written and read in one order by
/// both sides: either the video sees that the gate holds sound, or the gate
/// sees the progress.
#[derive(Debug)]
struct TimelineState {
    origin: AtomicI64,
    progress: AtomicI64,
    end: AtomicI64,
    /// Whether the gate holds sound the video has not come to.
    holding: AtomicBool,
}

/// Where the video is, in engine samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimelineSnapshot {
    /// Time of the first video frame.
    pub origin: Option<i64>,
    /// End of the video fed so far.
    pub progress: Option<i64>,
    /// End of the last video frame, once the video has ended.
    pub end: Option<i64>,
}

/// Publishes the video's timeline. Dropping it tells the gate no more
/// news will come.
#[derive(Debug)]
pub struct TimelineSender {
    state: Arc<TimelineState>,
    wake: Sender<()>,
}

/// Reads the video's timeline.
#[derive(Debug)]
pub struct TimelineReceiver {
    state: Arc<TimelineState>,
    wake: Receiver<()>,
}

/// A connected timeline sender and receiver.
#[must_use]
pub fn timeline() -> (TimelineSender, TimelineReceiver) {
    let state = Arc::new(TimelineState {
        origin: AtomicI64::new(UNKNOWN),
        progress: AtomicI64::new(UNKNOWN),
        end: AtomicI64::new(UNKNOWN),
        holding: AtomicBool::new(false),
    });
    let (wake_tx, wake_rx) = crossbeam_channel::bounded(1);
    (
        TimelineSender {
            state: Arc::clone(&state),
            wake: wake_tx,
        },
        TimelineReceiver {
            state,
            wake: wake_rx,
        },
    )
}

impl TimelineSender {
    /// Publish `event` and wake the reader, for a progress only while it
    /// holds sound. Never blocks. The origin is kept from the first report,
    /// progress only moves forward.
    pub fn send(&self, event: TimelineEvent) {
        let samples = |at: Timestamp| at.rescale(ENGINE_SAMPLE_RATE).ok().map(|at| at.ticks);
        match event {
            TimelineEvent::Origin(at) => {
                if let Some(at) = samples(at) {
                    let _ = self.state.origin.compare_exchange(
                        UNKNOWN,
                        at,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                }
            }
            TimelineEvent::Progress(at) => {
                if let Some(at) = samples(at) {
                    self.state.progress.fetch_max(at, Ordering::SeqCst);
                }
                if !self.state.holding.load(Ordering::SeqCst) {
                    return;
                }
            }
            TimelineEvent::End(at) => {
                if let Some(at) = samples(at) {
                    self.state.end.store(at, Ordering::Release);
                }
            }
        }
        // Full means a wake-up is already pending: it will see this too.
        let _ = self.wake.try_send(());
    }
}

impl TimelineReceiver {
    /// Say whether the gate holds sound. What it is told before it waits:
    /// the progress as it is after that, so that none is missed.
    fn hold(&self, holding: bool) -> Option<i64> {
        self.state.holding.store(holding, Ordering::SeqCst);
        self.progress()
    }

    /// The end of the video fed so far.
    fn progress(&self) -> Option<i64> {
        Some(self.state.progress.load(Ordering::SeqCst)).filter(|at| *at != UNKNOWN)
    }

    /// The timeline as published so far.
    #[must_use]
    pub fn snapshot(&self) -> TimelineSnapshot {
        let read = |slot: &AtomicI64| Some(slot.load(Ordering::Acquire)).filter(|v| *v != UNKNOWN);
        // The end first: a sender publishes it last.
        let end = read(&self.state.end);
        TimelineSnapshot {
            origin: read(&self.state.origin),
            progress: read(&self.state.progress),
            end,
        }
    }
}

/// Wraps the video encode session and reports the video's timeline.
/// Dropping it without a flush (a cancelled or failed encode loop)
/// closes the event stream without an end.
pub struct OriginProbe<S> {
    inner: S,
    rate: FrameRate,
    events: Option<TimelineSender>,
    last: Option<Timestamp>,
}

impl<S> std::fmt::Debug for OriginProbe<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OriginProbe")
            .field("last", &self.last)
            .finish_non_exhaustive()
    }
}

impl<S> OriginProbe<S> {
    /// Probe `inner`, whose frames are on a grid of `rate`.
    pub fn new(inner: S, rate: FrameRate, events: TimelineSender) -> Self {
        Self {
            inner,
            rate,
            events: Some(events),
            last: None,
        }
    }
}

impl<S: EncodeSession<Input = CapturedVideoFrame>> EncodeSession for OriginProbe<S> {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        self.inner.feed(input)?;
        let pts = input.frame.pts();
        if let Some(events) = &self.events {
            if self.last.is_none() {
                events.send(TimelineEvent::Origin(pts));
            }
            if let Some(end) = self.frame_end(pts) {
                events.send(TimelineEvent::Progress(end));
            }
        }
        self.last = Some(pts);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let result = self.inner.flush(out);
        if let (Some(last), Some(events)) = (self.last, self.events.take()) {
            if let Some(end) = self.frame_end(last) {
                events.send(TimelineEvent::End(end));
            }
        }
        self.events = None;
        result
    }

    fn input_pts(&self, input: &CapturedVideoFrame) -> Option<Timestamp> {
        self.inner.input_pts(input)
    }
}

impl<S> OriginProbe<S> {
    /// One frame of the grid after `pts`.
    fn frame_end(&self, pts: Timestamp) -> Option<Timestamp> {
        pts.rescale(self.rate.num)
            .ok()
            .map(|at| Timestamp::new(at.ticks + i64::from(self.rate.den), self.rate.num))
    }
}

impl AudioRecordingReport {
    /// Whether the audio is whole: every track reached the video's end
    /// (not cut short by the grace period or a closed tap), or there was
    /// no video at all; and every encoder drained its input.
    #[must_use]
    pub fn healthy(&self) -> bool {
        let gate = match self.gate.exit {
            AudioGateExit::Ended => self
                .tracks
                .iter()
                .all(|track| track.gate.reached_end || track.gate.at_rest),
            AudioGateExit::NoVideo => true,
            AudioGateExit::VideoStopped | AudioGateExit::Cancelled => false,
        };
        gate && self
            .tracks
            .iter()
            .filter(|track| !track.gate.at_rest)
            .all(|track| {
                track
                    .encode
                    .as_ref()
                    .is_some_and(|report| matches!(report.exit, EncodeLoopExit::InputClosed))
            })
    }
}

/// The audio tracks of an output, opened but not yet running: each
/// track's tap and its shared encoder.
pub(crate) struct OpenedAudio {
    /// The tracks open from the start, in plan order.
    tracks: Vec<OpenedTrack>,
    /// Every track's name, in plan order.
    names: Vec<String>,
    /// Every track's codec configuration record and encoder delay.
    records: Vec<(Option<bytes::Bytes>, u32)>,
    /// The tracks after those, opened while something takes them.
    late: Option<Late>,
    hold_blocks: usize,
    end_grace: Duration,
}

/// The tracks of an [`OpenedAudio`] that wait, and where they join.
struct Late {
    tracks: Arc<LateTracks>,
    joined: JoinedTracks,
    packets: JoinedPackets,
}

/// Opens the tracks of one output.
struct TrackOpener {
    owner: String,
    plan: AudioRecordingPlan,
    engine: Arc<dyn AudioEnginePort>,
    hub: Arc<AudioEncodeHub>,
}

impl TrackOpener {
    /// The stream of track `index`, `opening` telling a track opened again
    /// from the one before, whose encoder may still be ending.
    fn key(&self, index: usize, opening: u64) -> AudioStreamKey {
        let track = &self.plan.tracks[index];
        let mut source = format!("{}-track-{}", self.owner, index + 1);
        if opening > 0 {
            source = format!("{source}-{}", opening + 1);
        }
        let backend = self.plan.backend_of(track).clone();
        AudioStreamKey::new(source, backend, &track.encoder)
    }

    /// Open track `index`: its tap and its encoder. `late`: the program
    /// runs, and the mix may have taken another layout since it started.
    async fn open(
        &self,
        index: usize,
        opening: u64,
        late: bool,
    ) -> Result<(OpenedTrack, (Option<bytes::Bytes>, u32)), RecordingError> {
        let track = &self.plan.tracks[index];
        let stream = self
            .engine
            .open_tap(track.tap, self.plan.tap)
            .map_err(|error| RecordingError::Audio(format!("tap {}: {error}", track.tap)))?;
        // A destination may take its mix in mono (ADR-0321): the gate
        // then averages the two channels.
        let mixed_down = stream.layout == ChannelLayout::Stereo && track.encoder.channels == 1;
        let fits = stream.layout.channel_count() == track.encoder.channels || mixed_down;
        let fit = layout_of(track.encoder.channels).filter(|_| late && !fits);
        if stream.sample_rate != track.encoder.sample_rate || (!fits && fit.is_none()) {
            return Err(RecordingError::Audio(format!(
                "tap {} delivers {} Hz {:?}, track {} is encoded at {} Hz with {} channels",
                track.tap,
                stream.sample_rate,
                stream.layout,
                track.name,
                track.encoder.sample_rate,
                track.encoder.channels
            )));
        }
        let (input, frames) = crossbeam_channel::bounded(self.plan.encoder_queue_blocks);
        let subscription = self
            .hub
            .subscribe(
                self.key(index, opening),
                Delivery::Reliable,
                self.plan.packet_queue_capacity,
                move || Ok(frames),
            )
            .await?;
        let record = (
            subscription.codec_config.clone(),
            subscription.delay_samples,
        );
        let opened = OpenedTrack {
            index,
            joined: JoinedTrack {
                tap: stream.frames,
                output: input,
                mixed_down,
                fit,
            },
            packets: subscription.packets,
            handle: Some(subscription.handle),
        };
        Ok((opened, record))
    }

    /// Open every track from `from` on, whose `records` were given to the
    /// outputs when the program started: an encoder that says something
    /// else now would make a sound they cannot read.
    async fn open_late(
        &self,
        from: usize,
        opening: u64,
        records: &[(Option<bytes::Bytes>, u32)],
    ) -> Result<Vec<OpenedTrack>, RecordingError> {
        let mut opened = Vec::with_capacity(records.len());
        for (index, expected) in (from..).zip(records) {
            let (track, record) = self.open(index, opening, true).await?;
            if record != *expected {
                return Err(RecordingError::Audio(format!(
                    "track {} is not encoded as it was announced",
                    self.plan.tracks[index].name
                )));
            }
            opened.push(track);
        }
        Ok(opened)
    }
}

impl OpenedAudio {
    /// Open each track of `audio` below `late_from`: its tap and its
    /// encoder, subscribed under `owner` so that an output shares an
    /// encoder only with outputs of the same owner with exactly the same
    /// track and settings. A failure releases what was opened: dropping
    /// the encoder inputs ends their streams.
    ///
    /// The tracks from `late_from` on are opened while something takes
    /// them ([`OnDemand`]); only what their encoders announce is read now.
    pub(crate) async fn open(
        owner: &str,
        audio: &RecordingAudio,
        late_from: usize,
    ) -> Result<Self, RecordingError> {
        let opener = TrackOpener {
            owner: owner.to_owned(),
            plan: audio.plan.clone(),
            engine: Arc::clone(&audio.engine),
            hub: Arc::clone(&audio.hub),
        };
        let count = audio.plan.tracks.len();
        let late_from = late_from.min(count);
        let mut tracks = Vec::with_capacity(late_from);
        let mut records = Vec::with_capacity(count);
        for index in 0..late_from {
            let (track, record) = opener.open(index, 0, false).await?;
            tracks.push(track);
            records.push(record);
        }
        for index in late_from..count {
            records.push(audio.hub.record_of(&opener.key(index, 0)).await?);
        }
        let late = (late_from < count).then(|| {
            let expected = records[late_from..].to_vec();
            let (tracks, joined, packets) = LateTracks::new(Box::new(move |opening| {
                futures::executor::block_on(opener.open_late(late_from, opening, &expected))
            }));
            Late {
                tracks,
                joined,
                packets,
            }
        });
        let names = audio.plan.tracks.iter().map(|track| track.name.clone());
        Ok(Self {
            tracks,
            names: names.collect(),
            records,
            late,
            hold_blocks: audio.plan.hold_blocks,
            end_grace: audio.plan.end_grace,
        })
    }

    /// Each track's codec configuration record and encoder delay, in
    /// plan order.
    pub(crate) fn codec_configs(&self) -> &[(Option<bytes::Bytes>, u32)] {
        &self.records
    }

    /// The tracks that wait to be taken, when there are some.
    pub(crate) fn late(&self) -> Option<Arc<LateTracks>> {
        self.late.as_ref().map(|late| Arc::clone(&late.tracks))
    }

    /// Start the gate, trimming every track to the video's timeline read
    /// from `events`. `wanted` says whether something takes the tracks that
    /// wait ([`OnDemand::wanted`]).
    pub(crate) fn spawn(
        self,
        events: TimelineReceiver,
        pause: Option<Arc<PauseTimeline>>,
        wanted: Box<dyn Fn() -> bool + Send>,
        cancel: CancellationToken,
    ) -> std::io::Result<(AudioRuntime, AudioPackets)> {
        let mut gate = AudioGate {
            taps: Vec::with_capacity(self.tracks.len()),
            outputs: Vec::with_capacity(self.tracks.len()),
            mixed_down: Vec::with_capacity(self.tracks.len()),
            events,
            hold_blocks: self.hold_blocks,
            end_grace: self.end_grace,
            pause,
            on_demand: None,
            cancel,
        };
        let mut packets = Vec::with_capacity(self.tracks.len());
        let mut handles = Vec::with_capacity(self.tracks.len());
        for track in self.tracks {
            gate.taps.push(track.joined.tap);
            gate.outputs.push(track.joined.output);
            gate.mixed_down.push(track.joined.mixed_down);
            packets.push(track.packets);
            handles.extend(track.handle);
        }
        let (mut late, mut joined) = (None, None);
        if let Some(waiting) = self.late {
            late = Some(Arc::clone(&waiting.tracks));
            joined = Some(waiting.packets);
            gate.on_demand = Some(OnDemand {
                tracks: self.names.len() - packets.len(),
                wanted,
                late: waiting.tracks,
                joined: waiting.joined,
            });
        }
        let runtime = AudioRuntime {
            gate: gate.spawn("openrecord-audio-gate")?,
            names: self.names,
            handles,
            late,
        };
        Ok((runtime, AudioPackets { packets, joined }))
    }
}

/// The encoded packets of an output's tracks.
#[derive(Debug, Default)]
pub(crate) struct AudioPackets {
    /// Those of the tracks open from the start, in plan order.
    pub(crate) packets: Vec<Receiver<EncodedPacket>>,
    /// Where those of a track opened later come, with its place in the
    /// plan.
    pub(crate) joined: Option<JoinedPackets>,
}

/// The audio threads of a running output.
#[derive(Debug)]
pub(crate) struct AudioRuntime {
    gate: JoinHandle<AudioGateReport>,
    /// Every track's name, in plan order.
    names: Vec<String>,
    /// The streams of the tracks open from the start.
    handles: Vec<AudioStreamHandle>,
    late: Option<Arc<LateTracks>>,
}

impl AudioRuntime {
    /// Whether the gate has stopped.
    pub(crate) fn is_finished(&self) -> bool {
        self.gate.is_finished()
    }

    /// Wait for the gate and report every track.
    pub(crate) fn finish(self) -> Result<AudioRecordingReport, RecordingError> {
        let gate = self
            .gate
            .join()
            .map_err(|_| RecordingError::Thread("audio gate thread panicked".into()))?;
        let (handles, late) = (self.handles, self.late);
        let tracks = self
            .names
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let late = || late.as_ref()?.handle(index);
                let handle = handles.get(index).cloned().or_else(late);
                AudioTrackReport {
                    name,
                    gate: gate.tracks.get(index).copied().unwrap_or_default(),
                    packets: handle.as_ref().map_or(0, AudioStreamHandle::stream_packets),
                    encode: handle.and_then(|handle| handle.encode_report()),
                }
            })
            .collect();
        Ok(AudioRecordingReport { gate, tracks })
    }
}

// ---------------------------------------------------------------------------
// Gate
// ---------------------------------------------------------------------------

/// Why the gate stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioGateExit {
    /// Every track was cut at the video's end and closed.
    Ended,
    /// The video ended without a frame: nothing was forwarded.
    NoVideo,
    /// The video stopped without reporting its end (cancelled or failed
    /// encoder): the tracks were closed where they were.
    VideoStopped,
    /// Cancelled.
    Cancelled,
}

/// What the gate did with one track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioGateTrackReport {
    /// Blocks (or parts of blocks) sent to the encoder.
    pub frames_forwarded: u64,
    /// Samples per channel sent to the encoder.
    pub samples_forwarded: u64,
    /// Samples dropped because they precede the first video frame.
    pub samples_before_origin: u64,
    /// Samples dropped because they follow the end of the video.
    pub samples_after_end: u64,
    /// Blocks dropped because more than the hold limit waited for the
    /// first video frame.
    pub blocks_dropped_waiting: u64,
    /// Blocks forwarded ahead of the video because more than the hold
    /// limit waited for it: the track may run past the video's end.
    pub blocks_forwarded_early: u64,
    /// Whether the track reached the video's end before it was closed.
    pub reached_end: bool,
    /// Whether the encoder went away before the track was complete.
    pub encoder_closed: bool,
    /// Whether it was not open when the gate stopped, because nothing took
    /// it ([`OnDemand`]).
    pub at_rest: bool,
}

/// What the gate did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioGateReport {
    /// Why it stopped.
    pub exit: AudioGateExit,
    /// The presentation origin, in samples of the engine rate.
    pub origin: Option<i64>,
    /// The video's end, in samples of the engine rate.
    pub end: Option<i64>,
    /// Per track, in plan order.
    pub tracks: Vec<AudioGateTrackReport>,
}

/// Inputs and outputs of a gate thread.
pub struct AudioGate {
    /// Tap frames of each track.
    pub taps: Vec<Receiver<CapturedAudioFrame>>,
    /// Encoder input of each track.
    pub outputs: Vec<Sender<CapturedAudioFrame>>,
    /// Whether each track is averaged to mono on its way to its encoder;
    /// a track without an entry is not.
    pub mixed_down: Vec<bool>,
    /// The video's timeline, from the [`OriginProbe`].
    pub events: TimelineReceiver,
    /// Blocks held per track before the origin is known.
    pub hold_blocks: usize,
    /// Wait for audio up to the video's end at most this long.
    pub end_grace: Duration,
    /// The spans a recording was paused for, cut out of every track
    /// as they are out of the video (TASK.md 8.1b); `None`: never paused.
    pub pause: Option<Arc<PauseTimeline>>,
    /// The tracks open only while something takes them; `None`: there is
    /// none.
    pub on_demand: Option<OnDemand>,
    /// Cancellation.
    pub cancel: CancellationToken,
}

/// Tracks that are open only while something takes what they make: the
/// stream's mixes of a program that only records (ADR-0485). They follow
/// the tracks that are always open.
pub struct OnDemand {
    /// How many there are.
    tracks: usize,
    /// Whether something takes them now. Asked for each block.
    wanted: Box<dyn Fn() -> bool + Send>,
    /// Opens them, and is told when the gate closes them.
    late: Arc<LateTracks>,
    /// Where they come once open.
    joined: JoinedTracks,
}

impl std::fmt::Debug for OnDemand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnDemand")
            .field("tracks", &self.tracks)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for AudioGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioGate")
            .field("tracks", &self.taps.len())
            .finish_non_exhaustive()
    }
}

/// What the recording keeps of `frame` after the pauses of `pause`,
/// each part at its place on the recording's timeline.
fn paused_pieces(pause: &PauseTimeline, frame: CapturedAudioFrame) -> Vec<CapturedAudioFrame> {
    let Ok(start) = frame
        .frame
        .pts
        .rescale(ENGINE_SAMPLE_RATE)
        .map(|at| at.ticks)
    else {
        return vec![frame];
    };
    let count = i64::from(frame.frame.samples_per_channel);
    let pieces = pause.audio(start, count);
    if let [piece] = pieces.as_slice() {
        if piece.skip == 0 && piece.take == count && piece.start == start {
            return vec![frame];
        }
    }
    pieces
        .into_iter()
        .map(|piece| {
            slice(
                &frame,
                piece.start - piece.skip,
                as_index(piece.skip),
                as_index(piece.take),
            )
        })
        .collect()
}

/// The sample range `[skip, skip + take)` of `frame`, restamped.
fn slice(frame: &CapturedAudioFrame, start: i64, skip: usize, take: usize) -> CapturedAudioFrame {
    let audio = &frame.frame;
    let channels = usize::from(audio.layout.channel_count());
    let total = audio.samples_per_channel as usize;
    let width = match audio.format {
        SampleFormat::I16Interleaved => 2,
        SampleFormat::F32Interleaved | SampleFormat::F32Planar => 4,
    };
    let data: Vec<u8> = if audio.format == SampleFormat::F32Planar {
        (0..channels)
            .flat_map(|channel| {
                let plane = channel * total * width;
                audio.data[plane + skip * width..plane + (skip + take) * width].iter()
            })
            .copied()
            .collect()
    } else {
        let block = channels * width;
        audio.data[skip * block..(skip + take) * block].to_vec()
    };
    let at = Timestamp::new(
        start + i64::try_from(skip).unwrap_or(i64::MAX),
        ENGINE_SAMPLE_RATE,
    );
    CapturedAudioFrame {
        frame: AudioFrame {
            format: audio.format,
            layout: audio.layout,
            sample_rate: audio.sample_rate,
            samples_per_channel: u32::try_from(take).unwrap_or(u32::MAX),
            data: Arc::from(data),
            pts: at,
        },
        source: frame.source.clone(),
        capture_pts: frame.capture_pts,
        dropped_since_last: frame.dropped_since_last,
    }
}

/// The stereo `frame` as one channel: the mean of the two, as 32-bit
/// floats. A frame of another layout is handed on as it is.
fn to_mono(frame: CapturedAudioFrame) -> CapturedAudioFrame {
    let audio = &frame.frame;
    if audio.layout != ChannelLayout::Stereo {
        return frame;
    }
    let floats = |bytes: &[u8]| -> Vec<f32> {
        let (samples, _) = bytes.as_chunks::<4>();
        samples
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect()
    };
    // Every sample of the left channel, then of the right one.
    let (left, right): (Vec<f32>, Vec<f32>) = match audio.format {
        SampleFormat::F32Interleaved => floats(&audio.data)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[left, right]| (*left, *right))
            .unzip(),
        SampleFormat::F32Planar => {
            let (left, right) = audio.data.split_at(audio.samples_per_channel as usize * 4);
            (floats(left), floats(right))
        }
        SampleFormat::I16Interleaved => {
            let unit = |low, high| f32::from(i16::from_le_bytes([low, high])) / 32_768.0;
            let (samples, _) = audio.data.as_chunks::<4>();
            samples
                .iter()
                .map(|[a, b, c, d]| (unit(*a, *b), unit(*c, *d)))
                .unzip()
        }
    };
    let data: Vec<u8> = left
        .iter()
        .zip(&right)
        .flat_map(|(left, right)| f32::midpoint(*left, *right).to_le_bytes())
        .collect();
    CapturedAudioFrame {
        frame: AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::Mono,
            sample_rate: audio.sample_rate,
            samples_per_channel: audio.samples_per_channel,
            data: Arc::from(data),
            pts: audio.pts,
        },
        source: frame.source.clone(),
        capture_pts: frame.capture_pts,
        dropped_since_last: frame.dropped_since_last,
    }
}

struct Track {
    /// Averaged to mono for its encoder.
    mixed_down: bool,
    /// See [`JoinedTrack::fit`].
    fit: Option<ChannelLayout>,
    tap: Option<Receiver<CapturedAudioFrame>>,
    output: Option<Sender<CapturedAudioFrame>>,
    held: VecDeque<CapturedAudioFrame>,
    /// End of the audio forwarded so far, in engine samples.
    forwarded_until: Option<i64>,
    report: AudioGateTrackReport,
}

impl Track {
    /// A track that is not open: it joins once something takes it.
    fn waiting() -> Self {
        Self {
            mixed_down: false,
            fit: None,
            tap: None,
            output: None,
            held: VecDeque::new(),
            forwarded_until: None,
            report: AudioGateTrackReport {
                at_rest: true,
                ..AudioGateTrackReport::default()
            },
        }
    }

    fn join(&mut self, joined: JoinedTrack) {
        self.mixed_down = joined.mixed_down;
        self.fit = joined.fit;
        self.tap = Some(joined.tap);
        self.output = Some(joined.output);
        self.held.clear();
        self.forwarded_until = None;
        self.report.at_rest = false;
    }

    fn close(&mut self) {
        self.tap = None;
        self.output = None;
        self.held.clear();
    }

    fn open(&self) -> bool {
        self.output.is_some()
    }
}

enum Sent {
    Ok,
    Cancelled,
}

struct GateRun {
    tracks: Vec<Track>,
    origin: Option<i64>,
    progress: Option<i64>,
    end: Option<i64>,
    on_demand: Option<OnDemand>,
    cancel: CancellationToken,
}

impl GateRun {
    /// Send `frame` to track `index`'s encoder, blocking but waking up on
    /// cancellation.
    fn send(&mut self, index: usize, frame: CapturedAudioFrame) -> Sent {
        let track = &mut self.tracks[index];
        let Some(output) = &track.output else {
            return Sent::Ok;
        };
        let samples = u64::from(frame.frame.samples_per_channel);
        let frame = if track.mixed_down {
            to_mono(frame)
        } else if let Some(layout) = track.fit {
            in_layout(frame, layout)
        } else {
            frame
        };
        crossbeam_channel::select! {
            send(output, frame) -> sent => {
                if sent.is_ok() {
                    track.report.frames_forwarded += 1;
                    track.report.samples_forwarded += samples;
                } else {
                    track.report.encoder_closed = true;
                    track.close();
                }
                Sent::Ok
            }
            recv(self.cancel.receiver()) -> _ => Sent::Cancelled,
        }
    }

    /// How far audio may go: the video's end once it has ended (all of
    /// it was fed), its progress until then.
    fn limit(&self) -> Option<i64> {
        self.end.or(self.progress)
    }

    /// Forward the held audio of track `index` that lies in
    /// `[origin, limit)`, cutting blocks at both edges; close the track
    /// once it reaches the video's end.
    fn pump(&mut self, index: usize) -> Sent {
        self.pump_to(index, None)
    }

    /// [`Self::pump`], forwarding at least up to `at_least` even ahead of
    /// the video (but never past its end).
    fn pump_to(&mut self, index: usize, at_least: Option<i64>) -> Sent {
        let limit = match (self.limit(), at_least, self.end) {
            (_, Some(_), Some(end)) => Some(end),
            (limit, at_least, None) => limit.max(at_least),
            (limit, None, Some(_)) => limit,
        };
        let (Some(origin), Some(limit)) = (self.origin, limit) else {
            return Sent::Ok;
        };
        while let Some(frame) = self.tracks[index].held.pop_front() {
            let Ok(start) = frame.frame.pts.rescale(ENGINE_SAMPLE_RATE) else {
                continue;
            };
            let start = start.ticks;
            let count = i64::from(frame.frame.samples_per_channel);
            let stop = start + count;
            let report = &mut self.tracks[index].report;
            if stop <= origin {
                report.samples_before_origin += u64::try_from(count).unwrap_or(0);
                continue;
            }
            let skip = (origin - start).max(0);
            report.samples_before_origin += u64::try_from(skip).unwrap_or(0);
            if start + skip >= limit {
                // Not yet: keep the block (minus what precedes the
                // origin) for later.
                let rest = if skip > 0 {
                    slice(&frame, start, as_index(skip), as_index(count - skip))
                } else {
                    frame
                };
                self.tracks[index].held.push_front(rest);
                break;
            }
            let take_until = stop.min(limit);
            let take = take_until - (start + skip);
            let piece = if skip == 0 && take == count {
                frame.clone()
            } else {
                slice(&frame, start, as_index(skip), as_index(take))
            };
            if take_until < stop {
                let rest_from = take_until - start;
                let rest = slice(
                    &frame,
                    start,
                    as_index(rest_from),
                    as_index(stop - take_until),
                );
                self.tracks[index].held.push_front(rest);
            }
            if let Sent::Cancelled = self.send(index, piece) {
                return Sent::Cancelled;
            }
            self.tracks[index].forwarded_until = Some(take_until);
            if !self.tracks[index].open() {
                return Sent::Ok;
            }
            if take_until < stop {
                break;
            }
        }
        self.close_if_complete(index);
        Sent::Ok
    }

    /// Close track `index` once the video has ended and its audio reached
    /// the end: drop what follows.
    fn close_if_complete(&mut self, index: usize) {
        let Some(end) = self.end else {
            return;
        };
        let track = &mut self.tracks[index];
        let reached = track.forwarded_until.is_some_and(|at| at >= end)
            || track.held.front().is_some_and(|frame| {
                frame
                    .frame
                    .pts
                    .rescale(ENGINE_SAMPLE_RATE)
                    .is_ok_and(|at| at.ticks >= end)
            });
        if reached {
            let after: u64 = track
                .held
                .iter()
                .map(|frame| u64::from(frame.frame.samples_per_channel))
                .sum();
            track.report.samples_after_end += after;
            track.report.reached_end = true;
            track.close();
        }
    }

    fn pump_all(&mut self) -> Sent {
        for index in 0..self.tracks.len() {
            if let Sent::Cancelled = self.pump(index) {
                return Sent::Cancelled;
            }
        }
        Sent::Ok
    }
}

impl GateRun {
    fn new(
        taps: Vec<Receiver<CapturedAudioFrame>>,
        outputs: Vec<Sender<CapturedAudioFrame>>,
        mixed_down: Vec<bool>,
        on_demand: Option<OnDemand>,
        cancel: CancellationToken,
    ) -> Self {
        let waiting = on_demand.as_ref().map_or(0, |on_demand| on_demand.tracks);
        Self {
            tracks: taps
                .into_iter()
                .zip(outputs)
                .zip(mixed_down.into_iter().chain(std::iter::repeat(false)))
                .map(|((tap, output), mixed_down)| {
                    let mut track = Track::waiting();
                    track.join(JoinedTrack {
                        tap,
                        output,
                        mixed_down,
                        fit: None,
                    });
                    track
                })
                .chain(std::iter::repeat_with(Track::waiting).take(waiting))
                .collect(),
            origin: None,
            progress: None,
            end: None,
            on_demand,
            cancel,
        }
    }

    /// Have the tracks on demand opened when something takes them, and
    /// close them when nothing does any more. Called for each block that
    /// comes.
    fn follow_demand(&mut self) {
        let Some(on_demand) = &self.on_demand else {
            return;
        };
        // Once the video has ended nothing joins, and what is open ends
        // with it.
        if self.end.is_some() {
            return;
        }
        let first = self.tracks.len() - on_demand.tracks;
        if !self.tracks[first..].iter().any(Track::open) {
            if (on_demand.wanted)() {
                on_demand.late.ask();
            }
        } else if !(on_demand.wanted)() && on_demand.late.close_unless(&on_demand.wanted) {
            for track in &mut self.tracks[first..] {
                track.close();
                track.report.at_rest = true;
            }
        }
    }

    /// Take in the video's timeline; `Some` stops the gate.
    fn on_timeline(
        &mut self,
        news: TimelineSnapshot,
        disconnected: bool,
        deadline: &mut Option<Instant>,
        end_grace: Duration,
    ) -> Option<AudioGateExit> {
        if self.origin.is_none() && news.origin.is_some() {
            self.origin = news.origin;
            debug!(origin = ?self.origin, "recording audio origin");
        }
        self.progress = self.progress.max(news.progress);
        if self.end.is_none() && news.end.is_some() {
            self.end = news.end;
            debug!(end = ?self.end, "recording audio end");
            *deadline = Some(Instant::now() + end_grace);
        }
        if disconnected && self.end.is_none() {
            // No end will come: the video stopped without a frame or
            // without a flush.
            for track in &mut self.tracks {
                track.close();
            }
            return Some(if self.origin.is_none() {
                AudioGateExit::NoVideo
            } else {
                AudioGateExit::VideoStopped
            });
        }
        match self.pump_all() {
            Sent::Cancelled => Some(AudioGateExit::Cancelled),
            Sent::Ok => None,
        }
    }

    /// Queue a tap block of track `index` and forward what the video
    /// allows.
    fn on_frame(&mut self, index: usize, frame: CapturedAudioFrame, hold_blocks: usize) -> Sent {
        let track = &mut self.tracks[index];
        track.held.push_back(frame);
        if track.held.len() <= hold_blocks {
            return self.pump(index);
        }
        if self.origin.is_none() {
            track.held.pop_front();
            track.report.blocks_dropped_waiting += 1;
            return Sent::Ok;
        }
        // The video lags too far behind: let the oldest block through
        // rather than lose it.
        let oldest_end = track.held.front().and_then(|frame| {
            let start = frame.frame.pts.rescale(ENGINE_SAMPLE_RATE).ok()?.ticks;
            Some(start + i64::from(frame.frame.samples_per_channel))
        });
        track.report.blocks_forwarded_early += 1;
        self.pump_to(index, oldest_end)
    }
}

fn as_index(value: i64) -> usize {
    usize::try_from(value).unwrap_or(0)
}

impl AudioGate {
    /// Run the gate on a new named thread.
    pub fn spawn(
        self,
        thread_name: impl Into<String>,
    ) -> std::io::Result<JoinHandle<AudioGateReport>> {
        std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || self.run())
    }

    /// Hold, trim and forward until every track is closed.
    #[must_use]
    #[allow(clippy::too_many_lines)] // One loop, one arm a source.
    pub fn run(self) -> AudioGateReport {
        let AudioGate {
            taps,
            outputs,
            mixed_down,
            events,
            hold_blocks,
            end_grace,
            pause,
            on_demand,
            cancel,
        } = self;
        let joined = on_demand.as_ref().map(|late| late.joined.clone());
        let mut run = GateRun::new(taps, outputs, mixed_down, on_demand, cancel);
        let mut wake = Some(events.wake.clone());
        let mut deadline: Option<Instant> = None;
        let cancel = run.cancel.receiver().clone();
        let exit = loop {
            if !run.tracks.iter().any(Track::open) {
                break if run.origin.is_none() {
                    AudioGateExit::NoVideo
                } else {
                    AudioGateExit::Ended
                };
            }
            // Sound that waits for the video has this thread woken by it.
            let holding = run.tracks.iter().any(|track| !track.held.is_empty());
            let progress = events.hold(holding);
            if holding && wake.is_some() && progress > run.progress {
                run.progress = progress;
                if let Sent::Cancelled = run.pump_all() {
                    break AudioGateExit::Cancelled;
                }
                continue;
            }
            // `Select` matches a receive with the very receiver it was
            // registered with, so it works on these local handles while
            // the tracks stay free to change.
            let taps: Vec<(usize, Receiver<CapturedAudioFrame>)> = run
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(index, track)| track.tap.clone().map(|tap| (index, tap)))
                .collect();
            let timeline = wake.clone();
            let mut select = Select::new();
            for (_, tap) in &taps {
                select.recv(tap);
            }
            let timeline_index = timeline.as_ref().map(|receiver| select.recv(receiver));
            let joining = joined.as_ref().map(|joined| select.recv(joined));
            let cancelled = select.recv(&cancel);
            let selected = match deadline {
                Some(at) => select.select_deadline(at).ok(),
                None => Some(select.select()),
            };
            let Some(operation) = selected else {
                // The grace period is over: close what is left.
                warn!("audio did not reach the end of the video in time");
                for track in &mut run.tracks {
                    track.close();
                }
                break AudioGateExit::Ended;
            };
            let index = operation.index();
            if index == cancelled {
                let _ = operation.recv(&cancel);
                break AudioGateExit::Cancelled;
            }
            if Some(index) == joining {
                let track = joined.as_ref().and_then(|from| operation.recv(from).ok());
                // One that comes once the video has ended is let go of: a
                // stop waits for nothing that only just began.
                if let Some((index, track)) = track.filter(|_| run.end.is_none()) {
                    if let Some(slot) = run.tracks.get_mut(index) {
                        slot.join(track);
                    }
                }
                continue;
            }
            if Some(index) == timeline_index {
                let Some(receiver) = timeline.as_ref() else {
                    continue;
                };
                let disconnected = operation.recv(receiver).is_err();
                let news = events.snapshot();
                if let Some(exit) = run.on_timeline(news, disconnected, &mut deadline, end_grace) {
                    break exit;
                }
                if disconnected || run.end.is_some() {
                    // The end is known: no more news matters.
                    wake = None;
                }
                continue;
            }
            let (track_index, tap) = &taps[index];
            let track_index = *track_index;
            if let Ok(frame) = operation.recv(tap) {
                run.follow_demand();
                // The video went on without waking this thread.
                run.progress = run.progress.max(events.progress());
                let kept = match &pause {
                    Some(pause) => paused_pieces(pause, frame),
                    None => vec![frame],
                };
                if kept.into_iter().any(|piece| {
                    matches!(
                        run.on_frame(track_index, piece, hold_blocks),
                        Sent::Cancelled
                    )
                }) {
                    break AudioGateExit::Cancelled;
                }
            } else {
                // The tap closed (engine stopped): the track ends here.
                warn!(track = track_index, "audio tap closed during the recording");
                run.tracks[track_index].close();
            }
        };
        if exit == AudioGateExit::Cancelled {
            for track in &mut run.tracks {
                track.close();
            }
        }
        let report = AudioGateReport {
            exit,
            origin: run.origin,
            end: run.end,
            tracks: run.tracks.iter().map(|track| track.report).collect(),
        };
        debug!(?report, "audio gate stopped");
        report
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, unbounded};
    use openrecord_domain::audio_routing::{default_document, validate};
    use openrecord_media_core::ChannelLayout;

    use super::*;

    use crate::cancellation::cancellation_pair;
    use crate::ports::capture::CaptureSourceId;

    /// A mono block of 480 samples whose values are their own sample
    /// times (as f32), so a test can see where a cut landed.
    fn block(start: i64) -> CapturedAudioFrame {
        #[allow(clippy::cast_precision_loss)]
        let data: Vec<u8> = (start..start + 480)
            .flat_map(|n| (n as f32).to_le_bytes())
            .collect();
        let pts = Timestamp::new(start, ENGINE_SAMPLE_RATE);
        CapturedAudioFrame {
            frame: AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Mono,
                sample_rate: ENGINE_SAMPLE_RATE,
                samples_per_channel: 480,
                data: Arc::from(data),
                pts,
            },
            source: CaptureSourceId::new("tap"),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    }

    fn values(frame: &CapturedAudioFrame) -> Vec<f32> {
        frame
            .frame
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    struct Harness {
        taps: Vec<Sender<CapturedAudioFrame>>,
        outputs: Vec<Receiver<CapturedAudioFrame>>,
        events: TimelineSender,
        gate: JoinHandle<AudioGateReport>,
        _canceller: crate::cancellation::Canceller,
    }

    /// Wait until `done` holds, at most 10 s; panics with `what`.
    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn harness(tracks: usize, hold_blocks: usize) -> Harness {
        let mut taps = Vec::new();
        let mut tap_rx = Vec::new();
        let mut outputs = Vec::new();
        let mut output_tx = Vec::new();
        for _ in 0..tracks {
            let (tx, rx) = unbounded();
            taps.push(tx);
            tap_rx.push(rx);
            let (tx, rx) = unbounded();
            output_tx.push(tx);
            outputs.push(rx);
        }
        let (events, events_rx) = timeline();
        let (canceller, cancel) = cancellation_pair();
        let gate = AudioGate {
            taps: tap_rx,
            outputs: output_tx,
            mixed_down: Vec::new(),
            events: events_rx,
            hold_blocks,
            end_grace: Duration::from_secs(5),
            pause: None,
            on_demand: None,
            cancel,
        }
        .spawn("test-gate")
        .unwrap();
        Harness {
            taps,
            outputs,
            events,
            gate,
            _canceller: canceller,
        }
    }

    #[test]
    fn tracks_start_and_end_with_the_video_to_the_sample() {
        let h = harness(2, 100);
        // Blocks from sample 0; the video starts at 1/30 s * 3 = 4800
        // samples... at 1000 + 1/3 of a block, as a 30 fps grid often is.
        for start in (0..4800).step_by(480) {
            for tap in &h.taps {
                tap.send(block(start)).unwrap();
            }
        }
        // First video frame at 5/30 s = 8000 samples: not a block edge
        // (8000 = 16 x 480 + 320).
        std::thread::sleep(Duration::from_millis(20));
        h.events.send(TimelineEvent::Origin(Timestamp::new(5, 30)));
        for start in (4800..20_000).step_by(480) {
            for tap in &h.taps {
                tap.send(block(start)).unwrap();
            }
        }
        // The video ends at 11/30 s = 17600 samples (36 x 480 + 320).
        h.events.send(TimelineEvent::End(Timestamp::new(11, 30)));
        let report = h.gate.join().unwrap();
        assert_eq!(report.exit, AudioGateExit::Ended);
        assert_eq!((report.origin, report.end), (Some(8000), Some(17_600)));
        for (index, output) in h.outputs.iter().enumerate() {
            let frames: Vec<_> = output.try_iter().collect();
            let samples: Vec<f32> = frames.iter().flat_map(values).collect();
            #[allow(clippy::cast_precision_loss)]
            let expected: Vec<f32> = (8000..17_600).map(|n| n as f32).collect();
            assert_eq!(samples, expected, "track {index}: exactly [T0, E)");
            assert_eq!(
                frames[0].frame.pts,
                Timestamp::new(8000, ENGINE_SAMPLE_RATE)
            );
            assert_eq!(frames[0].frame.samples_per_channel, 160);
            let track = report.tracks[index];
            assert_eq!(track.samples_forwarded, 9600);
            assert_eq!(track.samples_before_origin, 8000);
            assert!(track.reached_end);
            assert!(track.samples_after_end >= 160);
        }
    }

    #[test]
    fn blocks_beyond_the_hold_limit_are_dropped_while_waiting() {
        let h = harness(1, 4);
        for start in (0..4800).step_by(480) {
            h.taps[0].send(block(start)).unwrap();
        }
        // Every block reaches the gate before the origin: the gate takes
        // a block and holds or drops it in one step, so an empty tap is
        // one it has handled (a fixed sleep failed on a loaded machine).
        wait_for("the gate to take every block", || h.taps[0].is_empty());
        h.events
            .send(TimelineEvent::Origin(Timestamp::new(0, ENGINE_SAMPLE_RATE)));
        h.events
            .send(TimelineEvent::End(Timestamp::new(4800, ENGINE_SAMPLE_RATE)));
        let report = h.gate.join().unwrap();
        // Ten blocks arrived, four were held: the first six are gone, so
        // the track starts late (the muxer leaves the gap at its start).
        assert_eq!(report.tracks[0].blocks_dropped_waiting, 6);
        let first = h.outputs[0].try_iter().next().unwrap();
        assert_eq!(first.frame.pts.ticks, 2880);
    }

    #[test]
    fn audio_goes_ahead_of_a_video_that_lags_beyond_the_hold_limit() {
        let h = harness(1, 4);
        h.events
            .send(TimelineEvent::Origin(Timestamp::new(0, ENGINE_SAMPLE_RATE)));
        h.events.send(TimelineEvent::Progress(Timestamp::new(
            960,
            ENGINE_SAMPLE_RATE,
        )));
        // The first block leaves once the gate has read the progress.
        h.taps[0].send(block(0)).unwrap();
        wait_for("the first block", || h.outputs[0].len() == 1);
        for start in (480..4800).step_by(480) {
            h.taps[0].send(block(start)).unwrap();
        }
        wait_for("the blocks past the hold limit", || {
            h.taps[0].is_empty() && h.outputs[0].len() >= 6
        });
        // Two blocks within the video's progress, then four held: the
        // other four went ahead, none was lost.
        let forwarded: Vec<_> = h.outputs[0].try_iter().collect();
        assert_eq!(forwarded.len(), 6);
        assert_eq!(forwarded[5].frame.pts.ticks, 2400);
        h.events
            .send(TimelineEvent::End(Timestamp::new(4800, ENGINE_SAMPLE_RATE)));
        let report = h.gate.join().unwrap();
        assert_eq!(report.tracks[0].blocks_forwarded_early, 4);
        assert_eq!(report.tracks[0].blocks_dropped_waiting, 0);
        assert_eq!(report.tracks[0].samples_forwarded, 4800);
        assert_eq!(h.outputs[0].try_iter().count(), 4);
    }

    #[test]
    fn a_video_without_frames_or_without_an_end_closes_the_tracks() {
        let h = harness(2, 10);
        h.taps[0].send(block(0)).unwrap();
        drop(h.events);
        let report = h.gate.join().unwrap();
        assert_eq!(report.exit, AudioGateExit::NoVideo);
        assert_eq!(h.outputs[0].try_iter().count(), 0);

        let h = harness(1, 10);
        h.events.send(TimelineEvent::Origin(Timestamp::new(0, 30)));
        h.taps[0].send(block(0)).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        drop(h.events);
        let report = h.gate.join().unwrap();
        assert_eq!(report.exit, AudioGateExit::VideoStopped);
        assert_eq!(
            h.outputs[0].try_iter().count(),
            0,
            "nothing passes before the video has progressed"
        );
    }

    #[test]
    fn audio_never_runs_ahead_of_the_video() {
        let h = harness(1, 100);
        h.events
            .send(TimelineEvent::Origin(Timestamp::new(0, ENGINE_SAMPLE_RATE)));
        for start in (0..9600).step_by(480) {
            h.taps[0].send(block(start)).unwrap();
        }
        // The video has reached 0.1 s (4800 samples) only.
        h.events
            .send(TimelineEvent::Progress(Timestamp::new(3, 30)));
        // Wait for what the video allows rather than for a fixed time,
        // which failed on a loaded machine; then the gate has taken every
        // block and still holds the rest.
        let mut early: u32 = 0;
        wait_for("the audio up to the video", || {
            early += h.outputs[0]
                .try_iter()
                .map(|frame| frame.frame.samples_per_channel)
                .sum::<u32>();
            early >= 4800 && h.taps[0].is_empty()
        });
        early += h.outputs[0]
            .try_iter()
            .map(|frame| frame.frame.samples_per_channel)
            .sum::<u32>();
        assert_eq!(early, 4800);
        // It ends at 0.15 s: 7200 samples in all, and the track closes.
        h.events
            .send(TimelineEvent::End(Timestamp::new(7200, ENGINE_SAMPLE_RATE)));
        let report = h.gate.join().unwrap();
        assert_eq!(report.exit, AudioGateExit::Ended);
        let late: u32 = h.outputs[0]
            .try_iter()
            .map(|frame| frame.frame.samples_per_channel)
            .sum();
        assert_eq!(early + late, 7200);
        assert_eq!(report.tracks[0].samples_after_end, 2400);
    }

    #[test]
    fn the_video_wakes_the_gate_only_for_sound_that_waits_for_it() {
        let at = |samples| Timestamp::new(samples, ENGINE_SAMPLE_RATE);
        let (events, events_rx) = timeline();
        // Nobody holds sound: the progress is there to be read.
        events.send(TimelineEvent::Progress(at(480)));
        assert!(events_rx.wake.is_empty());
        assert_eq!(events_rx.progress(), Some(480));
        // Told before the gate waits, or after it began to.
        assert_eq!(events_rx.hold(true), Some(480));
        events.send(TimelineEvent::Progress(at(960)));
        assert!(events_rx.wake.try_recv().is_ok());
        events_rx.hold(false);
        // Where the video starts and ends always is.
        for event in [TimelineEvent::Origin(at(0)), TimelineEvent::End(at(960))] {
            events.send(event);
            assert!(events_rx.wake.try_recv().is_ok(), "{event:?}");
        }
    }

    #[test]
    fn sound_passes_as_soon_as_the_video_did_however_they_interleave() {
        // The picture and the sound of each step come from two threads, so
        // that each side is often between the other's two looks.
        const STEPS: i64 = 20_000;
        let h = harness(1, 1_000);
        let at = |samples| Timestamp::new(samples, ENGINE_SAMPLE_RATE);
        h.events.send(TimelineEvent::Origin(at(0)));
        let (tap, output) = (h.taps[0].clone(), h.outputs[0].clone());
        let events = Arc::new(h.events);
        let video = Arc::clone(&events);
        let (go, step) = bounded::<i64>(0);
        let pictures = std::thread::spawn(move || {
            for start in step {
                video.send(TimelineEvent::Progress(Timestamp::new(
                    start + 480,
                    ENGINE_SAMPLE_RATE,
                )));
            }
        });
        for start in (0..STEPS).map(|step| step * 480) {
            go.send(start).unwrap();
            tap.send(block(start)).unwrap();
            // Nothing else comes to free it: a wake lost would hold it.
            let passed = output
                .recv_timeout(Duration::from_secs(10))
                .expect("the sound of a picture that passed is let through");
            assert_eq!(passed.frame.pts.ticks, start);
        }
        drop(go);
        pictures.join().unwrap();
        // All of it passed already: this ends the gate.
        events.send(TimelineEvent::End(at(STEPS * 480)));
        assert!(h.gate.join().unwrap().tracks[0].reached_end);
    }

    #[test]
    fn a_stereo_frame_becomes_the_mean_of_its_channels() {
        let stereo = |format, data: Vec<u8>| CapturedAudioFrame {
            frame: AudioFrame {
                format,
                layout: ChannelLayout::Stereo,
                sample_rate: ENGINE_SAMPLE_RATE,
                samples_per_channel: 2,
                data: Arc::from(data),
                pts: Timestamp::new(960, ENGINE_SAMPLE_RATE),
            },
            ..block(0)
        };
        let floats = |values: [f32; 4]| values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let shorts: Vec<u8> = [16_384_i16, 0, -32_768, 0]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        for frame in [
            stereo(SampleFormat::F32Interleaved, floats([0.5, 0.0, -1.0, 0.0])),
            stereo(SampleFormat::F32Planar, floats([0.5, -1.0, 0.0, 0.0])),
            stereo(SampleFormat::I16Interleaved, shorts),
        ] {
            let mono = to_mono(frame).frame;
            assert_eq!(mono.layout, ChannelLayout::Mono);
            assert_eq!(mono.format, SampleFormat::F32Interleaved);
            assert_eq!((mono.samples_per_channel, mono.pts.ticks), (2, 960));
            let expected: Vec<u8> = [0.25_f32, -0.5]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            assert_eq!(&mono.data[..], &expected[..]);
        }
        // A mono frame is left alone.
        assert_eq!(to_mono(block(7)).frame.data, block(7).frame.data);
    }

    /// A late track whose tap and encoder input the test holds, each
    /// opening sent to `opened`.
    type Opened = (Sender<CapturedAudioFrame>, Receiver<CapturedAudioFrame>);

    fn late_track(opened: Sender<Opened>) -> (OnDemand, Arc<LateTracks>, Arc<AtomicBool>) {
        let (late, joined, _packets) = LateTracks::new(Box::new(move |_| {
            let (tap_tx, tap) = unbounded();
            let (output, output_rx) = unbounded();
            let (_, packets) = unbounded();
            let _ = opened.send((tap_tx, output_rx));
            Ok(vec![OpenedTrack {
                index: 1,
                joined: JoinedTrack {
                    tap,
                    output,
                    mixed_down: false,
                    fit: None,
                },
                packets,
                handle: None,
            }])
        }));
        let live = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&live);
        let on_demand = OnDemand {
            tracks: 1,
            wanted: Box::new(move || asked.load(Ordering::Acquire)),
            late: Arc::clone(&late),
            joined,
        };
        (on_demand, late, live)
    }

    #[test]
    fn a_track_is_open_only_while_something_takes_it() {
        let (tap, tap_rx) = unbounded();
        let (output_tx, output) = unbounded();
        let (events, events_rx) = timeline();
        let (_canceller, cancel) = cancellation_pair();
        let (opened_tx, opened) = unbounded();
        let (on_demand, late, live) = late_track(opened_tx);
        let gate = AudioGate {
            taps: vec![tap_rx],
            outputs: vec![output_tx],
            mixed_down: Vec::new(),
            events: events_rx,
            hold_blocks: 100,
            end_grace: Duration::from_secs(5),
            pause: None,
            on_demand: Some(on_demand),
            cancel,
        }
        .spawn("test-gate")
        .unwrap();
        events.send(TimelineEvent::Origin(Timestamp::new(0, 30)));
        events.send(TimelineEvent::Progress(Timestamp::new(30, 30)));
        let step = |start: i64| {
            tap.send(block(start)).unwrap();
            let taken = output.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(taken.frame.pts.ticks, start);
        };
        for start in [0, 480, 960] {
            step(start);
        }
        assert!(opened.is_empty(), "nothing takes it: it is not open");

        // Something does: the next block has it opened, beside the gate.
        live.store(true, Ordering::Release);
        step(1_440);
        let (late_tap, late_output) = opened.recv_timeout(Duration::from_secs(5)).unwrap();
        for start in [1_440, 1_920, 2_400] {
            late_tap.send(block(start)).unwrap();
        }
        for start in [1_440, 1_920, 2_400] {
            let taken = late_output.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(taken.frame.pts.ticks, start, "none is left out");
        }

        // Nothing does any more: it closes, and the recorded one goes on.
        live.store(false, Ordering::Release);
        step(2_880);
        assert!(late_output.recv_timeout(Duration::from_secs(5)).is_err());
        assert!(!late.is_open());
        step(3_360);

        // Opened by who wants it, not by the gate, it is not opened twice.
        live.store(true, Ordering::Release);
        late.open().unwrap();
        step(3_840);
        assert_eq!(opened.len(), 1);

        events.send(TimelineEvent::End(Timestamp::new(3, 30)));
        drop(opened.try_recv().unwrap());
        tap.send(block(4_800)).unwrap();
        let report = gate.join().unwrap();
        assert_eq!(report.exit, AudioGateExit::Ended);
        assert!(report.tracks[0].reached_end && !report.tracks[0].at_rest);
    }

    #[test]
    fn a_stop_waits_for_no_track_that_is_not_open() {
        let (tap, tap_rx) = unbounded();
        let (output_tx, output) = unbounded();
        let (events, events_rx) = timeline();
        let (_canceller, cancel) = cancellation_pair();
        let (opened_tx, opened) = unbounded();
        let (on_demand, _late, _live) = late_track(opened_tx);
        let gate = AudioGate {
            taps: vec![tap_rx],
            outputs: vec![output_tx],
            mixed_down: Vec::new(),
            events: events_rx,
            hold_blocks: 100,
            // Waited for, it would hold the gate for longer than the test.
            end_grace: Duration::from_secs(600),
            pause: None,
            on_demand: Some(on_demand),
            cancel,
        }
        .spawn("test-gate")
        .unwrap();
        events.send(TimelineEvent::Origin(Timestamp::new(0, 30)));
        events.send(TimelineEvent::End(Timestamp::new(1, 30)));
        for start in (0..1_920).step_by(480) {
            // The last one or two come to a gate that has ended.
            let _ = tap.send(block(start));
        }
        let gate = gate.join().unwrap();
        assert_eq!(output.try_iter().count(), 4);
        assert!(opened.is_empty());
        assert!(gate.tracks[1].at_rest && !gate.tracks[1].reached_end);
        // Nothing of the recording is missing for it.
        let ended = EncodeLoopReport {
            frames_encoded: 4,
            frames_skipped_busy: 0,
            frames_paused: 0,
            packets_forwarded: 4,
            feed_to_packet: crate::services::encode_loop::LatencyHistogram::default(),
            frames_over_budget: 0,
            output: crate::services::encode_loop::EncodeOutput::default(),
            exit: EncodeLoopExit::InputClosed,
        };
        let track = |index: usize, encode| AudioTrackReport {
            name: String::new(),
            gate: gate.tracks[index],
            packets: 0,
            encode,
        };
        let tracks = vec![track(0, Some(ended)), track(1, None)];
        assert!(AudioRecordingReport { gate, tracks }.healthy());
    }

    #[test]
    fn a_mix_that_changed_layout_keeps_the_channels_its_encoder_takes() {
        let stereo = CapturedAudioFrame {
            frame: AudioFrame {
                layout: ChannelLayout::Stereo,
                samples_per_channel: 2,
                data: [1.0_f32, 2.0, 3.0, 4.0]
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect(),
                ..block(7).frame
            },
            ..block(7)
        };
        let wide = in_layout(stereo.clone(), ChannelLayout::FivePointOne);
        assert_eq!(wide.frame.layout, ChannelLayout::FivePointOne);
        assert_eq!(wide.frame.pts, stereo.frame.pts);
        assert_eq!(
            values(&wide),
            [1.0, 2.0, 0.0, 0.0, 0.0, 0.0, 3.0, 4.0, 0.0, 0.0, 0.0, 0.0]
        );
        let back = in_layout(wide, ChannelLayout::Stereo);
        assert_eq!(back.frame.data, stereo.frame.data);
        assert_eq!(values(&in_layout(back, ChannelLayout::Mono)), [1.0, 3.0]);
    }

    #[test]
    fn cancellation_stops_a_blocked_gate() {
        let (tap, tap_rx) = unbounded();
        let (output_tx, _output) = bounded(1);
        let (events, events_rx) = timeline();
        let (canceller, cancel) = cancellation_pair();
        let gate = AudioGate {
            taps: vec![tap_rx],
            outputs: vec![output_tx],
            mixed_down: vec![false],
            events: events_rx,
            hold_blocks: 10,
            end_grace: Duration::from_secs(5),
            pause: None,
            on_demand: None,
            cancel,
        }
        .spawn("test-gate")
        .unwrap();
        events.send(TimelineEvent::Origin(Timestamp::new(0, 30)));
        events.send(TimelineEvent::Progress(Timestamp::new(3, 30)));
        for start in (0..4800).step_by(480) {
            tap.send(block(start)).unwrap();
        }
        // The encoder queue holds one block: the gate blocks on the next.
        std::thread::sleep(Duration::from_millis(50));
        canceller.cancel();
        assert_eq!(gate.join().unwrap().exit, AudioGateExit::Cancelled);
    }

    #[test]
    fn the_probe_reports_the_first_frame_and_the_end_of_the_last() {
        struct Nothing;
        impl EncodeSession for Nothing {
            type Input = CapturedVideoFrame;
            fn feed(&mut self, _input: &CapturedVideoFrame) -> Result<(), EncoderError> {
                Ok(())
            }
            fn drain(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
                Ok(())
            }
            fn flush(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
                Ok(())
            }
        }
        let frame = |slot: i64| CapturedVideoFrame {
            frame: openrecord_media_core::VideoFrame::Cpu {
                format: openrecord_media_core::PixelFormat::I420,
                width: 2,
                height: 2,
                stride: 2,
                data: Arc::from(vec![0_u8; 6]),
                color_space: openrecord_media_core::ColorSpace::BT709_SDR,
                pts: Timestamp::new(slot, 30),
            },
            source: CaptureSourceId::new("video"),
            capture_pts: Timestamp::new(slot, 30),
            dropped_since_last: 0,
        };
        let (events, received) = timeline();
        let mut probe = OriginProbe::new(Nothing, FrameRate::FPS_30, events);
        for slot in 7..10 {
            probe.feed(&frame(slot)).unwrap();
        }
        probe.flush(&mut Vec::new()).unwrap();
        drop(probe);
        assert_eq!(
            received.snapshot(),
            TimelineSnapshot {
                origin: Some(7 * 1600),
                progress: Some(10 * 1600),
                end: Some(10 * 1600),
            }
        );
        // The probe is gone: the reader sees the disconnection after the
        // pending wake-up.
        assert!(received.wake.recv().is_ok());
        assert!(received.wake.recv().is_err());
    }

    #[test]
    fn plans_follow_the_routing_document() {
        let document = default_document();
        let routing = validate(&document).unwrap();
        let plan =
            AudioRecordingPlan::from_routing(&routing, BackendId::new("windows.mf.aac")).unwrap();
        plan.validate().unwrap();
        assert!(!plan.tracks.is_empty());
        assert_eq!(plan.tracks.iter().filter(|t| t.default).count(), 1);
        let first = &plan.tracks[0];
        assert_eq!(first.encoder.codec, AudioCodec::Aac);
        assert_eq!(first.encoder.sample_rate, ENGINE_SAMPLE_RATE);
        assert_eq!(first.frame_samples, AAC_FRAME_SAMPLES);
        let container = plan.container_track(0, None, 1024);
        assert_eq!(container.priming_samples, 1024);
        assert_eq!(container.timescale, ENGINE_SAMPLE_RATE);
        assert_eq!(container.avg_bitrate, first.encoder.bitrate_kbps * 1000);

        let mut empty = plan.clone();
        empty.tracks.clear();
        assert!(empty.validate().is_err());
        let mut two_defaults = plan.clone();
        two_defaults.tracks.push(two_defaults.tracks[0].clone());
        assert!(two_defaults.validate().is_err());
    }

    #[test]
    fn the_streamed_mix_is_a_recorded_track_or_one_of_its_own() {
        use openrecord_domain::audio_routing::MixRef;
        let backend = || BackendId::new("windows.mf.aac");
        // The default routing streams the Master bus: a track of its own.
        let mut document = default_document();
        let plan = |document: &openrecord_domain::audio_routing::RoutingDocument| {
            let routing = validate(document).unwrap();
            let mut plan = AudioRecordingPlan::from_routing(&routing, backend()).unwrap();
            let streamed = plan.add_stream(&routing);
            plan.validate().unwrap();
            (plan, streamed)
        };
        let (master, streamed) = plan(&document);
        let recorded = document.routes.recording.len();
        assert_eq!(streamed, Some(recorded));
        assert_eq!(master.tracks.len(), recorded + 1);
        let stream = &master.tracks[recorded];
        assert!(matches!(stream.tap, TapId::Bus(_)));
        assert!(!stream.default);
        assert_eq!(stream.encoder.bitrate_kbps, STREAM_BITRATE_KBPS);

        // A recorded track is streamed as it is.
        let second = document.routes.recording[1].track;
        document.routes.streaming = Some(MixRef::Track(second));
        let (same, streamed) = plan(&document);
        assert_eq!(streamed, Some(1));
        assert_eq!(same.tracks.len(), recorded);

        // No streaming mix: the default track.
        document.routes.streaming = None;
        let (default, streamed) = plan(&document);
        let index = default.tracks.iter().position(|t| t.default).unwrap();
        assert_eq!(streamed, Some(index));
        assert_eq!(default.tracks.len(), recorded);
    }

    #[test]
    fn each_track_is_planned_in_its_layout_and_one_the_encoder_refuses_is_named() {
        let backend = || BackendId::new("windows.mf.aac");
        let mut document = default_document();
        let (mono, surround) = (document.tracks[1].id, document.tracks[2].id);
        for (track, layout) in [
            (mono, ChannelLayout::Mono),
            (surround, ChannelLayout::FivePointOne),
        ] {
            let command = document.set_track_layout_command(track, layout).unwrap();
            command.apply(&mut document).unwrap();
        }
        let plan = |document: &openrecord_domain::audio_routing::RoutingDocument| {
            AudioRecordingPlan::from_routing(&validate(document).unwrap(), backend()).unwrap()
        };
        let planned = plan(&document);
        planned.validate().unwrap();
        let settings: Vec<(u8, u32)> = planned
            .tracks
            .iter()
            .map(|track| (track.encoder.channels, track.encoder.bitrate_kbps))
            .collect();
        // Stereo keeps 160 kbit/s, which mono takes too; 5.1 got 768.
        assert_eq!(settings[..3], [(2, 160), (1, 160), (6, 768)]);
        for (index, channels) in [(0, 2), (1, 1), (2, 6)] {
            let track = planned.container_track(index, None, 0);
            assert_eq!(track.channels, channels);
            assert_eq!(track.avg_bitrate, settings[index].1 * 1000);
        }

        // 7.1: the routing is valid and runs, but a recording of it is
        // refused by the plan, naming the track.
        let name = document.tracks[2].name.clone();
        let command = document
            .set_track_layout_command(surround, ChannelLayout::SevenPointOne)
            .unwrap();
        command.apply(&mut document).unwrap();
        let wide = plan(&document);
        assert_eq!(wide.tracks[2].encoder.channels, 8);
        assert_eq!(
            wide.validate(),
            Err(format!("track {name} is 7.1, which AAC-LC cannot encode"))
        );
        // A plan that keeps the streamed mix alone (Go Live without
        // Record) still starts.
        let mut streamed = wide.clone();
        streamed.tracks.truncate(1);
        streamed.validate().unwrap();

        // A bitrate the encoder does not take for the layout.
        let command = document
            .set_track_layout_command(surround, ChannelLayout::Stereo)
            .unwrap();
        command.apply(&mut document).unwrap();
        let entry = document
            .routes
            .recording
            .iter_mut()
            .find(|entry| entry.track == mono)
            .unwrap();
        entry.encoding.bitrate_kbps = 100;
        let name = document.tracks[1].name.clone();
        assert_eq!(
            plan(&document).validate(),
            Err(format!(
                "track {name} is recorded at 100 kbit/s, which AAC-LC does not accept for \
                 mono: it takes 96, 128, 160, 192 kbit/s"
            ))
        );

        // A channel count no layout has, and a codec this check leaves to
        // its encoder.
        let mut odd = planned.tracks[0].clone();
        odd.encoder.channels = 3;
        assert_eq!(
            check_encodable(&odd),
            Err(format!(
                "track {} has 3 channels, which AAC-LC cannot encode",
                odd.name
            ))
        );
        odd.encoder.codec = AudioCodec::Flac;
        assert_eq!(check_encodable(&odd), Ok(()));
    }
}
