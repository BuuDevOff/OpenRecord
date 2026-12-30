//! Encoder thread: feeds captured frames to an encoder session and
//! forwards the packets it produces (ADR-0007).
//!
//! Backpressure policy: encoded packets are never dropped here, because a
//! decoder needs every packet up to the next keyframe. When the consumer
//! is slow, forwarding blocks, the encoder stops pulling frames, and the
//! bounded capture queue upstream drops *raw frames* instead (ADR-0006).
//! Per-destination isolation, where dropping is keyframe-aware, belongs
//! to the output fan-out stage, not to the encoder.
//!
//! The loop measures itself without allocating (ADR-0050): the time from
//! feeding a frame to its packet coming out of the encoder, in a fixed
//! histogram, and the frames whose feed and drain took longer than the
//! frame budget, when one is given.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{select, Receiver, Sender};
use openrecord_media_core::Timestamp;
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::capture::{CapturedAudioFrame, CapturedVideoFrame};
use crate::ports::encoding::{AudioEncoder, EncodedPacket, EncoderError, VideoEncoder};

/// Uniform view of the video and audio encoder sessions, so one loop
/// drives both.
pub trait EncodeSession: Send {
    /// Message the loop receives from upstream.
    type Input: Send + 'static;

    /// Hand one input to the encoder.
    fn feed(&mut self, input: &Self::Input) -> Result<(), EncoderError>;

    /// Move every packet produced so far into `out`.
    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Finish the stream and move the remaining packets into `out`.
    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// The presentation time the packet of `input` will carry, when the
    /// encoder keeps it (one packet per input, as video encoders do), so
    /// the loop can time each input to its packet. `None`: not timed.
    fn input_pts(&self, input: &Self::Input) -> Option<Timestamp> {
        let _ = input;
        None
    }

    /// Whether `input` is held back from the encoder: a frame of a
    /// paused recording (TASK.md 8.1b). The loop does not feed it and
    /// counts it apart. `false` by default.
    fn holds_back(&self, input: &Self::Input) -> bool {
        let _ = input;
        false
    }
}

impl EncodeSession for Box<dyn VideoEncoder + Send> {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        (**self).feed(&input.frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).flush(out)
    }

    fn input_pts(&self, input: &CapturedVideoFrame) -> Option<Timestamp> {
        Some(input.frame.pts())
    }
}

impl EncodeSession for Box<dyn AudioEncoder + Send> {
    type Input = CapturedAudioFrame;

    fn feed(&mut self, input: &CapturedAudioFrame) -> Result<(), EncoderError> {
        (**self).feed(&input.frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).flush(out)
    }
}

/// Upper bounds of the buckets of a [`LatencyHistogram`], in
/// microseconds; one more bucket holds everything slower.
pub const LATENCY_BUCKETS_MICROS: [u64; 20] = [
    250, 500, 1_000, 2_000, 3_000, 4_000, 5_000, 6_000, 8_000, 10_000, 12_000, 14_000, 16_000,
    20_000, 25_000, 33_000, 50_000, 67_000, 100_000, 250_000,
];

/// Samples a [`RecentLatencies`] keeps: about eight seconds of a video at
/// 60 pictures a second.
pub const RECENT_LATENCIES: usize = 512;

/// The last durations measured, each to the microsecond: a figure drawn
/// with three decimals says one that was measured, where a bucket of a
/// [`LatencyHistogram`] only bounds it (ADR-0445).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RecentLatencies {
    micros: [u32; RECENT_LATENCIES],
    /// Durations measured since the start; the next one goes at this
    /// place, modulo the room.
    taken: u64,
}

impl Default for RecentLatencies {
    fn default() -> Self {
        Self {
            micros: [0; RECENT_LATENCIES],
            taken: 0,
        }
    }
}

impl fmt::Debug for RecentLatencies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecentLatencies")
            .field("taken", &self.taken)
            .finish_non_exhaustive()
    }
}

impl RecentLatencies {
    /// `latency` in whole microseconds, at most an hour and some.
    #[must_use]
    pub fn micros(latency: Duration) -> u32 {
        u32::try_from(latency.as_micros()).unwrap_or(u32::MAX)
    }

    /// Keep `micros`, over the oldest one once full.
    pub fn push(&mut self, micros: u32) {
        #[allow(clippy::cast_possible_truncation)] // Less than the room.
        let place = (self.taken % RECENT_LATENCIES as u64) as usize;
        self.micros[place] = micros;
        self.taken += 1;
    }

