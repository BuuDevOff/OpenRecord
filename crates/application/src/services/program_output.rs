//! The program output: one capture, one canvas and one video encoder
//! shared by the recording and the stream (ADR-0072, after ADR-0061).
//!
//! [`ProgramPipeline`] runs the chain of a recording (ADR-0011, ADR-0012)
//! up to the encoder, then hands every packet to a fan-out thread. The
//! fan-out offers the packet to the stream first, through
//! [`StreamSink::push`], which never waits (ADR-0023), then sends it to
//! the recording's muxer through a bounded queue, blocking as a recording
//! always did. Nothing on the recording's side therefore waits on the
//! network: a stalled, congested or failed destination drops its own
//! packets in its own lane, and the recording still gets every packet.
//! The reverse holds only for a while: a muxer that stalls (a slow disk)
//! holds the fan-out, as it held the encoder before, but while a stream
//! is attached it does so for at most the stall limit
//! ([`RECORDING_STALL_LIMIT`], ADR-0246). Past it the recording is cut
//! off with what it wrote, says so ([`RecordingEnd::Stalled`]), and the
//! stream goes on. A recording alone keeps waiting: holding it back costs
//! no other output.
//!
//! [`ProgramOutputs`] keeps at most one pipeline and attaches a recording
//! and a stream to it, in either order. The first output starts the
//! pipeline; the last one to stop stops it. An output that joins a
//! running pipeline asks the encoder for a keyframe and starts there: a
//! recording discards the packets before it (counted, not lost) and its
//! timestamps start at zero; a stream's lanes wait for a keyframe on
//! their own.
//!
//! With [`ProgramAudio`] the pipeline also encodes audio tracks (ADR-0075):
//! each track reads its engine tap, is trimmed to the pipeline's video by
//! the gate of ADR-0022 and is encoded once, through the shared encoder
//! hub. The fan-out offers the stream's tracks to the stream and sends the
//! recorded tracks to the recording's muxer, from the recording's first
//! keyframe on, on the same timeline as its video.
//!
//! A stream may carry several audio tracks: the streaming mix, a mix per
//! destination and the VOD track ([`ProgramAudio::routed`], ADR-0136,
//! ADR-0152). Each is encoded once however many destinations publish it;
//! [`ProgramOutputs::start_stream_routed`] hands the streaming service
//! what each destination publishes, and every destination of one mix
//! receives the same encoded bytes.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Select, Sender};
use openrecord_domain::ids::{DestinationId, RecordingSessionId};
use openrecord_domain::recording::{RecordingCommand, RecordingSession, RecordingState};
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, Timestamp};
use thiserror::Error;
use tracing::{error, info, warn};

use crate::cancellation::{cancellation_pair, CancellationToken, Canceller};
use crate::ports::audio_engine::TapId;
use crate::ports::capture::{
    open_with_consent, CaptureEvent, CapturedVideoFrame, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor,
};
use crate::ports::compositor::FrameConverter;
use crate::ports::encoding::{
    AudioCodec, BackendId, EncodedPacket, EncoderError, EncodingPort, RateControlMode, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};
use crate::ports::muxing::{
    check_codecs, AudioTrackConfig, Codec, Container, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex, VideoTrackConfig,
};
use crate::ports::performance_reports::EncodedVideo;
use crate::ports::recorder::RecordedTracks;
use crate::ports::streaming::{AudioTrackInfo, NalFraming, StreamLayout, VideoTrackInfo};
use crate::services::audio_lead::{before, AudioLead};
use crate::services::audio_plan::opus_outputs::OPUS_FRAME_SAMPLES;
use crate::services::audio_plan::outputs::StreamAudio;
use crate::services::canvas_loop::{
    CanvasLoop, CanvasLoopExit, CanvasLoopReport, PacingConfig, PacingMeter, PacingMode,
    PacingStats,
};
use crate::services::clip_storage::guessed_kbps;
use crate::services::delay_live_audio::kept_lane::KeptMix;
use crate::services::delay_protection::slate::EmergencySlate;
use crate::services::destinations::{DestinationError, PublishTarget};
use crate::services::encode_loop::{
    spawn_encode_loop_metered, EncodeLoopExit, EncodeLoopOptions, EncodeLoopReport, EncodeMeter,
    EncodeProgress, EncodeSession, LatencyHistogram,
};
use crate::services::game_picture::{GamePicture, GAME_FRAME};
use crate::services::live::delay::{frames_per_second, SlateSource};
use crate::services::multitrack_mux::spawn_guarded_multitrack_mux_loop;
use crate::services::mux_loop::timestamp_guard::{
    TimestampGuard, TimestampReport, TimestampReportHandle,
};
use crate::services::mux_loop::{
    spawn_guarded_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
};
use crate::services::packet_store::hook::{StoreHook, StoreTap};
use crate::services::pause::{PauseError, PauseTimeline, PausedSession, PausedSpan};
use crate::services::recording::{
    spawn_split_mux_loop, KeyframeSignal, NextRecordingFile, RecordingError, RecordingOutput,
    SplitLimits, SplitLog, SplitPlan, SplitSetup, CANVAS_QUEUE_CAPACITY, RECORDING_TIMESCALE,
};
use crate::services::recording_audio::{
    timeline, AudioPackets, AudioRecordingReport, AudioRuntime, LateTracks, OpenedAudio,
    OriginProbe,
    RecordingAudio,
};
use crate::services::replay_buffer::{spawn_save, ReplayBuffer, ReplayError, StoredRates};
use crate::services::streaming::{
    AudioSelection, RetryError, StreamReport, StreamSession, StreamSink, StreamingError, TargetGate,
};

/// Name of the fan-out thread.
pub const FANOUT_THREAD: &str = "openrecord-fanout";

/// How long the fan-out waits for room in a recording's queue while a
/// stream is attached before it cuts the recording off (ADR-0246).
pub const RECORDING_STALL_LIMIT: Duration = Duration::from_secs(3);

/// How long a recording stopped while a stream goes on waits for the
/// sound of its last picture (ADR-0340). That sound is behind by the
/// engine's latency (30 ms), the packet being filled (21 ms of AAC or
/// PCM, 85 ms of FLAC) and the next one, which says the track is there:
/// about 70 ms with AAC, 200 ms with FLAC, and 370 ms at the longest
/// latency an engine takes. A second leaves a busy machine more than
/// twice that and still answers Stop.
pub const RECORDING_SOUND_LIMIT: Duration = Duration::from_secs(1);

/// Name of a recording's mux thread.
pub const MUX_THREAD: &str = "openrecord-mux";

/// Everything needed to start the program pipeline.
#[derive(Debug, Clone)]
pub struct ProgramPlan {
    /// Source to capture.
    pub source: VideoCaptureSourceDescriptor,
    /// Capture settings.
    pub capture: VideoCaptureConfig,
    /// Encoder backend to use.
    pub encoder_backend: BackendId,
    /// Encoder settings; size, pixel format and color space must match
    /// the converter's canvas. Its frame rate is the canvas rate.
    pub encoder: VideoEncoderConfig,
    /// See `RecordingPlan::repeat_after`.
    pub repeat_after: Option<Duration>,
    /// How the encoder delimits H.264 and HEVC NAL units, which says what
    /// the length size of its `avcC` or `hvcC` means to a stream.
    pub nal_framing: NalFraming,
    /// Capacity of the queue between the encoder and the fan-out, and of
    /// the queue between the fan-out and a recording's muxer.
    pub packet_queue_capacity: usize,
    /// How long a stop waits for the pipeline to drain before cancelling
    /// it.
    pub drain_timeout: Duration,
}

impl ProgramPlan {
    /// Check that the plan is consistent with the converter's canvas.
    fn validate(&self, converter: &dyn FrameConverter) -> Result<(), RecordingError> {
        let canvas = converter.canvas();
        let encoder = &self.encoder;
        if (canvas.width, canvas.height) != (encoder.width, encoder.height)
            || canvas.pixel_format != encoder.input_pixel_format
            || canvas.color_space != encoder.color_space
        {
            return Err(RecordingError::InvalidPlan(format!(
                "canvas {}x{} {:?} does not match encoder input {}x{} {:?}",
                canvas.width,
                canvas.height,
                canvas.pixel_format,
                encoder.width,
                encoder.height,
                encoder.input_pixel_format
            )));
        }
        if self.packet_queue_capacity == 0 {
            return Err(RecordingError::InvalidPlan(
                "packet queue capacity must be at least 1".into(),
            ));
        }
        if !encoder.frame_rate.is_valid() {
            return Err(RecordingError::InvalidPlan(
                "the canvas frame rate is not valid".into(),
            ));
        }
        Ok(())
    }
}

/// The audio tracks of the program pipeline (ADR-0075).
pub struct ProgramAudio {
    /// Every track the pipeline encodes, with the engine and the encoder
    /// hub. The first [`recorded`](Self::recorded) are written to a
    /// recording, in this order.
    pub audio: RecordingAudio,
    /// How many tracks, from the first, a recording holds.
    pub recorded: usize,
    /// The track the stream carries, if any: the streaming mix. With
    /// [`Self::routed`], the stream's first track when it is `Some`.
    pub streamed: Option<usize>,
    /// The stream's tracks when each destination may publish its own mix
    /// (ADR-0136, ADR-0152), as
    /// [`add_stream_outputs`](crate::services::audio_plan::outputs::add_stream_outputs)
    /// plans them: indices into the plan's tracks, and what each
    /// destination publishes. `None`: the stream carries
    /// [`Self::streamed`] alone, to every destination.
    pub routed: Option<StreamAudio>,
    /// What each destination that keeps sources live past Instant Delay
    /// mixes in while it is delayed (ADR-0243): one per entry of
    /// [`StreamAudio::delayed`].
    pub kept: Vec<KeptMix>,
}

impl fmt::Debug for ProgramAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramAudio")
            .field("audio", &self.audio)
            .field("recorded", &self.recorded)
            .field("streamed", &self.streamed)
            .field("routed", &self.routed)
            .field("kept", &self.kept)
            .finish()
    }
}

impl ProgramAudio {
    fn validate(&self) -> Result<(), RecordingError> {
        self.audio
            .plan
            .validate()
            .map_err(RecordingError::InvalidPlan)?;
        let tracks = self.audio.plan.tracks.len();
        if self.recorded > tracks {
            return Err(RecordingError::InvalidPlan(format!(
                "{} recorded tracks of {tracks}",
                self.recorded
            )));
        }
        if self.streamed.is_some_and(|index| index >= tracks) {
            return Err(RecordingError::InvalidPlan(
                "the streamed track is not one of the tracks".into(),
            ));
        }
        let Some(routed) = &self.routed else {
            return Ok(());
        };
        let invalid = |what: &str| Err(RecordingError::InvalidPlan(what.to_owned()));
        if routed.tracks.len() > usize::from(u8::MAX) {
            return invalid("the stream carries too many tracks");
        }
        for (at, track) in routed.tracks.iter().enumerate() {
            if *track >= tracks || routed.tracks[..at].contains(track) {
                return invalid("a streamed track is not one of the tracks, or is listed twice");
            }
        }
        if self.streamed.is_some() && routed.tracks.first().copied() != self.streamed {
            return invalid("the streaming mix is not the stream's first track");
        }
        let selections = std::iter::once(&routed.default)
            .chain(routed.destinations.iter().map(|(_, selection)| selection))
            .chain(routed.delayed.iter().map(|(_, selection)| selection));
        for selection in selections {
            for (at, index) in selection.iter().enumerate() {
                if usize::from(*index) >= routed.tracks.len() || selection[..at].contains(index) {
                    return invalid(
                        "a destination publishes a track the stream lacks, or one twice",
                    );
                }
            }
        }
        Ok(())
    }

    /// The plan's tracks the stream carries, in the order of the stream
    /// layout's audio tracks.
    fn stream_tracks(&self) -> Vec<usize> {
        match &self.routed {
            Some(routed) => routed.tracks.clone(),
            None => self.streamed.into_iter().collect(),
        }
    }

    /// What each destination publishes of [`Self::stream_tracks`].
    fn selection(&self) -> AudioSelection {
        self.routed
            .as_ref()
            .map_or_else(AudioSelection::all, StreamAudio::audio_selection)
    }
}

/// The encoded audio of the pipeline: what a recording's container and a
/// stream's layout declare.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProgramSound {
    /// The recorded tracks, in file order after the video.
    pub recorded: Vec<AudioTrackConfig>,
    /// The streamed track: the streaming mix, the first of
    /// [`Self::stream`] when it is `Some`.
    pub streamed: Option<AudioTrackInfo>,
    /// Every audio track a stream declares, in order: the streaming mix,
    /// each destination's own mix and the VOD track (ADR-0136).
    pub stream: Vec<AudioTrackInfo>,
    /// What each destination publishes of [`Self::stream`].
    pub selection: AudioSelection,
}

/// The encoded video every output of the pipeline receives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramVideo {
    /// Codec of every packet.
    pub codec: VideoCodec,
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// The canvas rate.
    pub frame_rate: FrameRate,
    /// Color description of the coded pictures.
    pub color_space: ColorSpace,
    /// The encoder's codec configuration record (`avcC`, `hvcC`, `av1C`).
    pub codec_config: Option<Bytes>,
    /// See [`ProgramPlan::nal_framing`].
    pub nal_framing: NalFraming,
    /// The target bitrate, for constant and variable bitrate encoders.
    pub bitrate_kbps: Option<u32>,
}

impl ProgramVideo {
    fn of(plan: &ProgramPlan, codec_config: Option<Bytes>) -> Self {
        let bitrate_kbps = target_kbps(plan.encoder.rate_control);
        Self {
            codec: plan.encoder.codec,
            width: plan.encoder.width,
            height: plan.encoder.height,
            frame_rate: plan.encoder.frame_rate,
            color_space: plan.encoder.color_space,
            codec_config,
            nal_framing: plan.nal_framing,
            bitrate_kbps,
        }
    }