    /// The durations kept, oldest first, in microseconds.
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let room = RECENT_LATENCIES as u64;
        (self.taken.saturating_sub(room)..self.taken).map(move |at| {
            #[allow(clippy::cast_possible_truncation)] // Less than the room.
            let place = (at % room) as usize;
            self.micros[place]
        })
    }

    /// Keep those of `newer` after these.
    pub fn extend(&mut self, newer: &Self) {
        for micros in newer.iter() {
            self.push(micros);
        }
    }

    /// The duration at each of `per_mille`/1000 of those kept (nearest
    /// rank); `None` when there is none.
    #[must_use]
    pub fn quantiles<const N: usize>(&self, per_mille: [u64; N]) -> Option<[Duration; N]> {
        #[allow(clippy::cast_possible_truncation)] // At most the room.
        let count = self.taken.min(RECENT_LATENCIES as u64) as usize;
        if count == 0 {
            return None;
        }
        // Full or not, the ones kept are the first `count`.
        let mut sorted = self.micros;
        let sorted = &mut sorted[..count];
        sorted.sort_unstable();
        Some(per_mille.map(|per_mille| {
            let rank = (count as u64 * per_mille.min(1000)).div_ceil(1000).max(1);
            #[allow(clippy::cast_possible_truncation)] // At most `count`.
            let at = rank as usize - 1;
            Duration::from_micros(u64::from(sorted[at]))
        }))
    }
}

/// A histogram of durations in fixed buckets: recording a sample never
/// allocates. Quantiles are the upper bound of the bucket that holds them,
/// never more than the largest sample.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyHistogram {
    counts: [u64; LATENCY_BUCKETS_MICROS.len() + 1],
    total_nanos: u64,
    max_nanos: u64,
    recent: RecentLatencies,
}

impl LatencyHistogram {
    /// Count one sample.
    pub fn record(&mut self, latency: Duration) {
        let micros = u64::try_from(latency.as_micros()).unwrap_or(u64::MAX);
        let bucket = LATENCY_BUCKETS_MICROS.partition_point(|bound| *bound < micros);
        self.counts[bucket] += 1;
        self.recent.push(RecentLatencies::micros(latency));
        let nanos = u64::try_from(latency.as_nanos()).unwrap_or(u64::MAX);
        self.total_nanos = self.total_nanos.saturating_add(nanos);
        self.max_nanos = self.max_nanos.max(nanos);
    }

    /// Add the samples of `other`.
    pub fn merge(&mut self, other: &Self) {
        for (count, more) in self.counts.iter_mut().zip(other.counts) {
            *count += more;
        }
        self.total_nanos = self.total_nanos.saturating_add(other.total_nanos);
        self.max_nanos = self.max_nanos.max(other.max_nanos);
        self.recent.extend(&other.recent);
    }

    /// The last samples, as measured.
    #[must_use]
    pub fn recent(&self) -> &RecentLatencies {
        &self.recent
    }

    /// Samples recorded.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// Samples per bucket, in the order of [`LATENCY_BUCKETS_MICROS`],
    /// then the bucket of everything slower; for merging histograms.
    #[must_use]
    pub fn bucket_counts(&self) -> [u64; LATENCY_BUCKETS_MICROS.len() + 1] {
        self.counts
    }

    /// Sum of the samples.
    #[must_use]
    pub fn sum(&self) -> Duration {
        Duration::from_nanos(self.total_nanos)
    }

    /// Mean of the samples.
    #[must_use]
    pub fn mean(&self) -> Option<Duration> {
        let count = self.count();
        (count > 0).then(|| Duration::from_nanos(self.total_nanos / count))
    }

    /// The largest sample.
    #[must_use]
    pub fn max(&self) -> Option<Duration> {
        (self.count() > 0).then(|| Duration::from_nanos(self.max_nanos))
    }

    /// An upper bound of the `per_mille`/1000 quantile (nearest rank): the
    /// bound of the bucket holding that sample, or the largest sample if
    /// smaller.
    #[must_use]
    pub fn quantile(&self, per_mille: u64) -> Option<Duration> {
        let count = self.count();
        if count == 0 {
            return None;
        }
        let rank = (count * per_mille.min(1000)).div_ceil(1000).max(1);
        let mut seen = 0;
        let max = Duration::from_nanos(self.max_nanos);
        for (bucket, bucket_count) in self.counts.iter().enumerate() {
            seen += bucket_count;
            if seen >= rank {
                return Some(
                    LATENCY_BUCKETS_MICROS
                        .get(bucket)
                        .map_or(max, |micros| Duration::from_micros(*micros).min(max)),
                );
            }
        }
        Some(max)
    }
}

/// Why an encode loop stopped.
#[derive(Debug, Clone)]
pub enum EncodeLoopExit {
    /// Upstream closed the input; the encoder was flushed and every packet
    /// forwarded. This is the graceful path.
    InputClosed,
    /// The packet consumer went away.
    OutputClosed,
    /// The loop was cancelled. The encoder is not flushed: cancellation
    /// is the abort path.
    Cancelled,
    /// The encoder failed. `DeviceLost` may be worth one reopen.
    Failed(EncoderError),
}

/// The upper bounds of a [`Pace`]'s buckets, in thousandths of the time
/// one picture lasts; the last bucket takes everything longer. The bounds
/// are close together around one picture, where a steady video is.
pub const PACE_BOUNDS_MILLE: [u64; 18] = [
    500, 800, 900, 950, 1_000, 1_050, 1_100, 1_200, 1_350, 1_500, 2_000, 2_500, 3_000, 4_000,
    6_000, 10_000, 20_000, 60_000,
];