    /// The stream layout of this video alone.
    #[must_use]
    pub fn stream_layout(&self) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec: self.codec,
                width: self.width,
                height: self.height,
                frame_rate: self.frame_rate,
                bitrate_kbps: self.bitrate_kbps,
                decoder_config: self.codec_config.clone().unwrap_or_default(),
                nal_framing: self.nal_framing,
            },
            audio: Vec::new(),
        }
    }

    /// The video track of a recording of this video.
    #[must_use]
    pub fn track(&self) -> VideoTrackConfig {
        VideoTrackConfig {
            codec: self.codec,
            width: self.width,
            height: self.height,
            frame_rate: self.frame_rate,
            timescale: RECORDING_TIMESCALE,
            codec_config: self.codec_config.clone(),
            color_space: self.color_space,
        }
    }
}

/// The target bitrate of `mode`, for constant and variable bitrate.
fn target_kbps(mode: RateControlMode) -> Option<u32> {
    match mode {
        RateControlMode::ConstantBitrate { bitrate_kbps, .. } => Some(bitrate_kbps),
        RateControlMode::VariableBitrate { average_kbps, .. } => Some(average_kbps),
        RateControlMode::ConstantQuality { .. } | RateControlMode::ConstantQuantization { .. } => {
            None
        }
    }
}

/// A rate switch the encode thread applies before its next frame
/// (ADR-0090), and where it says how that went.
struct RateSwitch {
    mode: RateControlMode,
    keyframe: bool,
    done: Sender<Result<(), EncoderError>>,
}

/// The encoder, switching its rate and making the next frame a keyframe
/// when an output asked.
struct OnRequest {
    encoder: Box<dyn VideoEncoder + Send>,
    wanted: Arc<AtomicBool>,
    requests: Arc<AtomicU64>,
    switches: Receiver<RateSwitch>,
    /// Told which frames show the full-screen game, once it is set.
    game: SharedGame,
}

/// The [`GamePicture`] of a pipeline, set once it runs (ADR-0364).
type SharedGame = Arc<OnceLock<Arc<GamePicture>>>;

impl EncodeSession for OnRequest {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        while let Ok(switch) = self.switches.try_recv() {
            let switched = self.encoder.switch_rate(switch.mode, switch.keyframe);
            match &switched {
                Ok(()) => info!(kind = ?switch.mode.kind(), "the encoder switched its rate"),
                Err(error) => warn!(%error, "the encoder did not switch its rate"),
            }
            // Nobody may be waiting; the switch stands either way.
            let _ = switch.done.send(switched);
        }
        // The first picture of the scene after the game is a keyframe: an
        // output that starts there needs nothing from before.
        let scene_again = self.game.get().is_some_and(|game| {
            let shows_game = input.source.as_str() == GAME_FRAME;
            game.encode(shows_game, input.frame.pts(), input.capture_pts)
        });
        if self.wanted.swap(false, Ordering::AcqRel) | scene_again {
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

/// The outputs the fan-out serves.
#[derive(Default)]
struct Branches {
    recording: Option<RecordBranch>,
    /// Recordings of a source that share this encoder (ADR-0465): one that
    /// stalls or fails is cut off alone.
    beside: Vec<RecordBranch>,
    /// The recorded tracks' audio that plays after the newest video
    /// packet: an output that joins at a keyframe the encoder already
    /// holds starts with it (ADR-0340).
    ahead: AudioLead,
    /// The stream, behind its own timestamp guard (ADR-0100).
    stream: Option<StreamBranch>,
    /// The replay buffer (TASK.md 8.3, ADR-0121): fed the video and the
    /// recorded audio tracks while it is attached, nothing otherwise.
    replay: Option<Arc<ReplayBuffer>>,
    /// The packet store's hook (TASK.md 17.2c): it stores the video and
    /// the stream's audio tracks while an Instant Delay or the replay
    /// buffer holds the store, and costs one check per packet otherwise.
    store: Option<StoreTap>,
    /// A stream is about to join: its sound is opened before it does.
    joining: bool,
    /// The fan-out ended: nothing can join any more.
    closed: bool,
}

impl Branches {
    /// Whether anything takes the audio only a stream carries.
    fn take_stream_audio(&self) -> bool {
        self.stream.is_some()
            || self.joining
            || self
                .store
                .as_ref()
                .is_some_and(StoreTap::takes_stream_audio)
    }

    /// Keep `packet` of recorded track `track` until the video comes to
    /// it.
    fn hold_ahead(&mut self, track: usize, packet: &EncodedPacket) {
        let lost = self.ahead.hold(track, packet.clone()).len();
        for recording in self.recording.iter().chain(&self.beside) {
            recording.audio_lost(track, lost);
        }
    }

    /// Let go of the audio that plays no later than `at`, the decode time
    /// of a video packet: a later keyframe comes after it.
    fn pass_ahead(&mut self, at: Timestamp) {
        for track in 0..self.ahead.tracks() {
            while self.ahead.take_if(track, |pts| !before(at, pts)).is_some() {
                for recording in self.recording.iter().chain(&self.beside) {
                    recording.audio_passed(track);
                }
            }
        }
    }

    /// Whether an output beside one recording waits when that one's muxer
    /// does: a stream, or another recording.
    fn others_wait(&self) -> bool {
        let recordings = usize::from(self.recording.is_some()) + self.beside.len();
        self.stream.is_some() || recordings > 1
    }

    /// Take the stream off the fan-out and publish its guard's report.
    fn end_stream(&mut self) {
        if let Some(stream) = self.stream.take() {
            stream.end();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid value before anything that
    // can panic, so a poisoned lock still holds one.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the fan-out did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FanOutReport {
    /// Packets received from the encoder.
    pub packets: u64,
    /// Packets offered to a stream.
    pub streamed: u64,
    /// Packets handed to a recording's muxer.
    pub recorded: u64,
    /// Audio packets received from the encoders.
    pub audio_packets: u64,
    /// Audio packets offered to a stream.
    pub audio_streamed: u64,
    /// Audio packets handed to a recording's muxer.
    pub audio_recorded: u64,
    /// Whether the fan-out was cancelled rather than reaching the end of
    /// the encoder's packets.
    pub cancelled: bool,
}

/// Which audio track goes where.
#[derive(Debug, Clone, Default)]
struct AudioRoutes {
    /// Tracks below this index are recorded.
    recorded: usize,
    /// For each track of the plan, its index among the stream's audio
    /// tracks, or `None` when the stream does not carry it.
    streamed: Box<[Option<u8>]>,
    /// For each recorded track, its track in the packet store: the
    /// stream's after the video, then the recorded ones the stream does
    /// not carry.
    stored: Box<[TrackIndex]>,
}

impl AudioRoutes {
    /// Routes for `tracks` plan tracks, the first `recorded` recorded and
    /// `stream` (plan indices) streamed in that order.
    fn new(tracks: usize, recorded: usize, stream: &[usize]) -> Self {
        let mut streamed = vec![None; tracks];
        for (index, track) in stream.iter().enumerate() {
            if let (Some(slot), Ok(index)) = (streamed.get_mut(*track), u8::try_from(index)) {
                *slot = Some(index);
            }
        }
        let mut extra = stream.len();
        let stored = streamed
            .iter()
            .take(recorded)
            .map(|index| {
                if let Some(index) = index {
                    usize::from(*index) + 1
                } else {
                    extra += 1;
                    extra
                }
            })
            .collect();
        Self {
            recorded,
            streamed: streamed.into_boxed_slice(),
            stored,
        }
    }

    /// The packet store's track of recorded track `track`.
    fn stored(&self, track: usize) -> Option<TrackIndex> {
        self.stored.get(track).copied()
    }

    /// The stream's index of plan track `track`, if the stream carries it.
    fn stream_index(&self, track: usize) -> Option<u8> {
        self.streamed.get(track).copied().flatten()
    }
}

/// Where the fan-out's next item comes from.
#[derive(Debug, Clone, Copy)]
enum Source {
    Video,
    Audio(usize),
    /// An audio track opened while the program runs.
    Joined,
}

/// How a send to a recording's queue ended.
enum Sent {
    Taken,
    /// The muxer went away.
    Lost,
    /// No room came within the stall limit.
    Stalled,
    Cancelled,
}

/// Send `delivery` to its queue, waiting for room up to its stall limit,
/// or for as long as it takes without one.
fn send_to_recording(delivery: Delivery, cancel: &CancellationToken) -> Sent {
    let Delivery {
        sender,
        packet,
        stall_limit,
        ..
    } = delivery;
    let mut select = Select::new();
    let send = select.send(&sender);
    select.recv(cancel.receiver());
    let operation = match stall_limit {
        Some(limit) => match select.select_timeout(limit) {
            Ok(operation) => operation,
            Err(_) => return Sent::Stalled,
        },
        None => select.select(),
    };
    if operation.index() == send {
        match operation.send(&sender, packet) {
            Ok(()) => Sent::Taken,
            Err(_) => Sent::Lost,
        }
    } else {
        let _ = operation.recv(cancel.receiver());
        Sent::Cancelled
    }
}

/// Take the recording whose counters are `counters` off the fan-out,
/// unless another recording replaced it.
fn cut_recording(branches: &Mutex<Branches>, counters: &Arc<BranchCounters>) {
    let mut branches = lock(branches);
    if branches
        .recording
        .as_ref()
        .is_some_and(|branch| Arc::ptr_eq(&branch.counters, counters))
    {
        branches.recording = None;
    }
    branches
        .beside
        .retain(|branch| !Arc::ptr_eq(&branch.counters, counters));
}

/// Offer every packet to the stream, then send it to the recording: the
/// video from the encoder, and each audio track's packets (ADR-0075).
/// Ends when the video and every audio track have closed.
#[allow(clippy::too_many_lines)] // One loop, one arm a source.
fn run_fanout(
    input: &Receiver<EncodedPacket>,
    audio: AudioPackets,
    routes: &AudioRoutes,
    branches: &Mutex<Branches>,
    keyframe: &AtomicBool,
    game: &OnceLock<Arc<GamePicture>>,
    cancel: &CancellationToken,
) -> FanOutReport {
    let mut report = FanOutReport::default();
    let mut video_open = true;
    let AudioPackets { packets, joined } = audio;
    let mut audio: Vec<Option<Receiver<EncodedPacket>>> = packets.into_iter().map(Some).collect();
    audio.resize(audio.len().max(routes.streamed.len()), None);
    let mut sources = Vec::with_capacity(audio.len() + 2);
    // What the packet received gives the recording; kept between packets.
    let mut deliveries = Vec::new();
    loop {
        if !video_open && audio.iter().all(Option::is_none) {
            break;
        }
        sources.clear();
        let mut select = Select::new();
        if video_open {
            select.recv(input);
            sources.push(Source::Video);
        }
        for (index, packets) in audio.iter().enumerate() {
            if let Some(packets) = packets {
                select.recv(packets);
                sources.push(Source::Audio(index));
            }
        }
        if let Some(joined) = &joined {
            select.recv(joined);
            sources.push(Source::Joined);
        }
        let cancelled = select.recv(cancel.receiver());
        let operation = select.select();
        let index = operation.index();
        if index == cancelled {
            let _ = operation.recv(cancel.receiver());
            report.cancelled = true;
            break;
        }
        match sources[index] {
            Source::Video => {
                let received = operation.recv(input);
                video_open = received.is_ok();
                if let Ok(packet) = received {
                    fan_video(
                        &packet,
                        branches,
                        keyframe,
                        game,
                        &mut report,
                        &mut deliveries,
                    );
                }
            }
            Source::Audio(track) => {
                let Some(packets) = audio[track].as_ref() else {
                    continue;
                };
                let received = operation.recv(packets);
                if let Ok(packet) = received {
                    fan_audio(
                        track,
                        &packet,
                        routes,
                        branches,
                        &mut report,
                        &mut deliveries,
                    );
                } else {
                    audio[track] = None;
                }
            }
            Source::Joined => {
                // In place of what it was before: a track nothing took
                // has closed, and its last packets are nobody's.
                let track = joined.as_ref().and_then(|from| operation.recv(from).ok());
                if let Some((track, packets)) = track {
                    if let Some(slot) = audio.get_mut(track) {
                        *slot = Some(packets);
                    }
                }
            }
        }
        // Sent without the lock, so detaching never waits on the muxer.
        for delivery in deliveries.drain(..) {
            let (counters, is_audio) = (Arc::clone(&delivery.counters), delivery.is_audio);
            if counters.is_cut() {
                // What was left for a recording cut off just now.
                continue;
            }
            match send_to_recording(delivery, cancel) {
                Sent::Taken if is_audio => {
                    counters.audio_sent.fetch_add(1, Ordering::Relaxed);
                    report.audio_recorded += 1;
                }
                Sent::Taken => {
                    counters.sent.fetch_add(1, Ordering::Relaxed);
                    report.recorded += 1;
                }
                Sent::Lost => {
                    counters.lost_muxer.store(true, Ordering::Release);
                    warn!("the recording's muxer stopped; the other outputs go on");
                    cut_recording(branches, &counters);
                }
                Sent::Stalled => {
                    counters.stalled.store(true, Ordering::Release);
                    warn!("the recording's muxer stalled; cut off so the stream goes on");
                    cut_recording(branches, &counters);
                }
                Sent::Cancelled => {
                    report.cancelled = true;
                    break;
                }
            }
        }
        if report.cancelled {
            break;
        }
    }
    let mut branches = lock(branches);
    // Closing the recordings' queues lets their muxers finish.
    branches.recording = None;
    branches.beside.clear();
    branches.end_stream();
    branches.replay = None;
    branches.store = None;
    branches.closed = true;
    report
}

/// Offer video `packet` to the stream; adds what to send to the
/// recording to `deliveries`: the audio that came before its first
/// keyframe follows that keyframe.
fn fan_video(
    packet: &EncodedPacket,
    branches: &Mutex<Branches>,
    keyframe: &AtomicBool,
    game: &OnceLock<Arc<GamePicture>>,
    report: &mut FanOutReport,
    deliveries: &mut Vec<Delivery>,
) {
    report.packets += 1;
    let mut branches = lock(branches);
    // A picture of the full-screen game is for the clips alone (ADR-0364).
    let clips_only = game.get().is_some_and(|game| game.shows_game(packet.pts));
    if let Some(stream) = branches.stream.as_mut().filter(|_| !clips_only) {
        // Never waits: each destination queues or drops it alone.
        if stream.offer_video(packet) {
            report.streamed += 1;
        }
        if stream.wants_keyframe() {
            keyframe.store(true, Ordering::Release);
        }
    }
    if let Some(replay) = &branches.replay {
        // A copy of the payload under the buffer's short lock.
        replay.push(0, packet);
    }
    if let Some(store) = &mut branches.store {
        // Never waits: a full hand-off drops the packet as a gap.
        if store.offer_video(packet) {
            keyframe.store(true, Ordering::Release);
        }
    }
    let others_live = branches.others_wait();
    let Branches {
        recording,
        beside,
        ahead,
        ..
    } = &mut *branches;
    for branch in recording.iter_mut().chain(beside).filter(|_| !clips_only) {
        branch.offer_video(packet, ahead, others_live, deliveries);
    }
    branches.pass_ahead(packet.dts);
}

/// Offer audio `packet` of `track` to the stream, under the stream's
/// index of the track, when it carries that track; adds what to send to
/// the recording, when it records it, to `deliveries`.
fn fan_audio(
    track: usize,
    packet: &EncodedPacket,
    routes: &AudioRoutes,
    branches: &Mutex<Branches>,
    report: &mut FanOutReport,
    deliveries: &mut Vec<Delivery>,
) {
    report.audio_packets += 1;
    let mut branches = lock(branches);
    if let Some(index) = routes.stream_index(track) {
        if let Some(stream) = &mut branches.stream {
            if stream.offer_audio(index, packet) {
                report.audio_streamed += 1;
            }
        }
        if let Some(store) = &mut branches.store {
            store.offer_audio(index, packet);
        }
    }
    if track >= routes.recorded {
        return;
    }
    if routes.stream_index(track).is_none() {
        // For the replay buffer alone, while it holds the store.
        if let (Some(store), Some(stored)) = (&mut branches.store, routes.stored(track)) {
            store.offer_extra(stored, packet);
        }
    }
    if let Some(replay) = &branches.replay {
        replay.push(track + 1, packet);
    }
    let others_live = branches.others_wait();
    if let Some(branch) = branches.recording.as_mut() {
        branch.offer_audio(track, packet, others_live, deliveries);
        if branch.has_ended() {
            branches.recording = None;
        }
    }
    branches.beside.retain_mut(|branch| {
        branch.offer_audio(track, packet, others_live, deliveries);
        !branch.has_ended()
    });
    branches.hold_ahead(track, packet);
}

/// What a stopped pipeline did.
#[derive(Debug)]
pub struct PipelineReport {
    /// Whether the capture stopped without an error.
    pub capture_stopped: bool,
    /// Capture counters.
    pub capture: VideoCaptureMetricsSnapshot,
    /// Capture lifecycle events, such as a lost source.
    pub events: Vec<CaptureEvent>,
    /// What the canvas loop did.
    pub canvas: CanvasLoopReport,
    /// What the encode loop did.
    pub encode: EncodeLoopReport,
    /// What the fan-out did.
    pub fanout: FanOutReport,
    /// Keyframes asked of the encoder by joining outputs and by
    /// destinations that went live or cleared their queue.
    pub keyframe_requests: u64,
    /// What the audio tracks did; `None` without audio.
    pub audio: Option<AudioRecordingReport>,
}

impl PipelineReport {
    /// Whether every stage drained to its end.
    #[must_use]
    pub fn healthy(&self) -> bool {
        self.capture_stopped
            && matches!(self.canvas.exit, CanvasLoopExit::InputClosed)
            && matches!(self.encode.exit, EncodeLoopExit::InputClosed)
            && !self.fanout.cancelled
            && self
                .audio
                .as_ref()
                .is_none_or(AudioRecordingReport::healthy)
    }

    /// What the pipeline counted, on one line: what a user's log shows of
    /// lost frames, and what the benchmark reads from it (ADR-0326).
    fn log_counts(&self) {
        let pacing = self.canvas.pacing;
        let latency = self.encode.feed_to_packet;
        let micros = |at: Option<Duration>| at.map_or(0, |at| at.as_micros());
        info!(
            healthy = self.healthy(),
            captured = self.capture.frames_delivered,
            dropped_at_capture = self.capture.frames_dropped,
            presented = pacing.frames_presented,
            repeated = pacing.repeats,
            late = pacing.frames_late,
            slots_skipped = pacing.slots_skipped,
            encoded = self.encode.frames_encoded,
            skipped_busy = self.encode.frames_skipped_busy,
            over_budget = self.encode.frames_over_budget,
            encode_p50_us = micros(latency.quantile(500)),
            encode_p95_us = micros(latency.quantile(950)),
            encode_p99_us = micros(latency.quantile(990)),
            packets = self.fanout.packets,
            "program pipeline stopped"
        );
    }
}

/// A running capture, canvas, encoder and fan-out; see the module
/// documentation.
pub struct ProgramPipeline {
    clock: Arc<dyn MediaClock>,
    game: SharedGame,
    capture: Box<dyn VideoCaptureSession>,
    events: Receiver<CaptureEvent>,
    canvas: JoinHandle<CanvasLoopReport>,
    /// The canvas pacer's counters while it runs.
    pacing: Arc<PacingMeter>,
    encode: JoinHandle<EncodeLoopReport>,
    /// The encode latency while the encoder runs (ADR-0263).
    encode_meter: Arc<EncodeMeter>,
    fanout: JoinHandle<FanOutReport>,
    branches: Arc<Mutex<Branches>>,
    keyframe: Arc<AtomicBool>,
    keyframe_requests: Arc<AtomicU64>,
    switches: Sender<RateSwitch>,
    /// The spans cut out by pauses, before the encoder and the audio gate
    /// (TASK.md 8.1b): only a recording without a stream pauses.
    pause: Arc<PauseTimeline>,
    canceller: Canceller,
    video: ProgramVideo,
    /// The encoder and its settings, for the statistics (ADR-0368).
    encoded: EncodedVideo,
    sound: ProgramSound,
    /// What the destinations that keep sources live mix in
    /// ([`ProgramAudio::kept`]).
    kept: Vec<KeptMix>,
    /// The engine tap of each recorded track, in file order.
    recorded_taps: Vec<TapId>,
    /// The packet store's track of each recorded track, in file order.
    stored_tracks: Box<[TrackIndex]>,
    audio: Option<AudioRuntime>,
    /// The audio tracks only a stream carries, when the program records:
    /// open while something takes them (ADR-0485).
    late: Option<Arc<LateTracks>>,
    packet_queue_capacity: usize,
    drain_timeout: Duration,
    /// How a clip is encoded as this pipeline encodes (ADR-0301).
    clips: clips::PipelineClips,
}

impl fmt::Debug for ProgramPipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramPipeline")
            .field("video", &self.video)
            .field("running", &self.is_running())
            .finish_non_exhaustive()
    }
}

impl ProgramPipeline {
    /// Open the encoder and the capture of `plan`, start the canvas, the
    /// encoder and the fan-out, then start capturing. No output is
    /// attached yet: packets go nowhere until one is.
    ///
    /// Fails with [`RecordingError::InvalidPlan`] before anything opens
    /// when the plan does not match the converter, and before the capture
    /// opens when the converter's storage is not the encoder's.
    pub async fn start(
        plan: ProgramPlan,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
    ) -> Result<Self, RecordingError> {
        Self::start_with_audio(plan, None, clock, capture_port, encoding_port, converter).await
    }

    /// [`ProgramPipeline::start`] with the audio tracks of `audio`
    /// (ADR-0075): each reads its engine tap, is trimmed to the
    /// pipeline's video and is encoded once. The engine must stamp its
    /// blocks on `clock`.
    ///
    /// # Errors
    ///
    /// As [`ProgramPipeline::start`], and [`RecordingError::Audio`] when a
    /// tap or an audio encoder does not open.
    #[allow(clippy::too_many_lines)]
    pub async fn start_with_audio(
        plan: ProgramPlan,
        audio: Option<ProgramAudio>,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
    ) -> Result<Self, RecordingError> {
        plan.validate(converter.as_ref())?;
        if let Some(audio) = &audio {
            audio.validate()?;
        }
        crate::services::breadcrumbs::leave(
            crate::services::breadcrumbs::Breadcrumb::opening_encoder(
                plan.encoder_backend.as_str(),
            ),
        );
        let encoder = encoding_port
            .open_video_encoder(&plan.encoder_backend, plan.encoder.clone())
            .await?;
        let (produced, accepted) = (converter.output_storage(), encoder.input_storage());
        if produced != accepted {
            return Err(RecordingError::InvalidPlan(format!(
                "the converter produces {produced:?} frames but the encoder takes {accepted:?} frames"
            )));
        }
        let video = ProgramVideo::of(&plan, encoder.codec_config());
        let mut routes = AudioRoutes::default();
        let mut sound = ProgramSound::default();
        let mut kept = Vec::new();
        let recorded_taps: Vec<TapId> = audio.as_ref().map_or_else(Vec::new, |program| {
            program
                .audio
                .plan
                .tracks
                .iter()
                .take(program.recorded)
                .map(|track| track.tap)
                .collect()
        });
        let opened = match &audio {
            Some(program) => {
                // An owner of its own: the canvases' pipelines run at once
                // through one hub (ADR-0276), each with its own cut.
                static PIPELINES: AtomicU64 = AtomicU64::new(1);
                let number = PIPELINES.fetch_add(1, Ordering::Relaxed);
                let owner = format!("program-{number}");
                // What only a stream carries is opened while there is one,
                // or while a delay keeps it for one (ADR-0485). A program
                // without a recorded track runs for a stream from the
                // start.
                let late_from = match program.recorded {
                    0 => program.audio.plan.tracks.len(),
                    recorded => recorded,
                };
                let opened = OpenedAudio::open(&owner, &program.audio, late_from).await?;
                let configs = opened.codec_configs();
                let plan = &program.audio.plan;
                sound.recorded = configs
                    .iter()
                    .take(program.recorded)
                    .enumerate()
                    .map(|(index, (config, delay))| {
                        plan.container_track(index, config.clone(), *delay)
                    })
                    .collect();
                let info = |index: usize| {
                    let encoder = &plan.tracks[index].encoder;
                    AudioTrackInfo {
                        codec: encoder.codec,
                        sample_rate: encoder.sample_rate,
                        channels: encoder.channels,
                        bitrate_kbps: encoder.bitrate_kbps,
                        decoder_config: configs[index].0.clone().unwrap_or_default(),
                    }
                };
                let stream = program.stream_tracks();
                sound.streamed = program.streamed.map(info);
                sound.stream = stream.iter().copied().map(info).collect();
                sound.selection = program.selection();
                kept.clone_from(&program.kept);
                routes = AudioRoutes::new(plan.tracks.len(), program.recorded, &stream);
                Some(opened)
            }
            None => None,
        };
        let VideoCaptureOpenResult {
            session: mut capture,
            frames,
            events,
        } = open_with_consent(capture_port, &plan.source, plan.capture.clone()).await?;

        let thread_error = |error: std::io::Error| RecordingError::Thread(error.to_string());
        let (canvas_tx, canvas_rx) = bounded(CANVAS_QUEUE_CAPACITY);
        let (packets_tx, packets_rx) = bounded(plan.packet_queue_capacity);
        let (canceller, token) = cancellation_pair();
        let pacing = Arc::new(PacingMeter::new());
        let canvas = CanvasLoop {
            converter,
            pacing: PacingConfig {
                rate: plan.encoder.frame_rate,
                repeat_after: plan.repeat_after,
                mode: PacingMode::for_latency(plan.encoder.latency),
            },
            clock: Arc::clone(&clock),
            input: frames,
            output: canvas_tx,
            cancel: token.clone(),
        }
        .spawn_metered("openrecord-canvas", Arc::clone(&pacing))
        .map_err(thread_error)?;
        let keyframe = Arc::new(AtomicBool::new(false));
        let keyframe_requests = Arc::new(AtomicU64::new(0));
        let (switches, switch_rx) = bounded(1);
        let game = SharedGame::default();
        // The probe tells the audio gate where the video starts and ends;
        // without audio nobody listens.
        let (timeline_tx, timeline_rx) = timeline();
        // A pause cuts its frames out before the encoder and the origin
        // probe, and the same span out of the audio before the gate, as a
        // recording of its own does (TASK.md 8.1b).
        let pause = Arc::new(PauseTimeline::new(plan.encoder.frame_rate));
        let session = PausedSession::new(
            OriginProbe::new(
                OnRequest {
                    encoder,
                    wanted: Arc::clone(&keyframe),
                    requests: Arc::clone(&keyframe_requests),
                    switches: switch_rx,
                    game: Arc::clone(&game),
                },
                plan.encoder.frame_rate,
                timeline_tx,
            ),
            Arc::clone(&pause),
        );
        let encode_meter = Arc::new(EncodeMeter::new());
        let encode = spawn_encode_loop_metered(
            "openrecord-encode",
            session,
            canvas_rx,
            packets_tx,
            token.clone(),
            EncodeLoopOptions {
                frame_budget: plan.encoder.frame_rate.frame_duration(),
            },
            Arc::clone(&encode_meter),
        );
        let encode = match encode {
            Ok(encode) => encode,
            Err(error) => {
                canceller.cancel();
                let _ = canvas.join();
                return Err(thread_error(error));
            }
        };
        let branches = Arc::new(Mutex::new(Branches::default()));
        let late = opened.as_ref().and_then(OpenedAudio::late);
        let (audio_runtime, audio_packets) = match opened {
            Some(opened) => {
                let outputs = Arc::clone(&branches);
                let wanted = Box::new(move || lock(&outputs).take_stream_audio());
                let pause = Some(Arc::clone(&pause));
                match opened.spawn(timeline_rx, pause, wanted, token.clone()) {
                    Ok((runtime, packets)) => (Some(runtime), packets),
                    Err(error) => {
                        canceller.cancel();
                        let _ = canvas.join();
                        let _ = encode.join();
                        return Err(thread_error(error));
                    }
                }
            }
            None => (None, AudioPackets::default()),
        };
        let stored_tracks = routes.stored.clone();
        let fanout = {
            let branches = Arc::clone(&branches);
            let keyframe = Arc::clone(&keyframe);
            let game = Arc::clone(&game);
            let token = token.clone();
            std::thread::Builder::new()
                .name(FANOUT_THREAD.into())
                .spawn(move || {
                    run_fanout(
                        &packets_rx,
                        audio_packets,
                        &routes,
                        &branches,
                        &keyframe,
                        &game,
                        &token,
                    )
                })
        };
        let fanout = match fanout {
            Ok(fanout) => fanout,
            Err(error) => {
                canceller.cancel();
                let _ = canvas.join();
                let _ = encode.join();
                if let Some(audio) = audio_runtime {
                    let _ = audio.finish();
                }
                return Err(thread_error(error));
            }
        };
        if let Err(error) = capture.start() {
            canceller.cancel();
            let _ = canvas.join();
            let _ = encode.join();
            let _ = fanout.join();
            if let Some(audio) = audio_runtime {
                let _ = audio.finish();
            }
            return Err(error.into());
        }
        let clips = clips::PipelineClips::new(&plan, audio.as_ref());
        info!(
            codec = ?video.codec,
            audio_tracks = audio.as_ref().map_or(0, |audio| audio.audio.plan.tracks.len()),
            "program pipeline started"
        );
        Ok(Self {
            clock,
            capture,
            events,
            canvas,
            pacing,
            encode,
            encode_meter,
            fanout,
            branches,
            keyframe,
            keyframe_requests,
            switches,
            game,
            pause,
            canceller,
            video,
            encoded: EncodedVideo::of(&plan.encoder_backend, &plan.encoder),
            sound,
            kept,
            recorded_taps,
            stored_tracks,
            audio: audio_runtime,
            late,
            packet_queue_capacity: plan.packet_queue_capacity,
            drain_timeout: plan.drain_timeout,
            clips,
        })
    }

    /// The encoded video every output receives.
    #[must_use]
    pub fn video(&self) -> &ProgramVideo {
        &self.video
    }

    /// The encoded audio: the recorded tracks and the streamed ones.
    #[must_use]
    pub fn sound(&self) -> &ProgramSound {
        &self.sound
    }

    /// The engine tap of each recorded track, in file order: which
    /// routing track each of [`ProgramSound::recorded`] is.
    #[must_use]
    pub fn recorded_taps(&self) -> &[TapId] {
        &self.recorded_taps
    }

    /// What a stream of this pipeline carries: the video and the
    /// streamed audio tracks, the streaming mix first when there is one.
    #[must_use]
    pub fn stream_layout(&self) -> StreamLayout {
        let mut layout = self.video.stream_layout();
        layout.audio.extend(self.sound.stream.iter().cloned());
        layout
    }

    /// The media clock the capture stamps frames on.
    #[must_use]
    pub fn clock(&self) -> &Arc<dyn MediaClock> {
        &self.clock
    }

    /// Whether packets still flow to the outputs, and one more may be
    /// attached: the branches close a moment before their thread is over.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !lock(&self.branches).closed && !self.fanout.is_finished()
    }

    /// Capture counters so far.
    #[must_use]
    pub fn capture_metrics(&self) -> VideoCaptureMetricsSnapshot {
        self.capture.metrics()
    }

    /// The canvas pacer's counters so far: frames presented and
    /// repeated, and the frames it lost ([`PacingStats::frames_lost`]),
    /// while the pipeline runs (ADR-0132).
    #[must_use]
    pub fn pacing_metrics(&self) -> PacingStats {
        self.pacing.snapshot()
    }

    /// The time from feeding a picture to the encoder to its packet, of
    /// every packet so far, while the pipeline runs (ADR-0263); the stop
    /// report holds the same figures and those of the last packets.
    #[must_use]
    pub fn encode_latency(&self) -> LatencyHistogram {
        self.encode_meter.latency()
    }

    /// Everything the encode loop counted so far (ADR-0369).
    #[must_use]
    pub fn encode_progress(&self) -> EncodeProgress {
        self.encode_meter.progress()
    }

    /// Video frames lost so far between the capture and the encoder's
    /// input: dropped at the capture queue, or lost by the canvas. Frames
    /// a busy encoder skipped are counted in the stop report only
    /// (`lost_frames` in the telemetry crate).
    #[must_use]
    pub fn frames_lost_so_far(&self) -> u64 {
        self.capture_metrics()
            .frames_dropped
            .saturating_add(self.pacing_metrics().frames_lost())
    }

    /// The tracks a replay of this pipeline holds: the video, then the
    /// recorded audio tracks, as a recording's file has them.
    #[must_use]
    pub fn replay_tracks(&self) -> Vec<TrackConfig> {
        std::iter::once(TrackConfig::Video(self.video.track()))
            .chain(self.sound.recorded.iter().cloned().map(TrackConfig::Audio))
            .collect()
    }

    /// Feed `replay` the video and the recorded audio tracks from now on
    /// (TASK.md 8.3, ADR-0121). It lets go of what it held, as that came
    /// from another encoder session, and starts at the next keyframe,
    /// which is asked for at once. `false` when the fan-out has ended.
    /// Costs the fan-out nothing but the references to the audio ahead of
    /// the video while nothing is attached.
    pub fn attach_replay(&self, replay: &Arc<ReplayBuffer>) -> bool {
        let rates = self.stored_rates();
        // Off the fan-out's lock: a file on the disk takes a moment to make.
        // Under it, the store is only held once more.
        let _awake = {
            let hook = lock(&self.branches).store.as_ref().map(StoreTap::hook);
            hook.and_then(|hook| replay.wake(&hook, rates))
        };
        let mut branches = lock(&self.branches);
        if branches.closed {
            return false;
        }
        let tracks = self.replay_tracks();
        // On the store the pipeline writes for a delay too, when it has
        // one: the replay is one more cursor of it (TASK.md 17.2d).
        let shared = branches.store.as_ref().is_some_and(|store| {
            let stored = std::iter::once(0)
                .chain(self.stored_tracks.iter().copied())
                .collect();
            let hook = store.hook();
            match replay.begin_shared(&hook, tracks.clone(), stored, rates) {
                Ok(()) => true,
                Err(error) => {
                    warn!(%error, "the replay keeps its own memory");
                    false
                }
            }
        });
        if shared {
            // The store takes what it needs from the fan-out itself.
            branches.replay = None;
        } else if replay.begin(tracks).is_ok() {
            // The next keyframe may be in the encoder already.
            for (track, packet) in branches.ahead.iter() {
                replay.push(track + 1, packet);
            }
            branches.replay = Some(Arc::clone(replay));
        } else {
            return false;
        }
        replay.name_tracks(self.recorded_taps.clone());
        self.keyframe.store(true, Ordering::Release);
        true
    }

    /// Stop feeding the replay buffer; it keeps what it holds.
    pub fn detach_replay(&self) {
        let mut branches = lock(&self.branches);
        if let Some(replay) = branches.replay.take() {
            replay.detach();
        }
    }

    /// What this pipeline writes into the packet store.
    fn stored_rates(&self) -> StoredRates {
        let video = &self.video;
        let frames_per_second = frames_per_second(video.frame_rate);
        StoredRates {
            video_kbps: video.bitrate_kbps.unwrap_or_else(|| {
                guessed_kbps(video.codec, video.width, video.height, frames_per_second)
            }),
            frames_per_second,
            extra_kbps: self.extra_kbps(),
        }
    }

    /// The rate of the recorded audio tracks the stream does not carry,
    /// which the packet store takes for the replay buffer alone.
    fn extra_kbps(&self) -> u32 {
        self.extra_tracks()
            .map(|track| track.avg_bitrate / 1000)
            .fold(0, u32::saturating_add)
    }

    /// The recorded audio tracks the stream does not carry, in order.
    fn extra_tracks(&self) -> impl Iterator<Item = &AudioTrackConfig> + '_ {
        let streamed = self.sound.stream.len();
        self.sound
            .recorded
            .iter()
            .zip(self.stored_tracks.iter())
            .filter(move |(_, stored)| **stored > streamed)
            .map(|(track, _)| track)
    }