/// The time between two pictures given to an encoder one after the other,
/// against the time one picture lasts (ADR-0369): how steady the video is
/// as it is encoded. A picture the canvas repeats counts like any other;
/// a pause does not count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pace {
    counts: [u64; PACE_BOUNDS_MILLE.len() + 1],
}

impl Pace {
    /// Count one `interval` where a picture lasts `picture`.
    fn record(&mut self, interval: Duration, picture: Duration) {
        let mille = interval.as_nanos().saturating_mul(1000) / picture.as_nanos().max(1);
        let mille = u64::try_from(mille).unwrap_or(u64::MAX);
        self.counts[PACE_BOUNDS_MILLE.partition_point(|bound| *bound < mille)] += 1;
    }

    /// Add the intervals of `other`.
    pub fn merge(&mut self, other: &Self) {
        for (count, more) in self.counts.iter_mut().zip(other.counts) {
            *count = count.saturating_add(more);
        }
    }

    /// The intervals counted after `earlier`.
    #[must_use]
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            counts: std::array::from_fn(|at| self.counts[at].saturating_sub(earlier.counts[at])),
        }
    }

    /// Intervals counted.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// Intervals longer than `mille` thousandths of a picture, one of
    /// [`PACE_BOUNDS_MILLE`].
    #[must_use]
    pub fn longer_than(&self, mille: u64) -> u64 {
        let from = PACE_BOUNDS_MILLE.partition_point(|bound| *bound <= mille);
        self.counts[from..].iter().sum()
    }

    /// The `per_mille`/1000 quantile (nearest rank) in thousandths of a
    /// picture: the upper bound of its bucket. `None` without an interval,
    /// or when it is longer than every bound.
    #[must_use]
    pub fn quantile_mille(&self, per_mille: u64) -> Option<u64> {
        let rank = self.count().saturating_mul(per_mille).div_ceil(1000);
        if rank == 0 {
            return None;
        }
        let mut seen = 0;
        let at = self.counts.iter().position(|count| {
            seen += count;
            seen >= rank
        })?;
        PACE_BOUNDS_MILLE.get(at).copied()
    }
}

/// What came out of an encoder, and how steadily pictures went in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodeOutput {
    /// Bytes of every packet.
    pub bytes: u64,
    /// Packets that begin with a keyframe.
    pub keyframes: u64,
    /// Bytes of those.
    pub keyframe_bytes: u64,
    /// How steadily pictures went in; empty without a
    /// [`frame_budget`](EncodeLoopOptions::frame_budget).
    pub pace: Pace,
}

impl EncodeOutput {
    /// Add what `other` counted.
    pub fn merge(&mut self, other: &Self) {
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.keyframes = self.keyframes.saturating_add(other.keyframes);
        self.keyframe_bytes = self.keyframe_bytes.saturating_add(other.keyframe_bytes);
        self.pace.merge(&other.pace);
    }
}

/// What a running encode loop did so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodeProgress {
    /// As [`EncodeLoopReport::feed_to_packet`].
    pub latency: LatencyHistogram,
    /// As [`EncodeLoopReport::frames_encoded`].
    pub frames_encoded: u64,
    /// As [`EncodeLoopReport::frames_skipped_busy`].
    pub frames_skipped_busy: u64,
    /// As [`EncodeLoopReport::frames_over_budget`].
    pub frames_over_budget: u64,
    /// As [`EncodeLoopReport::output`].
    pub output: EncodeOutput,
}

impl EncodeProgress {
    /// Add what `other` did.
    pub fn merge(&mut self, other: &Self) {
        self.latency.merge(&other.latency);
        self.frames_encoded = self.frames_encoded.saturating_add(other.frames_encoded);
        self.frames_skipped_busy = self
            .frames_skipped_busy
            .saturating_add(other.frames_skipped_busy);
        self.frames_over_budget = self
            .frames_over_budget
            .saturating_add(other.frames_over_budget);
        self.output.merge(&other.output);
    }
}

/// What an encode loop did before it stopped.
#[derive(Debug, Clone)]
pub struct EncodeLoopReport {
    /// Inputs accepted by the encoder.
    pub frames_encoded: u64,
    /// Inputs skipped because the encoder stayed busy after a drain.
    pub frames_skipped_busy: u64,
    /// Inputs held back from the encoder while the recording was paused
    /// ([`EncodeSession::holds_back`]).
    pub frames_paused: u64,
    /// Packets handed to the consumer.
    pub packets_forwarded: u64,
    /// Time from the start of `feed` to the end of the `drain` (or
    /// `flush`) that returned the input's packet, for sessions that time
    /// their inputs ([`EncodeSession::input_pts`]). With B-frames it
    /// includes the wait for the frames a picture is reordered behind.
    pub feed_to_packet: LatencyHistogram,
    /// Accepted inputs whose `feed` and `drain` together took longer than
    /// [`EncodeLoopOptions::frame_budget`] times the packets that drain
    /// returned (at least one): the encoder did not keep up with real time
    /// for that frame. A drain that returns a B-frame group has a budget
    /// for each picture of it. Zero without a budget.
    pub frames_over_budget: u64,
    /// What came out of the encoder, and how steadily pictures went in.
    pub output: EncodeOutput,
    /// Why the loop stopped.
    pub exit: EncodeLoopExit,
}