    /// The tracks the packet store keeps of this pipeline: the video,
    /// then the stream's audio tracks in the stream's order, as a lane
    /// fed by a cursor maps them (TASK.md 17.2c, 17.4c), then the recorded
    /// tracks the stream does not carry, stored for the replay buffer
    /// alone (17.2d).
    #[must_use]
    pub fn store_tracks(&self) -> Vec<TrackConfig> {
        std::iter::once(TrackConfig::Video(self.video.track()))
            .chain(self.sound.stream.iter().map(|info| {
                let bitrate = info.bitrate_kbps.saturating_mul(1000);
                TrackConfig::Audio(AudioTrackConfig {
                    codec: info.codec,
                    sample_rate: info.sample_rate,
                    channels: info.channels,
                    timescale: info.sample_rate,
                    codec_config: Some(info.decoder_config.clone()),
                    priming_samples: 0,
                    // A streamed track is AAC (ADR-0136), or Opus for the
                    // destinations that take nothing else.
                    frame_samples: match info.codec {
                        AudioCodec::Opus => OPUS_FRAME_SAMPLES,
                        _ => 1024,
                    },
                    name: String::new(),
                    language: *b"und",
                    default: false,
                    avg_bitrate: bitrate,
                    max_bitrate: bitrate,
                })
            }))
            .chain(self.extra_tracks().cloned().map(TrackConfig::Audio))
            .collect()
    }

    /// Store every later packet through `hook` while something holds the
    /// store (TASK.md 17.2c). `false` when the fan-out has ended. Costs
    /// the fan-out one atomic load per packet while the store sleeps.
    pub fn attach_store(&self, hook: &Arc<StoreHook>) -> bool {
        let tracks = self.store_tracks();
        let held = {
            let mut branches = lock(&self.branches);
            if branches.closed {
                return false;
            }
            branches.store = Some(StoreTap::new(
                Arc::clone(hook),
                tracks,
                Arc::clone(&self.clock),
            ));
            branches.take_stream_audio()
        };
        // A delay already holds it: its sound at once, not when the gate
        // comes to it. The picture does not wait for a sound that fails.
        if let Some(late) = self.late.as_ref().filter(|_| held) {
            if let Err(error) = late.open() {
                warn!(%error, "the delay's sound did not open");
            }
        }
        true
    }

    /// Stop storing this pipeline's packets.
    pub fn detach_store(&self) {
        lock(&self.branches).store = None;
    }

    /// Attach a recording branch; it starts at the next keyframe, which
    /// is asked for at once. `false` when the fan-out has ended.
    fn attach_recording(&self, branch: RecordBranch, place: Place) -> bool {
        let mut branches = lock(&self.branches);
        if branches.closed {
            return false;
        }
        match place {
            Place::Main => branches.recording = Some(branch),
            Place::Beside => branches.beside.push(branch),
        }
        self.keyframe.store(true, Ordering::Release);
        true
    }

    /// Detach the recording at the current picture. Each of its audio
    /// tracks goes on to the end of that picture, for at most `limit`:
    /// its sound may still be in the mixer and the encoders. Then its
    /// muxer gets the end of its queues. The stream is not held up. How
    /// many tracks were cut short at the limit.
    fn end_recording(&self, limit: Duration) -> usize {
        let ended = {
            let mut branches = lock(&self.branches);
            let ended = branches.recording.as_mut().and_then(RecordBranch::end);
            if ended.is_none() {
                branches.recording = None;
            }
            ended
        };
        // Nothing is sent: it disconnects when the branch goes.
        if !ended.is_some_and(|ended| ended.recv_timeout(limit) == Err(RecvTimeoutError::Timeout)) {
            return 0;
        }
        let branch = lock(&self.branches).recording.take();
        let short = branch.map_or(0, |branch| branch.open_tracks());
        if short > 0 {
            warn!(
                tracks = short,
                "the sound did not come to the recording's last picture in time"
            );
        }
        short
    }

    /// Open the sound only a stream carries, ahead of the stream that is
    /// about to be attached: the sound of its first picture is then in the
    /// encoder already. It closes again if what this gives is dropped and
    /// no stream came. Blocks while the encoders open.
    ///
    /// # Errors
    ///
    /// Why a tap or an encoder did not open; what was attached goes on.
    fn prepare_stream_sound(&self) -> Result<JoiningStream, RecordingError> {
        lock(&self.branches).joining = true;
        let joining = JoiningStream(Arc::clone(&self.branches));
        if let Some(late) = &self.late {
            late.open()?;
        }
        Ok(joining)
    }

    /// Whether the sound only a stream carries is open.
    #[cfg(test)]
    fn stream_sound_is_open(&self) -> bool {
        self.late.as_ref().is_some_and(|late| late.is_open())
    }

    /// Offer every later packet to `sink` through a timestamp guard of
    /// its own, starting with a keyframe asked for at once; a view of the
    /// guard's report. `None` when the fan-out has ended.
    fn attach_stream(&self, sink: StreamSink) -> Option<TimestampReportHandle> {
        let mut branches = lock(&self.branches);
        if branches.closed {
            return None;
        }
        let (branch, timestamps) = StreamBranch::new(sink);
        branches.stream = Some(branch);
        self.keyframe.store(true, Ordering::Release);
        Some(timestamps)
    }

    /// Stop offering packets to the stream.
    fn detach_stream(&self) {
        lock(&self.branches).end_stream();
    }

    /// Switch the encoder to `mode` before its next frame, which is a
    /// keyframe when `keyframe` is set (ADR-0090). With `wait`, wait until
    /// it did, at most that long; without, only ask: the encode thread
    /// logs how it went. Blocks up to twice `wait`: call it off the UI
    /// thread.
    ///
    /// # Errors
    ///
    /// Why the encoder did not switch, in one sentence for the user; it
    /// keeps its previous rate.
    fn switch_rate(
        &self,
        mode: RateControlMode,
        keyframe: bool,
        wait: Option<Duration>,
    ) -> Result<(), String> {
        let ended = || "The program pipeline has ended.".to_owned();
        let (done, answer) = bounded(1);
        let switch = RateSwitch {
            mode,
            keyframe,
            done,
        };
        self.switches
            .send_timeout(switch, wait.unwrap_or(SWITCH_WAIT))
            .map_err(|_| ended())?;
        let Some(wait) = wait else {
            return Ok(());
        };
        match answer.recv_timeout(wait) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(RATE_NOT_SWITCHED.to_owned()),
            Err(RecvTimeoutError::Timeout) => {
                warn!("the encoder did not switch its rate in time");
                Err(RATE_NOT_SWITCHED.to_owned())
            }
            Err(RecvTimeoutError::Disconnected) => Err(ended()),
        }
    }

    /// Stop capturing and let every stage drain: the canvas presents what
    /// is pending, the encoder flushes, and the fan-out delivers the tail
    /// to the outputs still attached, then closes them. Past the drain
    /// timeout the pipeline is cancelled. Blocks: call it off the UI
    /// thread.
    #[must_use]
    pub fn stop(mut self) -> PipelineReport {
        let began = Instant::now();
        let stopped = self.capture.stop();
        let capture = self.capture.metrics();
        drop(self.capture);
        let mut ends = StageEnds::after_capture(began);
        let deadline = Instant::now() + self.drain_timeout;
        let mut cancelled = false;
        let audio_finished =
            |audio: &Option<AudioRuntime>| audio.as_ref().is_none_or(AudioRuntime::is_finished);
        while !ends.all([
            self.canvas.is_finished(),
            self.encode.is_finished(),
            self.fanout.is_finished(),
            audio_finished(&self.audio),
        ]) {
            if Instant::now() >= deadline {
                error!("the program pipeline did not drain in time, cancelling");
                self.canceller.cancel();
                cancelled = true;
                break;
            }
            std::thread::sleep(STOP_POLL);
        }
        let failed = |stage: &str| error!(stage, "a program pipeline thread panicked");
        let canvas = self.canvas.join().unwrap_or_else(|_| {
            failed("canvas");
            CanvasLoopReport {
                pacing: crate::services::canvas_loop::PacingStats::default(),
                exit: CanvasLoopExit::Cancelled,
            }
        });
        let encode = self.encode.join().unwrap_or_else(|_| {
            failed("encode");
            EncodeLoopReport {
                frames_encoded: 0,
                frames_skipped_busy: 0,
                frames_paused: 0,
                packets_forwarded: 0,
                feed_to_packet: crate::services::encode_loop::LatencyHistogram::default(),
                frames_over_budget: 0,
                output: crate::services::encode_loop::EncodeOutput::default(),
                exit: EncodeLoopExit::Cancelled,
            }
        });
        let mut fanout = self.fanout.join().unwrap_or_else(|_| {
            failed("fan-out");
            // The branches stay attached after a panic: close them here.
            let mut branches = lock(&self.branches);
            branches.recording = None;
            branches.beside.clear();
            branches.end_stream();
            branches.replay = None;
            branches.closed = true;
            FanOutReport {
                cancelled: true,
                ..FanOutReport::default()
            }
        });
        fanout.cancelled |= cancelled;
        let audio = self
            .audio
            .and_then(|audio| audio.finish().inspect_err(|_| failed("audio gate")).ok());
        let report = PipelineReport {
            capture_stopped: stopped.is_ok(),
            capture,
            events: self.events.try_iter().collect(),
            canvas,
            encode,
            fanout,
            keyframe_requests: self.keyframe_requests.load(Ordering::Relaxed),
            audio,
        };
        report.log_counts();
        ends.log();
        report
    }
}

/// Keeps the sound of a stream that is about to be attached open until it
/// is, or until it is refused.
struct JoiningStream(Arc<Mutex<Branches>>);

impl Drop for JoiningStream {
    fn drop(&mut self) {
        lock(&self.0).joining = false;
    }
}

/// How often a stop looks whether the threads it waits for have ended. The
/// Stop is felt: what it adds to the wait is half of this on average, for
/// the pipeline and again for the file (ADR-0479).
const STOP_POLL: Duration = Duration::from_millis(1);

/// When each stage of a stopping pipeline was first seen finished, counted
/// from the stop: what a stop waited for is read in the log, not guessed.
#[derive(Debug)]
struct StageEnds {
    began: Instant,
    capture: Duration,
    canvas: Option<Duration>,
    encode: Option<Duration>,
    fanout: Option<Duration>,
    audio: Option<Duration>,
}

impl StageEnds {
    /// The capture has just stopped, `began` being when it was asked to.
    fn after_capture(began: Instant) -> Self {
        Self {
            began,
            capture: began.elapsed(),
            canvas: None,
            encode: None,
            fanout: None,
            audio: None,
        }
    }

    /// Note the stages that are finished now, given in the order canvas,
    /// encoder, fan-out, sound; whether all four are.
    fn all(&mut self, finished: [bool; 4]) -> bool {
        let now = self.began.elapsed();
        let ends = [
            &mut self.canvas,
            &mut self.encode,
            &mut self.fanout,
            &mut self.audio,
        ];
        for (end, finished) in ends.into_iter().zip(finished) {
            if finished && end.is_none() {
                *end = Some(now);
            }
        }
        finished.iter().all(|finished| *finished)
    }

    fn log(&self) {
        let ms = |at: Option<Duration>| at.map_or(-1.0, |at| at.as_secs_f64() * 1000.0);
        info!(
            capture_ms = ms(Some(self.capture)),
            canvas_ms = ms(self.canvas),
            encode_ms = ms(self.encode),
            fanout_ms = ms(self.fanout),
            audio_ms = ms(self.audio),
            total_ms = ms(Some(self.began.elapsed())),
            "the program pipeline's stop, when each stage was seen finished"
        );
    }
}

/// Opens the program pipeline: which source, converter and encoder this
/// build uses, decided by the composition root.
pub trait ProgramLauncher: Send + Sync {
    /// What the pipeline captures, or why nothing can be. May probe the
    /// hardware, so it is called once and remembered by the caller.
    ///
    /// # Errors
    ///
    /// Why nothing can be captured, in one sentence for the user.
    fn setup(&self) -> Result<String, String>;

    /// Start a pipeline whose encoder suits `rate`. Blocks while the
    /// capture and the encoder open.
    ///
    /// # Errors
    ///
    /// Why it did not start, in one sentence for the user.
    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String>;

    /// The rate control this launcher's encoder uses for `rate`, so that
    /// a running pipeline can switch to it (ADR-0090); `None` when its
    /// encoder cannot switch while it runs, which is the default.
    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        let _ = rate;
        None
    }

    /// The rate control an encoder opened for `rate` starts with, read
    /// before a start for the upload estimate (ADR-0179); `None` when it
    /// is not known. By default the one [`rate_control`](Self::rate_control)
    /// gives; an encoder that cannot switch while it runs still says the
    /// one it opens with.
    fn start_rate(&self, rate: ProgramRate) -> Option<RateControlMode> {
        self.rate_control(rate)
    }

    /// The video codecs an encode of its own can have on this computer
    /// (ADR-0321), the one this launcher's encoder makes first; empty when
    /// that is not known, which is the default. May probe the hardware,
    /// as [`setup`](Self::setup).
    fn stream_codecs(&self) -> Vec<VideoCodec> {
        Vec::new()
    }

    /// Whether a pipeline launched now would show another picture, or
    /// encode it another way, than the one launched last: its source, its
    /// canvas, its encoder and their settings. `None` when that is not
    /// known, which is the default. Launches nothing.
    fn picture_changed(&self) -> Option<bool> {
        None
    }

    /// Whether a pipeline launched now would encode other audio tracks
    /// than the one launched last, as
    /// [`picture_changed`](Self::picture_changed).
    fn sound_changed(&self) -> Option<bool> {
        None
    }

    /// Why a stream may not join the pipeline launched last, in one
    /// sentence for the user: it shows the display, not a scene
    /// (ADR-0411). `None` when it may, which is the default.
    fn stream_refusal(&self) -> Option<String> {
        None
    }

    /// What tells the pipelines launched when to show the full-screen game
    /// for the clips (ADR-0364); `None` when they never can, which is the
    /// default.
    fn game_picture(&self) -> Option<Arc<GamePicture>> {
        None
    }

    /// The emergency slate of the pipeline launched last, encoded with its
    /// encoders' own settings (TASK.md 17.6c, ADR-0300); `None` when this
    /// launcher cannot make one, which is the default. Blocks while a
    /// group of frames is encoded, on encoders of its own.
    fn slate(&self) -> Option<EmergencySlate> {
        None
    }
}

impl SlateSource for ProgramOutputs {
    fn slate(&self) -> Option<EmergencySlate> {
        // Not under the outputs' lock: a stop never waits for it.
        self.launcher.slate()
    }
}

/// What the user reads when the encoder did not switch its rate.
const RATE_NOT_SWITCHED: &str = "The encoder could not change its bitrate.";

/// What the user reads when a stream cannot join a recording because the
/// encoder cannot leave its constant quality.
const RATE_CANNOT_SWITCH: &str =
    "This encoder cannot change its bitrate while it records, so it cannot stream at the same time.";

/// How long an output waits for the encoder to switch its rate: a few
/// canvas slots at the lowest rate, with room for a busy encoder.
const SWITCH_WAIT: Duration = Duration::from_secs(2);

/// What the encoder's rate control is chosen for: the stream's while a
/// stream is an output, the recording's otherwise (ADR-0090). The
/// pipeline starts at the rate of the output that starts it; a stream
/// joining a recording switches it, and leaving switches it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramRate {
    /// A recording starts it: constant quality, as recordings always had.
    Recording,
    /// A stream starts it: constant bitrate, at most `max_kbps` when
    /// every destination's platform documents a limit.
    Stream {
        /// The lowest documented bitrate limit of the destinations.
        max_kbps: Option<u32>,
    },
}