impl EncodeLoopReport {
    /// What the loop did, as its meter tells it while it runs.
    #[must_use]
    pub const fn progress(&self) -> EncodeProgress {
        EncodeProgress {
            latency: self.feed_to_packet,
            frames_encoded: self.frames_encoded,
            frames_skipped_busy: self.frames_skipped_busy,
            frames_over_budget: self.frames_over_budget,
            output: self.output,
        }
    }
}

/// How an encode loop measures itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodeLoopOptions {
    /// The time one input may take, usually the frame duration; `None`
    /// counts no input as over budget.
    pub frame_budget: Option<Duration>,
}

/// What a loop did while it runs, for readers on other threads such as the
/// Stats panel (ADR-0240, ADR-0263, ADR-0369). The loop publishes its
/// figures each time a drain timed a packet; a reading is
/// what the loop's report will hold so far, never more.
#[derive(Debug, Default)]
pub struct EncodeMeter {
    progress: Mutex<EncodeProgress>,
}

impl EncodeMeter {
    /// A meter with no sample.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The time from feeding an input to its packet, of every packet so
    /// far.
    #[must_use]
    pub fn latency(&self) -> LatencyHistogram {
        self.progress().latency
    }

    /// Everything the loop counted so far.
    #[must_use]
    pub fn progress(&self) -> EncodeProgress {
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn publish(&self, progress: &EncodeProgress) {
        // A fixed-size copy: a panicking reader leaves whole numbers.
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner) = *progress;
    }
}

/// Inputs timed at once; an input whose packet never comes is forgotten
/// once this many newer ones are waiting. Above the deepest encoder delay
/// here, so every packet is timed: rav1e's slowest preset holds 43
/// pictures before its first packet when it looks ahead as far as its
/// preset does (ADR-0245); 32 lost the samples of its slower presets.
pub const TIMED_INPUTS: usize = 64;

/// Run [`run_encode_loop`] on a new named thread.
pub fn spawn_encode_loop<S>(
    thread_name: impl Into<String>,
    session: S,
    input: Receiver<S::Input>,
    output: Sender<EncodedPacket>,
    cancel: CancellationToken,
) -> std::io::Result<JoinHandle<EncodeLoopReport>>
where
    S: EncodeSession + 'static,
{
    spawn_encode_loop_with(
        thread_name,
        session,
        input,
        output,
        cancel,
        EncodeLoopOptions::default(),
    )
}

/// Run [`run_encode_loop_with`] on a new named thread.
pub fn spawn_encode_loop_with<S>(
    thread_name: impl Into<String>,
    session: S,
    input: Receiver<S::Input>,
    output: Sender<EncodedPacket>,
    cancel: CancellationToken,
    options: EncodeLoopOptions,
) -> std::io::Result<JoinHandle<EncodeLoopReport>>
where
    S: EncodeSession + 'static,
{
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run_encode_loop_with(session, &input, &output, &cancel, options))
}

/// [`spawn_encode_loop_with`], publishing the encode latency to `meter`
/// as it goes.
pub fn spawn_encode_loop_metered<S>(
    thread_name: impl Into<String>,
    session: S,
    input: Receiver<S::Input>,
    output: Sender<EncodedPacket>,
    cancel: CancellationToken,
    options: EncodeLoopOptions,
    meter: Arc<EncodeMeter>,
) -> std::io::Result<JoinHandle<EncodeLoopReport>>
where
    S: EncodeSession + 'static,
{
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            run_encode_loop_inner(session, &input, &output, &cancel, options, Some(meter))
        })
}

/// Pull inputs until upstream closes, the consumer goes away, the token
/// is cancelled or the encoder fails, and report what happened.
pub fn run_encode_loop<S: EncodeSession>(
    session: S,
    input: &Receiver<S::Input>,
    output: &Sender<EncodedPacket>,
    cancel: &CancellationToken,
) -> EncodeLoopReport {
    run_encode_loop_with(session, input, output, cancel, EncodeLoopOptions::default())
}

/// [`run_encode_loop`], measuring inputs against `options`.
pub fn run_encode_loop_with<S: EncodeSession>(
    session: S,
    input: &Receiver<S::Input>,
    output: &Sender<EncodedPacket>,
    cancel: &CancellationToken,
    options: EncodeLoopOptions,
) -> EncodeLoopReport {
    run_encode_loop_inner(session, input, output, cancel, options, None)
}

/// Where a loop hands its packets.
pub(crate) trait PacketOutput {
    /// Hand over one packet, waiting while there is no room for it.
    ///
    /// # Errors
    ///
    /// Why the loop stops: nobody takes packets any more, or `cancel` came
    /// first.
    fn put(
        &mut self,
        packet: EncodedPacket,
        cancel: &CancellationToken,
    ) -> Result<(), EncodeLoopExit>;
}