/// Why an output could not start or stop. No variant carries a path, a
/// URL or a key.
#[derive(Debug, Error)]
pub enum OutputError {
    /// Nothing can be captured on this system.
    #[error("{0}")]
    Unavailable(String),
    /// The pipeline did not start, in one sentence for the user.
    #[error("{0}")]
    Launch(String),
    /// A recording already runs.
    #[error("a recording is already running")]
    AlreadyRecording,
    /// No recording runs.
    #[error("nothing is being recorded")]
    NotRecording,
    /// A stream already runs.
    #[error("a stream is already running")]
    AlreadyStreaming,
    /// No stream runs.
    #[error("no stream is running")]
    NotStreaming,
    /// The pipeline ended before the output could join it.
    #[error("the program pipeline ended")]
    PipelineEnded,
    /// The encoder could not switch to the stream's rate, in one sentence
    /// for the user; the recording goes on at its own (ADR-0090).
    #[error("{0}")]
    RateSwitch(String),
    /// A recording cannot pause while a stream shares its encoder: the
    /// stream needs every frame (ADR-0090).
    #[error("a recording cannot pause while live")]
    PauseWhileLive,
    /// A stream cannot start while the recording is paused.
    #[error("the recording is paused")]
    Paused,
    /// A pause or a resume was refused.
    #[error(transparent)]
    Pause(#[from] PauseError),
    /// The recording's container or muxer could not start.
    #[error(transparent)]
    Recording(#[from] RecordingError),
    /// The stream could not start.
    #[error(transparent)]
    Streaming(#[from] StreamingError),
    /// A destination of the stream could not be connected again.
    #[error(transparent)]
    Retry(#[from] RetryError),
}

/// Where and how a recording is written.
#[derive(Debug)]
pub struct RecordingTarget {
    /// Container to write.
    pub container: Container,
    /// When written fragments are pushed to stable storage (ADR-0013).
    pub sync_policy: SyncPolicy,
    /// The file and its journal.
    pub output: RecordingOutput,
}

/// How a recording on the program is split into consecutive files
/// (TASK.md 8.1f, ADR-0083, ADR-0176).
pub struct RecordingSplit {
    /// When the recording moves on to its next file.
    pub limits: SplitLimits,
    /// Where each file after the first goes.
    pub next: Box<dyn NextRecordingFile>,
}

impl fmt::Debug for RecordingSplit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordingSplit")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// The time a recording has run, readable without any lock.
#[derive(Clone)]
pub struct RecordingClock {
    clock: Arc<dyn MediaClock>,
    started: Timestamp,
    /// The pipeline's pauses, and how many came before this recording.
    pause: Arc<PauseTimeline>,
    earlier_pauses: usize,
    /// What its branch did, and the outputs of the pipeline it runs on:
    /// whether it ended on its own ([`RecordingClock::ended`]).
    counters: Arc<BranchCounters>,
    branches: Arc<Mutex<Branches>>,
    /// What its muxer's timestamp guard left out or reported (ADR-0100).
    timestamps: TimestampReportHandle,
}

impl fmt::Debug for RecordingClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordingClock")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl RecordingClock {
    /// Whether the recording is paused. Reads the pause timeline alone,
    /// never the outputs' lock, which a stream joining holds while the
    /// encoder switches its rate.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.pause.is_paused()
    }

    /// Time recorded so far, pauses excluded: while paused it stays at
    /// the pause's start.
    #[must_use]
    pub fn recorded(&self) -> Duration {
        let nanos = |at: Timestamp| at.as_nanos().ok();
        let (Some(mut now), Some(started)) = (nanos(self.clock.now()), nanos(self.started)) else {
            return Duration::ZERO;
        };
        let mut cut = 0_i64;
        for span in self.pause.spans().into_iter().skip(self.earlier_pauses) {
            let Some(start) = nanos(span.start) else {
                continue;
            };
            match span.end.and_then(nanos) {
                Some(end) => cut += end.min(now) - start.min(now),
                None => now = now.min(start),
            }
        }
        Duration::from_nanos(u64::try_from(now - started - cut).unwrap_or(0))
    }

    /// What the timestamp guard before its muxer has left out of the file
    /// or reported so far (ADR-0100), read without any lock the pipeline
    /// waits on. Brought up to date at each anomaly; a recording whose
    /// packets are all in order reads a clean report.
    #[must_use]
    pub fn timestamps(&self) -> TimestampReport {
        self.timestamps.get()
    }
}

/// What a recording on the program pipeline did.
#[derive(Debug)]
pub struct ProgramRecordingReport {
    /// `Stopped`, or `Failed`.
    pub state: RecordingState,
    /// Time recorded, on the media clock.
    pub recorded: Duration,
    /// What its muxer did.
    pub mux: MuxLoopReport,
    /// Packets discarded before its first keyframe, when it joined a
    /// running pipeline: the time it took to start, not a loss.
    pub joined_after: u64,
    /// Packets the fan-out handed to its muxer.
    pub sent: u64,
    /// Audio packets the fan-out handed to its muxer.
    pub audio_sent: u64,
    /// Audio packets presented before its first keyframe, not recorded.
    pub audio_before_start: u64,
    /// Audio packets let go because more than two seconds of a track
    /// waited for its first keyframe: every track that lost some starts
    /// late by as much, at most. Zero unless the encoder holds more
    /// than that (ADR-0340).
    pub audio_lost_at_start: u64,
    /// Audio tracks that end before the last picture, because their
    /// sound had not come [`RECORDING_SOUND_LIMIT`] after a stop while a
    /// stream went on (ADR-0340). A pipeline that stops with the
    /// recording says so in its own report.
    pub audio_cut_short: usize,
    /// Frames dropped at the capture while it ran.
    pub capture_dropped: u64,
    /// The spans cut out by its pauses, oldest first.
    pub pauses: Vec<PausedSpan>,
    /// Packets its timestamp guard left out of the file and anomalies it
    /// reported (ADR-0100). A packet left out does not fail the
    /// recording.
    pub timestamps: TimestampReport,
    /// The pipeline's report, when the pipeline stopped with the
    /// recording (no stream was running) or had ended on its own under
    /// it, an encoder or capture failure, which cut the recording short.
    pub pipeline: Option<PipelineReport>,
    /// Every file of a split recording, in order, and the times the next
    /// one could not be opened; `None` when the recording was not split.
    pub split: Option<SplitLog>,
}

/// A recording attached to the pipeline.
struct AttachedRecording {
    session: RecordingSession,
    clock: Arc<dyn MediaClock>,
    mux: JoinHandle<MuxLoopReport>,
    /// Cancels the muxer when it does not finish in time.
    canceller: Canceller,
    /// Its muxer's timestamp guard.
    timestamps: TimestampReportHandle,
    counters: Arc<BranchCounters>,
    capture_dropped_at_start: u64,
    drain_timeout: Duration,
    /// The pipeline's pauses, and how many came before this recording.
    pause: Arc<PauseTimeline>,
    earlier_pauses: usize,
    /// The report of the pipeline it ran on, when that pipeline ended on
    /// its own and a stream start replaced it before the recording
    /// stopped.
    ended: Option<PipelineReport>,
    /// The pipeline ended on its own under it, and its report went to
    /// another recording that shared it.
    ended_under: bool,
    /// See [`ProgramRecordingReport::audio_cut_short`].
    audio_cut_short: usize,
    /// The files of a split recording; `None` when not split.
    split: Option<Arc<Mutex<SplitLog>>>,
}

impl AttachedRecording {
    /// Wait for the muxer, whose queue has been closed, and report.
    fn finish(
        mut self,
        capture_dropped_now: u64,
        pipeline: Option<PipelineReport>,
    ) -> Result<ProgramRecordingReport, RecordingError> {
        let deadline = Instant::now() + self.drain_timeout;
        while !self.mux.is_finished() {
            if Instant::now() >= deadline {
                error!("the recording's muxer did not finish in time, cancelling");
                self.canceller.cancel();
                break;
            }
            std::thread::sleep(STOP_POLL);
        }
        let mux = self
            .mux
            .join()
            .map_err(|_| RecordingError::Thread("mux thread panicked".into()))?;
        let healthy = matches!(mux.exit, MuxLoopExit::Finished(_))
            && !self.counters.lost_muxer.load(Ordering::Acquire)
            && !self.counters.stalled.load(Ordering::Acquire)
            && !self.ended_under
            && pipeline.as_ref().is_none_or(PipelineReport::healthy);
        let now = self.clock.now();
        self.session.apply(RecordingCommand::Stop, now)?;
        let command = if healthy {
            RecordingCommand::Finalized
        } else {
            RecordingCommand::Fail
        };
        self.session.apply(command, now)?;
        Ok(ProgramRecordingReport {
            state: self.session.state(),
            recorded: self.session.recorded_duration(now)?,
            mux,
            joined_after: self.counters.skipped.load(Ordering::Relaxed),
            sent: self.counters.sent.load(Ordering::Relaxed),
            audio_sent: self.counters.audio_sent.load(Ordering::Relaxed),
            audio_before_start: self.counters.audio_before_start.load(Ordering::Relaxed),
            audio_lost_at_start: self.counters.audio_lost_at_start.load(Ordering::Relaxed),
            audio_cut_short: self.audio_cut_short,
            capture_dropped: capture_dropped_now.saturating_sub(self.capture_dropped_at_start),
            pauses: self.pause.spans().split_off(self.earlier_pauses),
            timestamps: self.timestamps.get(),
            pipeline,
            split: self.split.map(|log| lock(&log).clone()),
        })
    }
}

#[derive(Default)]
struct Outputs {
    pipeline: Option<ProgramPipeline>,
    /// The rate the pipeline's encoder uses now, and its target bitrate.
    rate: Option<(ProgramRate, Option<u32>)>,
    recording: Option<AttachedRecording>,
    /// The recordings that share the encoder beside it (ADR-0465).
    beside: Vec<(BesideId, AttachedRecording)>,
    stream: Option<StreamSession>,
    /// What the running stream's health is read from.
    stream_watch: Option<StreamWatch>,
    /// The fan-out the running stream was attached to: a recording may
    /// start another pipeline once that one ended.
    stream_branches: Option<Arc<Mutex<Branches>>>,
    /// Identifier of the last recording, for its lifecycle.
    recordings: u64,
    /// The replay buffer fed by every pipeline while it is set. It rides
    /// along a recording or a stream and never starts or keeps a
    /// pipeline on its own: `clipping` does.
    replay: Option<Arc<ReplayBuffer>>,
    /// The packet store's hook, tapped by every pipeline while it is set;
    /// like the replay, it never starts or keeps a pipeline.
    store: Option<Arc<StoreHook>>,
    /// The pipeline runs for the replay buffer even with no recording and
    /// no stream (ADR-0364).
    clipping: bool,
    /// The clips show the full-screen game instead of the scene.
    clip_game: bool,
    /// Set while the stream is sent below its configured bitrate
    /// (ADR-0220).
    lowered: Option<LoweredStream>,
    /// The rate control the running stream started at, when its encoder
    /// can switch: settings saved while live are for the next start.
    stream_rate: Option<RateControlMode>,
}

/// The outputs attached to the program pipeline, as
/// [`ProgramOutputs::attached_now`] reads them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttachedNow {
    /// A stream is attached.
    pub streaming: bool,
    /// A recording is attached.
    pub recording: bool,
}

/// One program pipeline shared by a recording and a stream; see the
/// module documentation. One start or stop runs at a time: each holds the
/// service's lock while the pipeline opens or drains, so call them off the
/// UI thread.
pub struct ProgramOutputs {
    launcher: Arc<dyn ProgramLauncher>,
    muxing: Arc<dyn MuxingPort>,
    outputs: Mutex<Outputs>,
    /// The stream's health as last read, for reads made while a start
    /// or a stop holds the outputs.
    last_health: Mutex<Option<StreamHealth>>,
    /// How long a recording's muxer may hold a stream back.
    recording_stall: Duration,
    /// How long a stopped recording waits for its last sound while live.
    recording_sound: Duration,
    /// Where the report of each pipeline stopped goes (ADR-0267).
    stopped: StoppedPipelines,
    /// Called just before each pipeline launches.
    before_launch: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl fmt::Debug for ProgramOutputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramOutputs").finish_non_exhaustive()
    }
}

impl ProgramOutputs {
    /// Outputs over the pipelines `launcher` opens; recordings are written
    /// by `muxing`.
    #[must_use]
    pub fn new(launcher: Arc<dyn ProgramLauncher>, muxing: Arc<dyn MuxingPort>) -> Self {
        Self {
            launcher,
            muxing,
            outputs: Mutex::new(Outputs::default()),
            last_health: Mutex::new(None),
            recording_stall: RECORDING_STALL_LIMIT,
            recording_sound: RECORDING_SOUND_LIMIT,
            stopped: StoppedPipelines::default(),
            before_launch: OnceLock::new(),
        }
    }

    /// Call `note` just before each pipeline launches, so that whoever
    /// keeps these outputs knows which settings it launched with. Set
    /// once; `note` runs under the outputs' lock and must not use them.
    pub(crate) fn note_launches(&self, note: impl Fn() + Send + Sync + 'static) {
        if self.before_launch.set(Box::new(note)).is_err() {
            warn!("these outputs already note their launches");
        }
    }

    /// These outputs with `limit` in place of [`RECORDING_STALL_LIMIT`]:
    /// how long a recording's muxer that takes no packet may hold an
    /// attached stream back before the recording is cut off. Applies to
    /// recordings started afterwards.
    #[must_use]
    pub fn with_recording_stall(mut self, limit: Duration) -> Self {
        self.recording_stall = limit;
        self
    }

    /// These outputs with `limit` in place of [`RECORDING_SOUND_LIMIT`].
    #[cfg(test)]
    pub(crate) fn with_recording_sound(mut self, limit: Duration) -> Self {
        self.recording_sound = limit;
        self
    }

    /// What the pipeline captures, or why nothing can be.
    ///
    /// # Errors
    ///
    /// Why nothing can be captured, in one sentence.
    pub fn setup(&self) -> Result<String, String> {
        self.launcher.setup()
    }