impl PacketOutput for &Sender<EncodedPacket> {
    fn put(
        &mut self,
        packet: EncodedPacket,
        cancel: &CancellationToken,
    ) -> Result<(), EncodeLoopExit> {
        select! {
            send(*self, packet) -> sent => sent.map_err(|_| EncodeLoopExit::OutputClosed),
            recv(cancel.receiver()) -> _ => Err(EncodeLoopExit::Cancelled),
        }
    }
}

/// [`run_encode_loop`], handing the packets to `output` on this thread.
pub(crate) fn run_encode_loop_into<S: EncodeSession>(
    session: S,
    input: &Receiver<S::Input>,
    output: impl PacketOutput,
    cancel: &CancellationToken,
) -> EncodeLoopReport {
    let options = EncodeLoopOptions::default();
    run_encode_loop_inner(session, input, output, cancel, options, None)
}

fn run_encode_loop_inner<S: EncodeSession>(
    session: S,
    input: &Receiver<S::Input>,
    output: impl PacketOutput,
    cancel: &CancellationToken,
    options: EncodeLoopOptions,
    meter: Option<Arc<EncodeMeter>>,
) -> EncodeLoopReport {
    let mut run = Run {
        session,
        scratch: Vec::with_capacity(8),
        output,
        cancel,
        options,
        timed: VecDeque::with_capacity(TIMED_INPUTS),
        frames_encoded: 0,
        frames_skipped_busy: 0,
        frames_paused: 0,
        packets_forwarded: 0,
        feed_to_packet: LatencyHistogram::default(),
        frames_over_budget: 0,
        encoded: EncodeOutput::default(),
        fed_at: None,
        meter,
    };

    let exit = loop {
        select! {
            recv(input) -> message => {
                let Ok(frame) = message else {
                    break run.finish();
                };
                if let Err(exit) = run.encode(&frame) {
                    break exit;
                }
            }
            recv(cancel.receiver()) -> _ => break EncodeLoopExit::Cancelled,
        }
    };

    let report = EncodeLoopReport {
        frames_encoded: run.frames_encoded,
        frames_skipped_busy: run.frames_skipped_busy,
        frames_paused: run.frames_paused,
        packets_forwarded: run.packets_forwarded,
        feed_to_packet: run.feed_to_packet,
        frames_over_budget: run.frames_over_budget,
        output: run.encoded,
        exit,
    };
    if let EncodeLoopExit::Failed(error) = &report.exit {
        warn!(%error, frames = report.frames_encoded, "encode loop failed");
    } else {
        debug!(?report, "encode loop stopped");
    }
    report
}

struct Run<'a, S: EncodeSession, O: PacketOutput> {
    session: S,
    scratch: Vec<EncodedPacket>,
    output: O,
    cancel: &'a CancellationToken,
    options: EncodeLoopOptions,
    /// `(pts, start of feed)` of accepted inputs whose packet has not come.
    timed: VecDeque<(Timestamp, Instant)>,
    frames_encoded: u64,
    frames_skipped_busy: u64,
    frames_paused: u64,
    packets_forwarded: u64,
    feed_to_packet: LatencyHistogram,
    frames_over_budget: u64,
    encoded: EncodeOutput,
    /// When the last accepted input was fed; `None` after a pause.
    fed_at: Option<Instant>,
    /// Where the figures are published while the loop runs.
    meter: Option<Arc<EncodeMeter>>,
}