    /// Whether a recording is attached.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        lock(&self.outputs).recording.is_some()
    }

    /// What is attached now, without waiting: `None` while a start, a
    /// stop or a rate switch holds the outputs.
    #[must_use]
    pub fn attached_now(&self) -> Option<AttachedNow> {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(AttachedNow {
            streaming: outputs.stream.is_some(),
            recording: outputs.recording.is_some(),
        })
    }

    /// Whether the recording is paused.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        lock(&self.outputs)
            .recording
            .as_ref()
            .is_some_and(|recording| recording.session.state() == RecordingState::Paused)
    }

    /// Pause the recording: from the next slot of the canvas on, nothing
    /// is encoded until [`Self::resume_recording`], and the file plays on
    /// from there without a gap (TASK.md 8.1b). Not while live: the
    /// stream shares the encoder and needs every frame (ADR-0090).
    ///
    /// # Errors
    ///
    /// [`OutputError::NotRecording`]; [`OutputError::PauseWhileLive`];
    /// [`OutputError::Pause`] when paused already or before the first
    /// frame.
    pub fn pause_recording(&self) -> Result<(), OutputError> {
        let mut outputs = lock(&self.outputs);
        if outputs.recording.is_none() {
            return Err(OutputError::NotRecording);
        }
        if outputs.stream.is_some() {
            return Err(OutputError::PauseWhileLive);
        }
        let Outputs {
            pipeline,
            recording,
            ..
        } = &mut *outputs;
        let (Some(pipeline), Some(recording)) = (pipeline.as_ref(), recording.as_mut()) else {
            return Err(OutputError::PipelineEnded);
        };
        let now = recording.clock.now();
        if recording.session.state() == RecordingState::Paused {
            return Err(PauseError::Paused.into());
        }
        pipeline.pause.pause(now)?;
        recording
            .session
            .apply(RecordingCommand::Pause, now)
            .map_err(RecordingError::from)?;
        info!("recording paused");
        Ok(())
    }

    /// Resume the paused recording from the next slot of the canvas.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotRecording`]; [`OutputError::Pause`] when not
    /// paused.
    pub fn resume_recording(&self) -> Result<(), OutputError> {
        let mut outputs = lock(&self.outputs);
        let Outputs {
            pipeline,
            recording,
            ..
        } = &mut *outputs;
        let Some(recording) = recording.as_mut() else {
            return Err(OutputError::NotRecording);
        };
        let pipeline = pipeline.as_ref().ok_or(OutputError::PipelineEnded)?;
        if recording.session.state() != RecordingState::Paused {
            return Err(PauseError::NotPaused.into());
        }
        let now = recording.clock.now();
        pipeline.pause.resume(now)?;
        recording
            .session
            .apply(RecordingCommand::Resume, now)
            .map_err(RecordingError::from)?;
        info!("recording resumed");
        Ok(())
    }

    /// Whether a stream is attached.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        lock(&self.outputs).stream.is_some()
    }

    /// How the program side of the running stream fares: the frames the
    /// program lost and what the stream's timestamp guard left out since
    /// it started; `None` when no stream runs. Never waits: while a start,
    /// a stop or a rate switch holds the outputs, it returns what it read
    /// last.
    #[must_use]
    pub fn stream_health(&self) -> Option<StreamHealth> {
        let mut outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return *lock(&self.last_health),
        };
        let lost = outputs
            .pipeline
            .as_ref()
            .filter(|pipeline| pipeline.is_running())
            .map(ProgramPipeline::frames_lost_so_far);
        let health = outputs
            .stream_watch
            .as_mut()
            .map(|watch| watch.health(lost));
        *lock(&self.last_health) = health;
        health
    }

    /// The codecs the launcher says an encode of its own can have; see
    /// [`ProgramLauncher::stream_codecs`].
    #[must_use]
    pub fn stream_codecs(&self) -> Vec<VideoCodec> {
        self.launcher.stream_codecs()
    }

    /// Whether a stream can start here now: not when a recording holds the
    /// pipeline at its constant quality with an encoder that cannot switch
    /// its rate while it runs (rav1e, ADR-0090).
    #[must_use]
    pub fn takes_a_stream(&self) -> bool {
        let recording = {
            let outputs = lock(&self.outputs);
            matches!(outputs.rate, Some((ProgramRate::Recording, _))) && outputs.pipeline.is_some()
        };
        let stream = ProgramRate::Stream { max_kbps: None };
        !recording || self.launcher.rate_control(stream).is_some()
    }

    /// Feed `replay` from the running pipeline and every later one, or
    /// with `None` stop feeding the one set (TASK.md 8.3, ADR-0121). The
    /// replay never starts a pipeline: it fills while a recording, a
    /// stream or the clips ([`Self::start_clipping`]) run, and keeps what
    /// it holds when they stop.
    pub fn set_replay(&self, replay: Option<Arc<ReplayBuffer>>) {
        let mut outputs = lock(&self.outputs);
        if let Some(pipeline) = &outputs.pipeline {
            if let Some(replay) = &replay {
                pipeline.attach_replay(replay);
            } else {
                pipeline.detach_replay();
                if let Some(replay) = &outputs.replay {
                    // On the pipeline's own store: its window ends here.
                    replay.detach();
                }
            }
        }
        outputs.replay = replay;
    }

    /// The replay buffer set, if any.
    #[must_use]
    pub fn replay(&self) -> Option<Arc<ReplayBuffer>> {
        lock(&self.outputs).replay.clone()
    }

    /// Tap the running pipeline and every later one into `hook`, or with
    /// `None` stop tapping (TASK.md 17.2c). The hook stores nothing until
    /// an Instant Delay or the replay buffer holds it.
    pub fn set_store_hook(&self, hook: Option<Arc<StoreHook>>) {
        let mut outputs = lock(&self.outputs);
        if let Some(pipeline) = &outputs.pipeline {
            match &hook {
                Some(hook) => {
                    pipeline.attach_store(hook);
                }
                None => pipeline.detach_store(),
            }
        }
        outputs.store = hook;
    }

    /// Save what the replay buffer holds into `sink` as `container`, on a
    /// thread of its own through this service's muxer: the recording, the
    /// stream and the buffer go on meanwhile. Join the handle for the
    /// summary.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`] when no replay is set or it holds nothing
    /// yet; [`ReplayError::Thread`].
    pub fn save_replay(
        &self,
        container: Container,
        sink: MuxSink,
    ) -> Result<JoinHandle<Result<MuxSummary, ReplayError>>, ReplayError> {
        let replay = self.replay().ok_or(ReplayError::Empty)?;
        let clip = replay.take()?;
        spawn_save(clip, Arc::clone(&self.muxing), container, sink)
            .map_err(|error| ReplayError::Thread(error.to_string()))
    }

    /// The running pipeline, started for `rate` when there is none or the
    /// last one ended on its own.
    fn pipeline<'a>(
        &self,
        outputs: &'a mut Outputs,
        rate: ProgramRate,
    ) -> Result<&'a ProgramPipeline, OutputError> {
        if outputs
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running())
        {
            if let Some(ended) = outputs.pipeline.take() {
                warn!("the program pipeline had ended on its own; starting it again");
                let report = self.stopped.stop(ended);
                // A recording still attached was cut short there: its
                // stop reports how.
                if let Some(recording) = outputs.recording.as_mut() {
                    recording.ended.get_or_insert(report);
                }
                for (_, recording) in &mut outputs.beside {
                    recording.ended_under = true;
                }
            }
        }
        if outputs.pipeline.is_none() {
            self.launcher.setup().map_err(OutputError::Unavailable)?;
            if let Some(note) = self.before_launch.get() {
                note();
            }
            let game = self.launcher.game_picture();
            if let Some(game) = &game {
                game.renew();
            }
            let pipeline = self.launcher.launch(rate).map_err(OutputError::Launch)?;
            if let Some(game) = game {
                let _ = pipeline.game.set(game);
            }
            outputs.rate = Some((rate, pipeline.video().bitrate_kbps));
            // The store first: the replay reads it when there is one.
            if let Some(hook) = &outputs.store {
                pipeline.attach_store(hook);
            }
            if let Some(replay) = &outputs.replay {
                pipeline.attach_replay(replay);
            }
            outputs.pipeline = Some(pipeline);
        }
        outputs.pipeline.as_ref().ok_or(OutputError::PipelineEnded)
    }

    /// Stop the pipeline when no output is left on it.
    fn stop_idle_pipeline(&self, outputs: &mut Outputs) -> Option<PipelineReport> {
        if outputs.recording.is_some()
            || !outputs.beside.is_empty()
            || outputs.stream.is_some()
            || outputs.clipping
        {
            return None;
        }
        outputs.rate = None;
        outputs.lowered = None;
        let pipeline = outputs.pipeline.take()?;
        Some(self.stopped.stop(pipeline))
    }

    /// Start recording into `target`, starting the pipeline when no
    /// stream runs. The file starts at the next keyframe.
    ///
    /// # Errors
    ///
    /// [`OutputError::AlreadyRecording`]; why the pipeline did not start;
    /// [`OutputError::Recording`] when the container does not take the
    /// codec or the muxer did not start. A pipeline started for this
    /// recording is stopped again on failure.
    pub fn start_recording(&self, target: RecordingTarget) -> Result<RecordingClock, OutputError> {
        self.start_recording_with(target, None, &RecordedTracks::All)
    }

    /// [`Self::start_recording`], or [`Self::start_split_recording`] with
    /// `split`, writing only the recorded tracks `tracks` keeps (TASK.md
    /// 8.1f, ADR-0191). The pipeline still encodes every track, since a
    /// stream or the replay buffer may carry them; the recording's file
    /// declares and receives the kept ones, in their order. A choice that
    /// keeps none records the picture alone.
    ///
    /// # Errors
    ///
    /// As [`Self::start_split_recording`]; the container is checked
    /// against the kept tracks only.
    pub fn start_recording_of(
        &self,
        target: RecordingTarget,
        split: Option<RecordingSplit>,
        tracks: &RecordedTracks,
    ) -> Result<RecordingClock, OutputError> {
        if let Some(split) = &split {
            split
                .limits
                .validate()
                .map_err(|reason| OutputError::Recording(RecordingError::InvalidPlan(reason)))?;
        }
        self.start_recording_with(target, split, tracks)
    }

    /// [`Self::start_recording`] into consecutive files (TASK.md 8.1f,
    /// ADR-0176): `target` takes the first file and, once a file reaches
    /// one of `split`'s limits, the recording goes on at the next video
    /// keyframe in the file `split.next` gives, each a whole container
    /// with its own journal, opened through this service's muxer. The
    /// shared encoder is asked for that keyframe; while live, the stream
    /// gets it too. [`Self::stop_recording`] lists every file.
    ///
    /// # Errors
    ///
    /// As [`Self::start_recording`]; [`OutputError::Recording`] with
    /// [`RecordingError::InvalidPlan`] when no limit is set or a limit is
    /// zero, before anything starts.
    pub fn start_split_recording(
        &self,
        target: RecordingTarget,
        split: RecordingSplit,
    ) -> Result<RecordingClock, OutputError> {
        split
            .limits
            .validate()
            .map_err(|reason| OutputError::Recording(RecordingError::InvalidPlan(reason)))?;
        self.start_recording_with(target, Some(split), &RecordedTracks::All)
    }

    fn start_recording_with(
        &self,
        target: RecordingTarget,
        split: Option<RecordingSplit>,
        tracks: &RecordedTracks,
    ) -> Result<RecordingClock, OutputError> {
        let mut outputs = lock(&self.outputs);
        if outputs.recording.is_some() {
            return Err(OutputError::AlreadyRecording);
        }
        Self::restore_before_recording(&mut outputs)?;
        self.join_clips(&mut outputs);
        let attached = self
            .attach_recording(&mut outputs, target, split, tracks, Place::Main)
            .map(|(recording, clock)| {
                outputs.recording = Some(recording);
                clock
            });
        if attached.is_err() {
            if let Some(report) = self.stop_idle_pipeline(&mut outputs) {
                info!(
                    healthy = report.healthy(),
                    "the pipeline started for it stopped"
                );
            }
        }
        attached
    }

    #[allow(clippy::too_many_lines)]
    fn attach_recording(
        &self,
        outputs: &mut Outputs,
        target: RecordingTarget,
        split: Option<RecordingSplit>,
        chosen: &RecordedTracks,
        place: Place,
    ) -> Result<(AttachedRecording, RecordingClock), OutputError> {
        let RecordingTarget {
            container,
            sync_policy,
            output,
        } = target;
        outputs.recordings += 1;
        let id = RecordingSessionId::from_raw(outputs.recordings);
        let pipeline = self.pipeline(outputs, ProgramRate::Recording)?;
        let video = pipeline.video();
        let sound = pipeline.sound();
        // The recorded tracks this file holds, by their place among them.
        let kept = chosen.kept_positions(pipeline.recorded_taps());
        let kept_tracks: Vec<&AudioTrackConfig> =
            kept.iter().map(|&at| &sound.recorded[at]).collect();
        check_codecs(
            container,
            std::iter::once(Codec::Video(video.codec))
                .chain(kept_tracks.iter().map(|track| Codec::Audio(track.codec))),
        )
        .map_err(|refused| RecordingError::InvalidPlan(refused.to_string()))?;
        let clock = Arc::clone(pipeline.clock());
        let mut session = RecordingSession::new(id, "recording");
        session
            .apply(RecordingCommand::Start, clock.now())
            .map_err(RecordingError::from)?;
        let RecordingOutput { sink, journal } = output;
        let tracks: Vec<TrackConfig> = std::iter::once(TrackConfig::Video(video.track()))
            .chain(
                kept_tracks
                    .iter()
                    .map(|&track| TrackConfig::Audio(track.clone())),
            )
            .collect();
        let split_tracks = split.is_some().then(|| tracks.clone());
        let writer = self
            .muxing
            .open(container, tracks, sink)
            .map_err(RecordingError::from)?;
        let (sender, packets) = bounded(pipeline.packet_queue_capacity);
        let (canceller, token) = cancellation_pair();
        let durability = Durability {
            policy: sync_policy,
            journal,
        };
        let mut audio_queues: Vec<Option<TrackQueue>> =
            sound.recorded.iter().map(|_| None).collect();
        let mut audio_inputs = Vec::with_capacity(kept.len());
        for (order, &at) in kept.iter().enumerate() {
            let (sender, packets) = bounded(pipeline.packet_queue_capacity);
            audio_queues[at] = Some(TrackQueue {
                sender,
                priming: sound.recorded[at].priming_samples,
            });
            audio_inputs.push((order + 1, packets));
        }
        let guard = TimestampGuard::default();
        let timestamps = guard.handle();
        let split_log = split
            .is_some()
            .then(|| Arc::new(Mutex::new(SplitLog::default())));
        let mux = if let (Some(split), Some(tracks), Some(log)) = (split, split_tracks, &split_log)
        {
            let mut inputs = vec![(0, packets)];
            inputs.append(&mut audio_inputs);
            let setup = SplitSetup {
                plan: SplitPlan {
                    limits: split.limits,
                    next: split.next,
                    muxing: Arc::clone(&self.muxing),
                },
                container,
                tracks,
                policy: sync_policy,
                // The encoder is shared: the split asks through the flag
                // every output raises.
                signal: Arc::new(KeyframeSignal::sharing(Arc::clone(&pipeline.keyframe))),
                log: Arc::clone(log),
            };
            spawn_split_mux_loop(MUX_THREAD, setup, writer, durability, inputs, token, guard)
        } else if kept.is_empty() {
            spawn_guarded_mux_loop(MUX_THREAD, writer, 0, packets, durability, token, guard)
        } else {
            let mut inputs = vec![(0, packets)];
            inputs.append(&mut audio_inputs);
            spawn_guarded_multitrack_mux_loop(MUX_THREAD, writer, inputs, durability, token, guard)
        }
        .map_err(|error| RecordingError::Thread(error.to_string()))?;
        let counters = Arc::new(BranchCounters::default());
        let branch = RecordBranch::new(
            sender,
            audio_queues,
            pipeline.video().frame_rate,
            Arc::clone(&counters),
            self.recording_stall,
        );
        let capture_dropped_at_start = pipeline.capture_metrics().frames_dropped;
        if !pipeline.attach_recording(branch, place) {
            // The queue's sender is gone with the branch: the muxer ends.
            canceller.cancel();
            let _ = mux.join();
            return Err(OutputError::PipelineEnded);
        }
        let started = clock.now();
        session
            .apply(RecordingCommand::Started, started)
            .map_err(RecordingError::from)?;
        let drain_timeout = pipeline.drain_timeout;
        let outputs_branches = Arc::clone(&pipeline.branches);
        let outputs_counters = Arc::clone(&counters);
        let pause = Arc::clone(&pipeline.pause);
        let earlier_pauses = pause.spans().len();
        info!(id = id.get(), "recording attached to the program pipeline");
        let attached = AttachedRecording {
            session,
            clock: Arc::clone(&clock),
            mux,
            canceller,
            timestamps: timestamps.clone(),
            counters,
            capture_dropped_at_start,
            drain_timeout,
            pause: Arc::clone(&pause),
            earlier_pauses,
            ended: None,
            ended_under: false,
            audio_cut_short: 0,
            split: split_log,
        };
        let clock = RecordingClock {
            clock,
            started,
            pause,
            earlier_pauses,
            counters: outputs_counters,
            branches: outputs_branches,
            timestamps,
        };
        Ok((attached, clock))
    }

    /// Stop the recording. With no stream running and no clips kept the
    /// whole pipeline stops and drains into the file; otherwise the recording is
    /// detached at the current picture and the stream goes on: the stop
    /// waits for the sound of that picture, which takes a few tens of
    /// milliseconds, for at most [`RECORDING_SOUND_LIMIT`]. The file is
    /// then finished without holding the outputs: a disk that takes its
    /// time does not hold up the end of the stream. A pipeline
    /// that ended on its own under the recording fails it, whether or not
    /// a stream was attached too.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotRecording`], or a muxer thread that panicked.
    pub fn stop_recording(&self) -> Result<ProgramRecordingReport, OutputError> {
        let began = Instant::now();
        let mut outputs = lock(&self.outputs);
        let mut recording = outputs.recording.take().ok_or(OutputError::NotRecording)?;
        let ended_on_its_own = outputs
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running());
        let pipeline = if let Some(report) = self.stop_idle_pipeline(&mut outputs) {
            Some(report)
        } else if ended_on_its_own {
            // A stream is attached to it too; it gets nothing more either.
            let pipeline = outputs.pipeline.take();
            pipeline.map(|pipeline| self.stopped.stop(pipeline))
        } else {
            if let Some(pipeline) = &outputs.pipeline {
                recording.audio_cut_short = pipeline.end_recording(self.recording_sound);
                pipeline.resume_for_clips();
            }
            recording.ended.take()
        };
        let dropped_now = pipeline.as_ref().map_or_else(
            || {
                outputs
                    .pipeline
                    .as_ref()
                    .map_or(0, |pipeline| pipeline.capture_metrics().frames_dropped)
            },
            |report| report.capture.frames_dropped,
        );
        // The file may wait for a slow disk: the stream, which lost this
        // recording above, is ended or retried meanwhile.
        drop(outputs);
        let drained = began.elapsed();
        let report = recording.finish(dropped_now, pipeline)?;
        let ms = |span: Duration| span.as_secs_f64() * 1000.0;
        info!(
            state = ?report.state,
            sent = report.sent,
            joined_after = report.joined_after,
            audio_lost_at_start = report.audio_lost_at_start,
            audio_cut_short = report.audio_cut_short,
            timestamps_rejected = report.timestamps.rejected(),
            drained_ms = ms(drained),
            file_ms = ms(began.elapsed().saturating_sub(drained)),
            "recording stopped"
        );
        Ok(report)
    }

    /// Go live: start the pipeline when no recording runs (its encoder
    /// then suits a stream, `max_kbps` at most), start the stream with
    /// `start` over the pipeline's layout, and offer it every later
    /// packet, from a keyframe asked for at once.
    ///
    /// # Errors
    ///
    /// [`OutputError::AlreadyStreaming`]; why the pipeline did not start;
    /// [`OutputError::Streaming`] when `start` failed. A pipeline started
    /// for this stream is stopped again on failure.
    pub fn start_stream(
        &self,
        max_kbps: Option<u32>,
        start: impl FnOnce(StreamLayout) -> Result<StreamSession, StreamingError>,
    ) -> Result<ProgramVideo, OutputError> {
        self.start_stream_routed(max_kbps, |layout, _| start(layout))
    }

    /// [`Self::start_stream`], where `start` also receives what each
    /// destination publishes of the layout's audio tracks
    /// ([`ProgramSound::selection`]), for
    /// [`StreamingService::start_routed`](crate::services::streaming::StreamingService::start_routed):
    /// with it each destination streams its own mix (ADR-0136,
    /// ADR-0152). Without [`ProgramAudio::routed`] the selection gives
    /// every destination every track.
    ///
    /// # Errors
    ///
    /// As [`Self::start_stream`].
    pub fn start_stream_routed(
        &self,
        max_kbps: Option<u32>,
        start: impl FnOnce(StreamLayout, AudioSelection) -> Result<StreamSession, StreamingError>,
    ) -> Result<ProgramVideo, OutputError> {
        let mut outputs = lock(&self.outputs);
        if outputs.stream.is_some() {
            return Err(OutputError::AlreadyStreaming);
        }
        if outputs
            .recording
            .as_ref()
            .is_some_and(|recording| recording.session.state() == RecordingState::Paused)
        {
            return Err(OutputError::Paused);
        }
        self.join_clips(&mut outputs);
        if outputs.pipeline.is_some() {
            if let Some(refusal) = self.launcher.stream_refusal() {
                return Err(OutputError::Launch(refusal));
            }
        }
        let attached = self.attach_stream(&mut outputs, max_kbps, start);
        if attached.is_err() {
            if let Some(report) = self.stop_idle_pipeline(&mut outputs) {
                info!(
                    healthy = report.healthy(),
                    "the pipeline started for it stopped"
                );
            } else if outputs.clips_alone() {
                // The refused stream may have switched the encoder.
                let _ = self.switch_to(&mut outputs, ProgramRate::Recording);
            }
        }
        attached
    }

    fn attach_stream(
        &self,
        outputs: &mut Outputs,
        max_kbps: Option<u32>,
        start: impl FnOnce(StreamLayout, AudioSelection) -> Result<StreamSession, StreamingError>,
    ) -> Result<ProgramVideo, OutputError> {
        let wanted = ProgramRate::Stream { max_kbps };
        // Before the encoder leaves a recording's rate: a stream whose
        // sound does not open changes nothing of it. Held until the stream
        // is attached.
        let _joining = self.pipeline(outputs, wanted)?.prepare_stream_sound()?;
        self.switch_to(outputs, wanted)?;
        outputs.stream_rate = self.launcher.rate_control(wanted);
        let bitrate_kbps = outputs.rate.and_then(|(_, kbps)| kbps);
        let pipeline = outputs
            .pipeline
            .as_ref()
            .ok_or(OutputError::PipelineEnded)?;
        let mut video = pipeline.video().clone();
        video.bitrate_kbps = bitrate_kbps;
        let mut layout = pipeline.stream_layout();
        layout.video.bitrate_kbps = bitrate_kbps;
        let session = start(layout, pipeline.sound().selection.clone())?;
        let Some(timestamps) = pipeline.attach_stream(session.sink()) else {
            let _ = session.abort();
            return Err(OutputError::PipelineEnded);
        };
        let lost_at_start = pipeline.frames_lost_so_far();
        let branches = Arc::clone(&pipeline.branches);
        outputs.stream_branches = Some(branches);
        outputs.stream_watch = Some(StreamWatch {
            timestamps,
            lost_at_start,
            lost: 0,
        });
        info!(
            destinations = session.destinations().len(),
            "stream attached to the program pipeline"
        );
        outputs.stream = Some(session);
        Ok(video)
    }

    /// Switch the running pipeline's encoder to `wanted` when it uses
    /// another rate (ADR-0090). A stream may not join a recording at the
    /// recording's constant quality: without a switch it is refused. A
    /// recording left alone keeps the stream's rate when its encoder
    /// cannot switch back.
    fn switch_to(&self, outputs: &mut Outputs, wanted: ProgramRate) -> Result<(), OutputError> {
        let Some((now, _)) = outputs.rate else {
            return Ok(());
        };
        if now == wanted {
            return Ok(());
        }
        let refuse = matches!(wanted, ProgramRate::Stream { .. });
        let Some(mode) = self.launcher.rate_control(wanted) else {
            return if refuse && now == ProgramRate::Recording {
                Err(OutputError::RateSwitch(RATE_CANNOT_SWITCH.to_owned()))
            } else {
                Ok(())
            };
        };
        let pipeline = outputs
            .pipeline
            .as_ref()
            .ok_or(OutputError::PipelineEnded)?;
        // A stream waits for its rate; a recording left alone does not
        // hold up the stream's stop.
        let wait = refuse.then_some(SWITCH_WAIT);
        match pipeline.switch_rate(mode, false, wait) {
            Ok(()) => {
                outputs.rate = Some((wanted, target_kbps(mode)));
                Ok(())
            }
            Err(reason) if refuse => Err(OutputError::RateSwitch(reason)),
            Err(_) => Ok(()),
        }
    }

    /// What each destination that keeps sources live past Instant Delay
    /// mixes in while it is delayed, as the running pipeline planned its
    /// sound (ADR-0243); none without a pipeline.
    #[must_use]
    pub fn kept_mixes(&self) -> Vec<KeptMix> {
        lock(&self.outputs)
            .pipeline
            .as_ref()
            .map_or_else(Vec::new, |pipeline| pipeline.kept.clone())
    }

    /// Connect `destination` of the running stream again after it failed
    /// (see [`StreamSession::retry`]), with `resolved` read again and
    /// `gate` applied again. The pipeline, the recording and the other
    /// destinations go on untouched.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotStreaming`], or why the session refused.
    pub fn retry_stream(
        &self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        gate: &TargetGate<'_>,
    ) -> Result<(), OutputError> {
        let mut outputs = lock(&self.outputs);
        let session = outputs.stream.as_mut().ok_or(OutputError::NotStreaming)?;
        session.retry(destination, resolved, gate)?;
        Ok(())
    }

    /// End the stream. Without a recording the pipeline stops first, so
    /// the stream gets the encoder's tail; otherwise the stream is
    /// detached at the current packet and the recording goes on. Then
    /// the destinations send what is queued and unpublish, within the
    /// streaming service's drain time.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotStreaming`].
    pub fn stop_stream(&self) -> Result<StreamReport, OutputError> {
        self.end_stream(StreamSession::stop)
    }

    /// [`Self::stop_stream`], where `end` ends the session.
    fn end_stream(
        &self,
        end: impl FnOnce(StreamSession) -> StreamReport,
    ) -> Result<StreamReport, OutputError> {
        let mut outputs = lock(&self.outputs);
        let session = outputs.stream.take().ok_or(OutputError::NotStreaming)?;
        let watch = outputs.stream_watch.take();
        outputs.stream_branches = None;
        outputs.lowered = None;
        outputs.stream_rate = None;
        let lost = outputs
            .pipeline
            .as_ref()
            .filter(|pipeline| pipeline.is_running())
            .map(ProgramPipeline::frames_lost_so_far);
        *lock(&self.last_health) = None;
        if let Some(report) = self.stop_idle_pipeline(&mut outputs) {
            info!(healthy = report.healthy(), "the program pipeline stopped");
        } else {
            if let Some(pipeline) = &outputs.pipeline {
                pipeline.detach_stream();
            }
            // The recording goes on at its own rate again; a switch back
            // never fails the stream's stop.
            let _ = self.switch_to(&mut outputs, ProgramRate::Recording);
        }
        drop(outputs);
        let report = end(session);
        // Read after the branch left the fan-out: its guard's final report.
        let health = watch.map(|mut watch| watch.health(lost));
        info!(
            frames_lost = health.map(|health| health.frames_lost),
            timestamps_rejected = health.map(|health| health.timestamps.rejected()),
            "stream stopped"
        );
        Ok(report)
    }
}

mod beside;
pub use beside::BesideId;
use beside::Place;
#[cfg(test)]
mod beside_tests;

mod clipping;
pub use clipping::CLIPS_NEED_H264;
#[cfg(test)]
mod clipping_tests;
mod clips;
#[cfg(test)]
mod clips_tests;
mod destination_control;

mod ended;
pub use ended::{RecordingEnd, PIPELINE_FAILED};

mod planned;
pub use planned::PlannedStream;

mod record_branch;
use record_branch::{BranchCounters, Delivery, RecordBranch, TrackQueue};

mod stream_branch;
pub use stream_branch::StreamHealth;

mod stream_lost;
use stream_branch::{StreamBranch, StreamWatch};
pub use stream_lost::StreamLife;

mod stream_bitrate;
use stream_bitrate::LoweredStream;
pub use stream_bitrate::{StreamBitrate, StreamBitrateError};

mod recorded_codecs;

mod stats_feed;
use stats_feed::StoppedPipelines;
pub use stats_feed::{PipelineNow, PipelineReports};

#[cfg(test)]
mod audio_edges_tests;
#[cfg(test)]
mod chosen_tracks_tests;
#[cfg(test)]
mod destination_mix_tests;
#[cfg(test)]
mod ended_tests;
#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod pacing_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod shared_audio_tests;
#[cfg(test)]
mod split_tests;
#[cfg(test)]
mod stall_tests;
#[cfg(test)]
mod stats_feed_tests;
#[cfg(test)]
mod store_hook_tests;
#[cfg(test)]
mod stream_bitrate_tests;
#[cfg(test)]
mod stream_timestamps_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timestamps_tests;