impl<S: EncodeSession, O: PacketOutput> Run<'_, S, O> {
    fn encode(&mut self, frame: &S::Input) -> Result<(), EncodeLoopExit> {
        if self.session.holds_back(frame) {
            self.frames_paused += 1;
            self.fed_at = None;
            return Ok(());
        }
        let started = Instant::now();
        let fed = match self.session.feed(frame) {
            Ok(()) => true,
            Err(EncoderError::EncoderBusy) => {
                // Free the encoder's output side, then retry once.
                self.drain_and_forward()?;
                match self.session.feed(frame) {
                    Ok(()) => true,
                    Err(EncoderError::EncoderBusy) => {
                        self.frames_skipped_busy += 1;
                        false
                    }
                    Err(error) => return Err(EncodeLoopExit::Failed(error)),
                }
            }
            Err(error) => return Err(EncodeLoopExit::Failed(error)),
        };
        if fed {
            self.frames_encoded += 1;
            let before = self.fed_at.replace(started);
            if let (Some(before), Some(picture)) = (before, self.options.frame_budget) {
                let interval = started.duration_since(before);
                self.encoded.pace.record(interval, picture);
            }
            if let Some(pts) = self.session.input_pts(frame) {
                if self.timed.len() == TIMED_INPUTS {
                    self.timed.pop_front();
                }
                self.timed.push_back((pts, started));
            }
        }
        let (drained, packets) = self.drain()?;
        // A drain that returns several pictures (a B-frame group) has a
        // budget for each of them.
        let pictures = u32::try_from(packets.max(1)).unwrap_or(u32::MAX);
        if fed
            && self.options.frame_budget.is_some_and(|budget| {
                drained.duration_since(started) > budget.saturating_mul(pictures)
            })
        {
            self.frames_over_budget += 1;
        }
        self.forward()
    }

    fn finish(&mut self) -> EncodeLoopExit {
        if let Err(error) = self.session.flush(&mut self.scratch) {
            return EncodeLoopExit::Failed(error);
        }
        self.time_packets(0, Instant::now());
        match self.forward() {
            Ok(()) => EncodeLoopExit::InputClosed,
            Err(exit) => exit,
        }
    }

    /// Drain the encoder into the scratch list; returns when it returned
    /// and how many packets it added.
    fn drain(&mut self) -> Result<(Instant, usize), EncodeLoopExit> {
        let before = self.scratch.len();
        self.session
            .drain(&mut self.scratch)
            .map_err(EncodeLoopExit::Failed)?;
        let drained = Instant::now();
        self.time_packets(before, drained);
        Ok((drained, self.scratch.len() - before))
    }

    /// Record the latency of every timed input whose packet is in the
    /// scratch list from `from` on, as of `at`.
    fn time_packets(&mut self, from: usize, at: Instant) {
        let mut timed = false;
        for packet in &self.scratch[from..] {
            let bytes = packet.data.len() as u64;
            self.encoded.bytes += bytes;
            if packet.is_keyframe {
                self.encoded.keyframes += 1;
                self.encoded.keyframe_bytes += bytes;
            }
            if let Some(position) = self.timed.iter().position(|(pts, _)| *pts == packet.pts) {
                if let Some((_, started)) = self.timed.remove(position) {
                    self.feed_to_packet.record(at.duration_since(started));
                    timed = true;
                }
            }
        }
        if let (true, Some(meter)) = (timed, &self.meter) {
            meter.publish(&EncodeProgress {
                latency: self.feed_to_packet,
                frames_encoded: self.frames_encoded,
                frames_skipped_busy: self.frames_skipped_busy,
                frames_over_budget: self.frames_over_budget,
                output: self.encoded,
            });
        }
    }

    fn drain_and_forward(&mut self) -> Result<(), EncodeLoopExit> {
        self.drain()?;
        self.forward()
    }

    /// Send every scratch packet, blocking while the consumer is full but
    /// waking up on cancellation.
    fn forward(&mut self) -> Result<(), EncodeLoopExit> {
        for packet in self.scratch.drain(..) {
            self.output.put(packet, self.cancel)?;
            self.packets_forwarded += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use bytes::Bytes;
    use crossbeam_channel::{bounded, unbounded};
    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::encoding::PacketFraming;

    /// Scripted session: inputs are frame indices; each accepted input
    /// yields one packet and flush yields one trailer packet.
    #[derive(Default)]
    struct ScriptedSession {
        pending: Vec<EncodedPacket>,
        /// Result of each successive `feed` call; `Ok` once exhausted.
        script: VecDeque<Result<(), EncoderError>>,
        /// How long each successive `drain` call takes; none once
        /// exhausted.
        drain_delays: VecDeque<Duration>,
        /// `drain` returns packets only once this many are queued, like an
        /// encoder holding pictures for B-frames; 0 returns them at once.
        group: usize,
        /// `drain` keeps the newest this many packets back, like an
        /// encoder that looks ahead; 0 keeps none.
        lookahead: usize,
    }

    fn packet(ticks: i64) -> EncodedPacket {
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::new(),
            pts: Timestamp::new(ticks, 60),
            dts: Timestamp::new(ticks, 60),
            is_keyframe: true,
        }
    }

    impl EncodeSession for ScriptedSession {
        type Input = i64;

        fn feed(&mut self, input: &i64) -> Result<(), EncoderError> {
            self.script.pop_front().unwrap_or(Ok(()))?;
            self.pending.push(packet(*input));
            Ok(())
        }

        fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            if let Some(delay) = self.drain_delays.pop_front() {
                std::thread::sleep(delay);
            }
            if self.pending.len() >= self.group {
                let ready = self.pending.len().saturating_sub(self.lookahead);
                out.extend(self.pending.drain(..ready));
            }
            Ok(())
        }

        fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            self.group = 0;
            self.lookahead = 0;
            self.drain(out)?;
            out.push(packet(-1));
            Ok(())
        }

        fn input_pts(&self, input: &i64) -> Option<Timestamp> {
            Some(packet(*input).pts)
        }
    }

    fn run_with_timeout(
        session: ScriptedSession,
        input: Receiver<i64>,
        output: Sender<EncodedPacket>,
        cancel: CancellationToken,
    ) -> Receiver<EncodeLoopReport> {
        let (done_tx, done_rx) = bounded(1);
        let handle = spawn_encode_loop("test-encode", session, input, output, cancel).unwrap();
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        done_rx
    }

    const TIMEOUT: Duration = Duration::from_secs(30);

    /// An encoder that holds 45 pictures, more than rav1e's slowest
    /// preset, still has each of them timed.
    #[test]
    fn the_last_durations_are_told_as_measured() {
        let mut recent = RecentLatencies::default();
        assert_eq!(recent.quantiles([500]), None);
        for micros in [4_123, 981, 33_456] {
            recent.push(micros);
        }
        let us = |micros| Duration::from_micros(micros);
        assert_eq!(
            recent.quantiles([0, 500, 950]),
            Some([us(981), us(4_123), us(33_456)])
        );
        // Past the room, the oldest go; merged ones come after.
        let mut newer = RecentLatencies::default();
        for micros in 1..=1_000 {
            newer.push(micros);
        }
        assert_eq!(newer.iter().next(), Some(489));
        assert_eq!(newer.quantiles([0, 1000]), Some([us(489), us(1_000)]));
        recent.extend(&newer);
        assert_eq!(recent.quantiles([0]), Some([us(489)]));
        assert_eq!(recent.iter().last(), Some(1_000));
    }

    #[test]
    fn every_input_is_timed_behind_a_deep_lookahead() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..100 {
            input_tx.send(index).unwrap();
        }
        drop(input_tx);
        let session = ScriptedSession {
            lookahead: 45,
            ..ScriptedSession::default()
        };
        const { assert!(45 < TIMED_INPUTS) };
        let report = run_with_timeout(session, input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
        assert_eq!(report.packets_forwarded, 101);
        assert_eq!(report.feed_to_packet.count(), 100);
        assert_eq!(output_rx.try_iter().count(), 101);
    }

    /// A metered loop publishes its latency while it runs, and at its
    /// stop the meter holds what its report holds.
    #[test]
    fn a_metered_loop_publishes_its_latency_as_it_runs() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        let meter = Arc::new(EncodeMeter::new());
        assert_eq!(meter.latency().count(), 0);
        let handle = spawn_encode_loop_metered(
            "test-encode",
            ScriptedSession::default(),
            input_rx,
            output_tx,
            token,
            EncodeLoopOptions::default(),
            Arc::clone(&meter),
        )
        .unwrap();
        for index in 0..10 {
            input_tx.send(index).unwrap();
        }
        // The loop runs on: its packets are timed before it stops.
        let started = Instant::now();
        while meter.latency().count() < 10 {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "never published"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(input_tx);
        let report = handle.join().unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
        assert_eq!(meter.latency(), report.feed_to_packet);
        assert_eq!(output_rx.try_iter().count(), 11);
    }

    #[test]
    fn forwards_every_packet_in_order_and_flushes_when_input_closes() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..5 {
            input_tx.send(index).unwrap();
        }
        drop(input_tx);

        let report = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
        assert_eq!(report.frames_encoded, 5);
        assert_eq!(report.packets_forwarded, 6);
        let ticks: Vec<i64> = output_rx.try_iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![0, 1, 2, 3, 4, -1]);
    }

    #[test]
    fn a_busy_encoder_is_drained_and_retried_once_before_skipping() {
        let session = ScriptedSession {
            script: VecDeque::from([
                Err(EncoderError::EncoderBusy),
                Ok(()),
                Err(EncoderError::EncoderBusy),
                Err(EncoderError::EncoderBusy),
            ]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        input_tx.send(10).unwrap();
        input_tx.send(11).unwrap();
        drop(input_tx);

        let report = run_with_timeout(session, input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert_eq!(report.frames_encoded, 1);
        assert_eq!(report.frames_skipped_busy, 1);
        let ticks: Vec<i64> = output_rx.try_iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![10, -1]);
    }

    #[test]
    fn an_encoder_failure_stops_the_loop_with_the_error() {
        let session = ScriptedSession {
            script: VecDeque::from([Ok(()), Err(EncoderError::DeviceLost)]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, _output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }

        let report = run_with_timeout(session, input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(
            report.exit,
            EncodeLoopExit::Failed(EncoderError::DeviceLost)
        ));
        assert_eq!(report.frames_encoded, 1);
        assert_eq!(report.packets_forwarded, 1);
    }

    #[test]
    fn cancellation_wakes_a_loop_blocked_on_a_full_consumer() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = bounded(1);
        let (canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }
        let done = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token);

        // The consumer never reads: the loop forwards one packet, then
        // blocks on the second until it is cancelled. Wait for the first
        // packet, so a busy machine cannot cancel before the loop ran.
        let deadline = std::time::Instant::now() + TIMEOUT;
        while output_rx.is_empty() {
            assert!(std::time::Instant::now() < deadline, "no packet forwarded");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(done.recv_timeout(Duration::from_millis(100)).is_err());
        canceller.cancel();
        let report = done.recv_timeout(TIMEOUT).unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::Cancelled));
        assert_eq!(report.packets_forwarded, 1);
    }

    #[test]
    fn a_vanished_consumer_stops_the_loop() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = bounded(1);
        let (_canceller, token) = cancellation_pair();
        drop(output_rx);
        input_tx.send(0).unwrap();

        let report = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::OutputClosed));
        assert_eq!(report.packets_forwarded, 0);
    }

    #[test]
    fn each_input_is_timed_to_its_packet_and_slow_ones_counted_over_budget() {
        let session = ScriptedSession {
            drain_delays: VecDeque::from([
                Duration::ZERO,
                Duration::from_millis(400),
                Duration::ZERO,
            ]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }
        drop(input_tx);

        let report = run_encode_loop_with(
            session,
            &input_rx,
            &output_tx,
            &token,
            EncodeLoopOptions {
                // Wide margins: a loaded machine can run a thread
                // late by tens of milliseconds.
                frame_budget: Some(Duration::from_millis(200)),
            },
        );
        assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
        assert_eq!(report.packets_forwarded, 4);
        assert_eq!(output_rx.try_iter().count(), 4);
        // Three inputs timed; the flush trailer belongs to none of them.
        let latency = report.feed_to_packet;
        assert_eq!(latency.count(), 3);
        assert!(latency.max().unwrap() >= Duration::from_millis(400));
        assert!(latency.quantile(500).unwrap() < Duration::from_millis(200));
        assert_eq!(report.frames_over_budget, 1);
    }

    #[test]
    fn a_drain_returning_several_pictures_has_a_budget_for_each() {
        // Three pictures come out of one 900 ms drain, as after a B-frame
        // group: 900 ms for three pictures is within a 600 ms budget each.
        // The margin, 900 ms, is wide because shared CI runners let a
        // sleep or a thread run hundreds of milliseconds late.
        let session = ScriptedSession {
            drain_delays: VecDeque::from([
                Duration::ZERO,
                Duration::ZERO,
                Duration::from_millis(900),
            ]),
            group: 3,
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }
        drop(input_tx);

        let options = EncodeLoopOptions {
            frame_budget: Some(Duration::from_millis(600)),
        };
        let report = run_encode_loop_with(session, &input_rx, &output_tx, &token, options);
        assert_eq!(report.frames_over_budget, 0);
        assert_eq!(report.feed_to_packet.count(), 3);
        assert!(report.feed_to_packet.quantile(0).unwrap() >= Duration::from_millis(900));
        let ticks: Vec<i64> = output_rx.try_iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![0, 1, 2, -1]);

        // The same drain returning one picture is over its budget.
        let session = ScriptedSession {
            drain_delays: VecDeque::from([Duration::from_millis(900)]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, _output_rx) = unbounded();
        input_tx.send(0).unwrap();
        drop(input_tx);
        let report = run_encode_loop_with(session, &input_rx, &output_tx, &token, options);
        assert_eq!(report.frames_over_budget, 1);
    }

    #[test]
    fn without_a_budget_no_input_is_over_it() {
        let session = ScriptedSession {
            drain_delays: VecDeque::from([Duration::from_millis(5)]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, _output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        input_tx.send(0).unwrap();
        drop(input_tx);
        let report = run_encode_loop(session, &input_rx, &output_tx, &token);
        assert_eq!(report.frames_over_budget, 0);
        assert_eq!(report.feed_to_packet.count(), 1);
    }

    #[test]
    fn the_histogram_reports_bucket_bounds_capped_by_the_largest_sample() {
        let mut histogram = LatencyHistogram::default();
        assert_eq!(histogram.quantile(500), None);
        assert_eq!(histogram.mean(), None);
        histogram.record(Duration::from_micros(100));
        for _ in 0..8 {
            histogram.record(Duration::from_micros(1_500));
        }
        histogram.record(Duration::from_millis(30));
        assert_eq!(histogram.count(), 10);
        // 100 µs falls in the first bucket (up to 250 µs).
        assert_eq!(histogram.quantile(100), Some(Duration::from_micros(250)));
        // 1.5 ms falls in the bucket up to 2 ms.
        assert_eq!(histogram.quantile(500), Some(Duration::from_millis(2)));
        assert_eq!(histogram.quantile(900), Some(Duration::from_millis(2)));
        // The bucket up to 33 ms, capped at the largest sample.
        assert_eq!(histogram.quantile(990), Some(Duration::from_millis(30)));
        assert_eq!(histogram.max(), Some(Duration::from_millis(30)));
        assert_eq!(histogram.mean(), Some(Duration::from_micros(4_210)));
        // Past the last bound: the largest sample.
        histogram.record(Duration::from_secs(2));
        assert_eq!(histogram.quantile(1000), Some(Duration::from_secs(2)));
        // The buckets and the sum, for merging.
        let buckets = histogram.bucket_counts();
        assert_eq!(buckets[0], 1);
        assert_eq!(buckets[3], 8);
        assert_eq!(buckets[LATENCY_BUCKETS_MICROS.len()], 1);
        assert_eq!(buckets.iter().sum::<u64>(), histogram.count());
        assert_eq!(histogram.sum(), Duration::from_micros(2_042_100));
    }
}
