//! Splitting a recording into consecutive files (TASK.md 8.1f).
//!
//! Once the file being written reaches a size or a duration limit, the
//! recording moves on to a new file at the next video keyframe: that
//! keyframe and every video packet after it go to the new file, every one
//! before it stays in the old one. Each file is a whole container of its
//! own (init segment, fragments, finish), opened through the muxing port
//! with the recording's tracks, so it plays on its own.
//!
//! Audio goes by its presentation time against the keyframe's (`K`): a
//! packet presented before `K` belongs to the old file, any other to the
//! new one, so no packet is written twice or lost. Packets of different
//! tracks reach the mux thread in any order, so:
//!
//! - audio that might belong to the next file is held until the video
//!   catches up with it or the split keyframe comes, then routed: with a
//!   size limit, any audio presented after the newest video; with a
//!   duration limit, audio presented at or after the file's start plus
//!   the limit. Held audio is bounded by [`MAX_HELD_AUDIO`];
//! - after a split, the old file stays open until every audio track has
//!   delivered a packet presented at or after `K` (or closed), so audio
//!   that comes late still lands in it.
//!
//! Every file has its own journal and its own syncs (ADR-0013, ADR-0051):
//! the journal comes with the file's output from [`NextRecordingFile`].
//!
//! The limits are measured on the recording's timeline: pauses are cut
//! out before the encoder (TASK.md 8.1b), so a duration limit counts the
//! time recorded, and a pause never starts a new file by itself. For a
//! duration limit the encoder is asked for a keyframe at the first frame
//! at or after the limit, so a file lasts the limit to the frame; for a
//! size limit it is asked as soon as the limit is reached, and the file
//! ends at the keyframe that follows, a few frames over the limit.
//!
//! Files after the first start mid-stream: their audio tracks declare no
//! encoder priming, since the priming was at the start of the stream, and
//! their timing starts at their first keyframe.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::Bytes;
use crossbeam_channel::{Receiver, Select};
use openrecord_media_core::{FrameStorage, Timestamp, VideoFrame};
use tracing::{debug, info, warn};

use super::{RecordingOutput, RecordingReport};
use crate::cancellation::CancellationToken;
use crate::ports::encoding::{EncodedPacket, EncoderError, VideoEncoder, VideoEncoderConfig};
use crate::ports::muxing::{
    AudioTrackConfig, Container, ContainerWriter, MuxError, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use crate::services::mux_loop::timestamp_guard::TimestampGuard;
use crate::services::mux_loop::{
    Durability, DurabilityStats, Durable, MuxLoopExit, MuxLoopReport, SyncPolicy,
};

/// Most audio packets held while a split is awaited. Beyond it (an
/// encoder that ignores keyframe requests and has a very long GOP), the
/// held audio is written into the current file and nothing more is held
/// until the next split: the files then overlap a little in audio, and
/// still no packet is lost or written twice.
pub const MAX_HELD_AUDIO: usize = 4_096;

/// The track of the video in every recording.
const VIDEO: TrackIndex = 0;

const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// Where the next file of a split recording goes: the naming of the
/// files is up to the implementation.
pub trait NextRecordingFile: Send {
    /// The output for file `number` of the recording: 2 for the file that
    /// follows the first, then 3, and so on. Called on the mux thread when
    /// a split is due, numbers in order.
    ///
    /// The same number is asked again at the next keyframe when the
    /// previous attempt failed: when this returned an error, or when the
    /// muxer could not start a container in the output returned, which
    /// is then dropped (whatever it already created, such as an empty
    /// file, stays). Meanwhile the recording goes on in the current file.
    ///
    /// # Errors
    ///
    /// When the file cannot be made.
    fn open(&mut self, number: u32) -> io::Result<RecordingOutput>;
}

impl<F> NextRecordingFile for F
where
    F: FnMut(u32) -> io::Result<RecordingOutput> + Send,
{
    fn open(&mut self, number: u32) -> io::Result<RecordingOutput> {
        self(number)
    }
}

/// When a recording moves on to its next file. Either limit, or both;
/// the first one reached starts the next file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SplitLimits {
    /// Bytes of encoded audio and video a file holds before the next one
    /// starts (container overhead not counted).
    pub max_bytes: Option<u64>,
    /// Time recorded into a file, pauses excluded, before the next one
    /// starts.
    pub max_duration: Option<Duration>,
}

impl SplitLimits {
    /// Check that a limit is set and that none is zero.
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.max_bytes.is_none() && self.max_duration.is_none() {
            return Err("splitting needs a size or a duration limit".into());
        }
        if self.max_bytes == Some(0) {
            return Err("the size limit of a file must be above zero".into());
        }
        if self.max_duration == Some(Duration::ZERO) {
            return Err("the duration limit of a file must be above zero".into());
        }
        Ok(())
    }
}

/// How a recording is split into files.
pub struct SplitPlan {
    /// When to move on to the next file.
    pub limits: SplitLimits,
    /// Where each file after the first goes.
    pub next: Box<dyn NextRecordingFile>,
    /// Opens the container of every file, the first one included.
    pub muxing: Arc<dyn MuxingPort>,
}

impl std::fmt::Debug for SplitPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitPlan")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// One file of a split recording, once it was closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedFile {
    /// 1 for the first file, then 2, and so on.
    pub number: u32,
    /// Presentation time of its first video packet on the recording's
    /// timeline (pauses cut out); `None` when it got no video.
    pub start: Option<Timestamp>,
    /// Where the next file starts; `None` for the last file.
    pub end: Option<Timestamp>,
    /// Video packets written into it.
    pub video_packets: u64,
    /// Audio packets written into it, every track together.
    pub audio_packets: u64,
    /// Bytes of encoded audio and video written into it.
    pub payload_bytes: u64,
    /// What the container reported when finished; `None` when finishing
    /// failed or the recording was cancelled before.
    pub summary: Option<MuxSummary>,
}

/// The files of a split recording so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SplitLog {
    /// The files closed so far, in order.
    pub files: Vec<RecordedFile>,
    /// Times [`NextRecordingFile::open`] or the muxer failed to open the
    /// next file.
    pub open_failures: u32,
}

/// What a split recording did.
#[derive(Debug)]
pub struct SplitRecordingReport {
    /// The recording as a whole; its mux report adds up every file.
    pub report: RecordingReport,
    /// Every file closed, in order.
    pub files: Vec<RecordedFile>,
    /// Times the next file could not be opened.
    pub open_failures: u32,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/// `a` is presented before `b`, exactly, whatever their time bases.
fn before(a: Timestamp, b: Timestamp) -> bool {
    i128::from(a.ticks) * i128::from(b.time_base_hz)
        < i128::from(b.ticks) * i128::from(a.time_base_hz)
}

/// At least `limit` lies between `start` and `at`, exactly.
fn reaches(start: Timestamp, at: Timestamp, limit: Duration) -> bool {
    let (start_hz, at_hz) = (
        i128::from(start.time_base_hz.max(1)),
        i128::from(at.time_base_hz.max(1)),
    );
    let elapsed =
        (i128::from(at.ticks) * start_hz - i128::from(start.ticks) * at_hz) * NANOS_PER_SECOND;
    let limit = i128::try_from(limit.as_nanos()).unwrap_or(i128::MAX / 4);
    elapsed >= limit.saturating_mul(start_hz * at_hz)
}

/// Nanoseconds of `at`, rounded down.
fn floor_nanos(at: Timestamp) -> i128 {
    (i128::from(at.ticks) * NANOS_PER_SECOND).div_euclid(i128::from(at.time_base_hz.max(1)))
}

// ---------------------------------------------------------------------------
// Keyframes on demand
// ---------------------------------------------------------------------------

/// What the mux thread tells the encoder of a split recording.
#[derive(Debug, Default)]
pub(crate) struct KeyframeSignal {
    /// A size limit was reached: the next frame should be a keyframe.
    wanted: Arc<AtomicBool>,
    /// A new file started at this time: the duration limit counts from it.
    started: Mutex<Option<Timestamp>>,
    /// The mux thread asks for a keyframe too once the video reaches the
    /// duration limit: no encoder wrapper sees the frames (the program
    /// pipeline's encoder is shared, ADR-0176).
    at_duration: bool,
}

impl KeyframeSignal {
    /// A signal that raises `flag`, the keyframe request an encoder
    /// shared with other outputs reads, for a size limit and once the
    /// video reaches the duration limit.
    pub(crate) fn sharing(flag: Arc<AtomicBool>) -> Self {
        Self {
            wanted: flag,
            started: Mutex::new(None),
            at_duration: true,
        }
    }

    fn want(&self) {
        self.wanted.store(true, Ordering::SeqCst);
    }

    fn started(&self, at: Timestamp) {
        *lock(&self.started) = Some(at);
    }
}

/// The recording's encoder, asked for a keyframe where a file starts: at
/// the first frame at or after the duration limit, and right after the
/// mux thread saw the size limit reached.
#[derive(Debug)]
pub(super) struct SplitKeyframes {
    inner: Box<dyn VideoEncoder + Send>,
    signal: Arc<KeyframeSignal>,
    max_duration: Option<Duration>,
    /// Where the file the encoder is filling started.
    file_start: Option<Timestamp>,
}

impl SplitKeyframes {
    pub(super) fn new(
        inner: Box<dyn VideoEncoder + Send>,
        signal: Arc<KeyframeSignal>,
        max_duration: Option<Duration>,
    ) -> Self {
        Self {
            inner,
            signal,
            max_duration,
            file_start: None,
        }
    }
}

impl VideoEncoder for SplitKeyframes {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let pts = frame.pts();
        if let Some(started) = lock(&self.signal.started).take() {
            self.file_start = Some(started);
        }
        let mut keyframe = self.signal.wanted.swap(false, Ordering::SeqCst);
        if let Some(limit) = self.max_duration {
            match self.file_start {
                None => self.file_start = Some(pts),
                Some(start) if reaches(start, pts, limit) => {
                    keyframe = true;
                    self.file_start = Some(pts);
                }
                Some(_) => {}
            }
        }
        if keyframe {
            self.inner.request_keyframe();
        }
        self.inner.feed(frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.flush(out)
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    fn input_storage(&self) -> FrameStorage {
        self.inner.input_storage()
    }
}

// ---------------------------------------------------------------------------
// The files
// ---------------------------------------------------------------------------

/// One open file.
#[derive(Debug)]
struct Segment {
    number: u32,
    writer: Box<dyn ContainerWriter>,
    durable: Durable,
    start: Option<Timestamp>,
    end: Option<Timestamp>,
    video_packets: u64,
    audio_packets: u64,
    payload_bytes: u64,
}

impl Segment {
    fn new(number: u32, writer: Box<dyn ContainerWriter>, durability: Durability) -> Self {
        let durable = Durable::new(durability, &*writer);
        Self {
            number,
            writer,
            durable,
            start: None,
            end: None,
            video_packets: 0,
            audio_packets: 0,
            payload_bytes: 0,
        }
    }

    fn write(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.writer.write_packet(track, packet)?;
        if track == VIDEO {
            self.video_packets += 1;
            self.start.get_or_insert(packet.pts);
        } else {
            self.audio_packets += 1;
        }
        self.payload_bytes += packet.data.len() as u64;
        self.durable.advance(&mut *self.writer, false)
    }

    fn record(&self, summary: Option<MuxSummary>) -> RecordedFile {
        RecordedFile {
            number: self.number,
            start: self.start,
            end: self.end,
            video_packets: self.video_packets,
            audio_packets: self.audio_packets,
            payload_bytes: self.payload_bytes,
            summary,
        }
    }

    /// Finish the container, sync it and write its final journal record.
    fn finish(mut self) -> (RecordedFile, DurabilityStats, Result<MuxSummary, MuxError>) {
        let result = self.writer.finish().and_then(|summary| {
            self.durable
                .finish(&mut *self.writer, &summary)
                .map(|()| summary)
        });
        if let Some(error) = self.durable.close() {
            warn!(%error, file = self.number, "durability failed after the file was finished");
        }
        let file = self.record(result.as_ref().ok().copied());
        (file, self.durable.stats, result)
    }

    /// Best effort, after a cancel or a failure: keep complete fragments
    /// readable and journaled, without marking the file finalized.
    fn abandon(mut self) -> (RecordedFile, DurabilityStats) {
        let summary = self.writer.finish().ok();
        if summary.is_some() {
            if let Err(error) = self.durable.advance(&mut *self.writer, true) {
                warn!(%error, file = self.number, "could not checkpoint an abandoned file");
            }
        }
        if let Some(error) = self.durable.close() {
            warn!(%error, file = self.number, "durability failed after the file was abandoned");
        }
        (self.record(summary), self.durable.stats)
    }
}

/// What the mux thread knows of one audio track.
#[derive(Debug, Clone, Copy)]
struct AudioTrack {
    track: TrackIndex,
    /// The latest presentation time it delivered.
    newest: Option<Timestamp>,
    closed: bool,
}

impl AudioTrack {
    /// Nothing presented before `end` will come from this track.
    fn passed(&self, end: Timestamp) -> bool {
        self.closed || self.newest.is_some_and(|newest| !before(newest, end))
    }
}

/// The tracks of the files after the first: the same, with no audio
/// priming, since those files start mid-stream.
fn later_tracks(tracks: &[TrackConfig]) -> Vec<TrackConfig> {
    tracks
        .iter()
        .map(|track| match track {
            TrackConfig::Audio(audio) => TrackConfig::Audio(AudioTrackConfig {
                priming_samples: 0,
                ..audio.clone()
            }),
            video @ TrackConfig::Video(_) => video.clone(),
        })
        .collect()
}

/// Everything the split mux thread needs besides the packets.
pub(crate) struct SplitSetup {
    pub(crate) plan: SplitPlan,
    pub(crate) container: Container,
    pub(crate) tracks: Vec<TrackConfig>,
    pub(crate) policy: SyncPolicy,
    pub(crate) signal: Arc<KeyframeSignal>,
    pub(crate) log: Arc<Mutex<SplitLog>>,
}

impl std::fmt::Debug for SplitSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitSetup")
            .field("plan", &self.plan)
            .field("container", &self.container)
            .finish_non_exhaustive()
    }
}

/// Writes the packets of a recording into consecutive files.
pub(crate) struct SplitMux {
    limits: SplitLimits,
    next: Box<dyn NextRecordingFile>,
    muxing: Arc<dyn MuxingPort>,
    container: Container,
    /// The tracks of every file after the first.
    tracks: Vec<TrackConfig>,
    policy: SyncPolicy,
    signal: Arc<KeyframeSignal>,
    log: Arc<Mutex<SplitLog>>,
    /// Open files, oldest first. The last is the one being written; the
    /// others wait for audio presented before their end.
    open: VecDeque<Segment>,
    audio: Vec<AudioTrack>,
    /// Audio that may belong to the next file, in the order it came.
    held: VecDeque<(TrackIndex, EncodedPacket)>,
    /// Holding stopped until the next split: [`MAX_HELD_AUDIO`] was
    /// reached.
    overflowed: bool,
    /// The size limit was reached when the video had come this far: the
    /// next keyframe, presented after it, starts the next file.
    size_reached_at: Option<Timestamp>,
    /// The latest presentation time of the video.
    video_newest: Option<Timestamp>,
    /// A keyframe was asked for because the current file reached the
    /// duration limit ([`KeyframeSignal::sharing`]).
    duration_asked: bool,
    /// The number of the next file.
    next_number: u32,
    packets_written: u64,
    stats: DurabilityStats,
    finished: MuxSummary,
}

impl std::fmt::Debug for SplitMux {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitMux")
            .field("limits", &self.limits)
            .field("open", &self.open.len())
            .field("held", &self.held.len())
            .field("next_number", &self.next_number)
            .finish_non_exhaustive()
    }
}

fn add_summary(total: &mut MuxSummary, summary: &MuxSummary) {
    total.bytes_written += summary.bytes_written;
    total.fragments += summary.fragments;
    total.samples += summary.samples;
    total.duration += summary.duration;
}

fn add_stats(total: &mut DurabilityStats, stats: &DurabilityStats) {
    total.checkpoints += stats.checkpoints;
    total.checkpoints_coalesced += stats.checkpoints_coalesced;
    total.syncs += stats.syncs;
    total.sync_total += stats.sync_total;
    total.sync_max = total.sync_max.max(stats.sync_max);
    total.journal_records += stats.journal_records;
    total.journal_total += stats.journal_total;
    total.journal_max = total.journal_max.max(stats.journal_max);
    total.asynchronous |= stats.asynchronous;
}

impl SplitMux {
    /// Write into `first`, the first file, made durable with `durability`.
    pub(super) fn new(
        setup: SplitSetup,
        first: Box<dyn ContainerWriter>,
        durability: Durability,
    ) -> Self {
        let SplitSetup {
            plan,
            container,
            tracks,
            policy,
            signal,
            log,
        } = setup;
        let audio = tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| matches!(track, TrackConfig::Audio(_)))
            .map(|(track, _)| AudioTrack {
                track,
                newest: None,
                closed: false,
            })
            .collect();
        Self {
            limits: plan.limits,
            next: plan.next,
            muxing: plan.muxing,
            container,
            tracks: later_tracks(&tracks),
            policy,
            signal,
            log,
            open: VecDeque::from([Segment::new(1, first, durability)]),
            audio,
            held: VecDeque::new(),
            overflowed: false,
            size_reached_at: None,
            video_newest: None,
            duration_asked: false,
            next_number: 2,
            packets_written: 0,
            stats: DurabilityStats::default(),
            finished: MuxSummary::default(),
        }
    }

    fn current(&mut self) -> &mut Segment {
        self.open
            .back_mut()
            .expect("a split recording always has a file open")
    }

    /// Write one packet of `track`.
    pub(super) fn write(
        &mut self,
        track: TrackIndex,
        packet: EncodedPacket,
    ) -> Result<(), MuxError> {
        if track == VIDEO {
            self.write_video(&packet)?;
        } else {
            self.write_audio(track, packet)?;
        }
        self.close_passed()
    }

    fn write_video(&mut self, packet: &EncodedPacket) -> Result<(), MuxError> {
        if packet.is_keyframe && self.split_due(packet.pts) {
            self.split(packet)?;
        } else {
            self.current().write(VIDEO, packet)?;
            self.ask_at_duration(packet.pts);
        }
        self.packets_written += 1;
        if self
            .video_newest
            .is_none_or(|newest| before(newest, packet.pts))
        {
            self.video_newest = Some(packet.pts);
        }
        self.check_size();
        // The video moved on: held audio behind it stays in this file.
        self.release_held()
    }

    /// Route the held audio again, keeping what may still move on.
    fn release_held(&mut self) -> Result<(), MuxError> {
        if self.held.is_empty() {
            return Ok(());
        }
        let held = std::mem::take(&mut self.held);
        for (track, packet) in held {
            self.route_audio(track, packet)?;
        }
        Ok(())
    }

    /// Whether a keyframe presented at `pts` starts the next file.
    fn split_due(&self, pts: Timestamp) -> bool {
        let Some(current) = self.open.back() else {
            return false;
        };
        let Some(start) = current.start else {
            return false;
        };
        self.size_reached_at.is_some_and(|at| before(at, pts))
            || self
                .limits
                .max_duration
                .is_some_and(|limit| reaches(start, pts, limit))
    }

    /// With a shared encoder, ask it for a keyframe once a frame reaches
    /// the duration limit: the file ends at the keyframe that follows.
    fn ask_at_duration(&mut self, pts: Timestamp) {
        if !self.signal.at_duration || self.duration_asked {
            return;
        }
        let (Some(limit), Some(start)) = (
            self.limits.max_duration,
            self.open.back().and_then(|file| file.start),
        ) else {
            return;
        };
        if reaches(start, pts, limit) {
            self.duration_asked = true;
            self.signal.want();
        }
    }

    fn check_size(&mut self) {
        if self.size_reached_at.is_some() {
            return;
        }
        let Some(limit) = self.limits.max_bytes else {
            return;
        };
        if self
            .open
            .back()
            .is_some_and(|file| file.payload_bytes >= limit)
        {
            self.size_reached_at = self.video_newest;
            self.signal.want();
        }
    }

    /// Where held audio starts: at or after the earliest time the next
    /// file can start, and never behind the newest video (a later
    /// keyframe is presented after it); `None` when nothing is held. With
    /// a size limit, the next keyframe can start a file once the limit is
    /// reached, so audio ahead of the video is held.
    fn hold_from(&self) -> Option<i128> {
        if self.overflowed {
            return None;
        }
        let start = self.open.back()?.start?;
        let newest = self.video_newest.map(floor_nanos);
        let by_duration = self.limits.max_duration.map(|limit| {
            floor_nanos(start) + i128::try_from(limit.as_nanos()).unwrap_or(i128::MAX / 4)
        });
        let by_size = self.limits.max_bytes.and(newest);
        let earliest = match (by_duration, by_size) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => return None,
        };
        Some(newest.map_or(earliest, |newest| earliest.max(newest)))
    }

    fn write_audio(&mut self, track: TrackIndex, packet: EncodedPacket) -> Result<(), MuxError> {
        let pts = packet.pts;
        if let Some(audio) = self.audio.iter_mut().find(|audio| audio.track == track) {
            if audio.newest.is_none_or(|newest| before(newest, pts)) {
                audio.newest = Some(pts);
            }
        }
        self.route_audio(track, packet)
    }

    /// Write audio into the open file whose span holds it, or hold it.
    fn route_audio(&mut self, track: TrackIndex, packet: EncodedPacket) -> Result<(), MuxError> {
        let pts = packet.pts;
        let index = self
            .open
            .iter()
            .position(|file| file.end.is_none_or(|end| before(pts, end)))
            .unwrap_or(self.open.len() - 1);
        if index + 1 == self.open.len() {
            let held_already = self.held.iter().any(|(held, _)| *held == track);
            let may_move_on = self
                .hold_from()
                .is_some_and(|from| floor_nanos(pts) >= from);
            if held_already || may_move_on {
                self.held.push_back((track, packet));
                if self.held.len() > MAX_HELD_AUDIO {
                    warn!(
                        held = self.held.len(),
                        "no keyframe came to start the next file; writing the held audio"
                    );
                    self.overflowed = true;
                    self.write_held_into_current()?;
                }
                return Ok(());
            }
        }
        self.open[index].write(track, &packet)?;
        self.packets_written += 1;
        Ok(())
    }

    fn write_held_into_current(&mut self) -> Result<(), MuxError> {
        while let Some((track, packet)) = self.held.pop_front() {
            self.current().write(track, &packet)?;
            self.packets_written += 1;
        }
        Ok(())
    }

    /// Open the next file at `keyframe`. When it cannot be opened, or
    /// its container refuses the keyframe, the keyframe goes on in the
    /// current file and the next keyframe tries again.
    fn split(&mut self, keyframe: &EncodedPacket) -> Result<(), MuxError> {
        let at = keyframe.pts;
        let number = self.next_number;
        match self.open_next(number, keyframe) {
            Ok(file) => {
                self.next_number += 1;
                self.current().end = Some(at);
                self.open.push_back(file);
                self.size_reached_at = None;
                self.duration_asked = false;
                self.overflowed = false;
                self.signal.started(at);
                info!(file = number, "the recording goes on in the next file");
            }
            Err(error) => {
                // No path in the message: the error is the muxer's or the
                // naming's, described by its kind.
                warn!(
                    file = number,
                    kind = ?error_kind(&error),
                    "could not open the next file; the recording goes on in the current one"
                );
                lock(&self.log).open_failures += 1;
                self.current().write(VIDEO, keyframe)?;
            }
        }
        Ok(())
    }

    /// Open file `number` and start it with `keyframe`.
    fn open_next(&mut self, number: u32, keyframe: &EncodedPacket) -> Result<Segment, MuxError> {
        let output = self.next.open(number)?;
        let writer = self
            .muxing
            .open(self.container, self.tracks.clone(), output.sink)?;
        let durability = Durability {
            policy: self.policy,
            journal: output.journal,
        };
        let mut file = Segment::new(number, writer, durability);
        // The keyframe first: the container's timing starts with it.
        if let Err(error) = file.write(VIDEO, keyframe) {
            let (_, stats) = file.abandon();
            add_stats(&mut self.stats, &stats);
            return Err(error);
        }
        Ok(file)
    }

    /// Finish the older files that no audio can still reach.
    fn close_passed(&mut self) -> Result<(), MuxError> {
        while self.open.len() > 1 {
            let end = self.open[0].end.expect("an older file has an end");
            if !self.audio.iter().all(|audio| audio.passed(end)) {
                break;
            }
            let file = self.open.pop_front().expect("checked above");
            self.finish_file(file)?;
        }
        Ok(())
    }

    fn finish_file(&mut self, file: Segment) -> Result<(), MuxError> {
        let number = file.number;
        let (record, stats, result) = file.finish();
        add_stats(&mut self.stats, &stats);
        lock(&self.log).files.push(record);
        let summary = result?;
        add_summary(&mut self.finished, &summary);
        debug!(file = number, ?summary, "file finished");
        Ok(())
    }

    /// The packet stream of `track` closed.
    pub(super) fn close_track(&mut self, track: TrackIndex) -> Result<(), MuxError> {
        if let Some(audio) = self.audio.iter_mut().find(|audio| audio.track == track) {
            audio.closed = true;
        }
        self.close_passed()
    }

    /// Every stream closed: write what is held into the last file and
    /// finish every file, oldest first.
    pub(super) fn finish(mut self) -> MuxLoopReport {
        let exit = match self.write_held_into_current() {
            Ok(()) => {
                let mut failure = None;
                while let Some(file) = self.open.pop_front() {
                    if let Err(error) = self.finish_file(file) {
                        failure.get_or_insert(error);
                    }
                }
                match failure {
                    None => MuxLoopExit::Finished(self.finished),
                    Some(error) => MuxLoopExit::Failed(error),
                }
            }
            Err(error) => {
                self.abandon_all();
                MuxLoopExit::Failed(error)
            }
        };
        self.report(exit)
    }

    /// Stopped early: keep what every open file holds readable.
    pub(super) fn cancel(mut self) -> MuxLoopReport {
        if let Err(error) = self.write_held_into_current() {
            warn!(%error, "could not write the held audio of a cancelled recording");
        }
        let finished = self.abandon_all();
        self.report(MuxLoopExit::Cancelled(finished))
    }

    /// A write failed: keep what every open file holds readable.
    pub(super) fn fail(mut self, error: MuxError) -> MuxLoopReport {
        self.abandon_all();
        self.report(MuxLoopExit::Failed(error))
    }

    /// Finish every open file on a best effort basis; the summary of all
    /// files when each one could be finished.
    fn abandon_all(&mut self) -> Option<MuxSummary> {
        let mut all = true;
        while let Some(file) = self.open.pop_front() {
            let (record, stats) = file.abandon();
            add_stats(&mut self.stats, &stats);
            match &record.summary {
                Some(summary) => add_summary(&mut self.finished, summary),
                None => all = false,
            }
            lock(&self.log).files.push(record);
        }
        all.then_some(self.finished)
    }

    fn report(self, exit: MuxLoopExit) -> MuxLoopReport {
        let files = lock(&self.log).files.len();
        match &exit {
            MuxLoopExit::Failed(error) => {
                warn!(%error, packets = self.packets_written, files, "split mux loop failed");
            }
            other => debug!(
                ?other,
                packets = self.packets_written,
                files,
                "split mux loop stopped"
            ),
        }
        MuxLoopReport {
            packets_written: self.packets_written,
            durability: self.stats,
            exit,
        }
    }
}

/// The kind of an I/O error behind `error`, for a message without paths.
fn error_kind(error: &MuxError) -> Option<io::ErrorKind> {
    match error {
        MuxError::Io(error) => Some(error.kind()),
        _ => None,
    }
}

/// Write the packets of every `(track, stream)` pair through `mux` until
/// every stream has closed, then finish every file. Packets pass `guard`
/// first (ADR-0100), as in the other mux loops.
pub(crate) fn run_split_mux_loop(
    mut mux: SplitMux,
    mut inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    cancel: &CancellationToken,
    guard: &mut TimestampGuard,
) -> MuxLoopReport {
    let report = loop {
        if inputs.is_empty() {
            break mux.finish();
        }
        let mut select = Select::new();
        for (_, packets) in &inputs {
            select.recv(packets);
        }
        let cancelled = select.recv(cancel.receiver());
        let operation = select.select();
        let index = operation.index();
        if index == cancelled {
            let _ = operation.recv(cancel.receiver());
            break mux.cancel();
        }
        let track = inputs[index].0;
        let written = if let Ok(packet) = operation.recv(&inputs[index].1) {
            if !guard.check(track, &packet).writes() {
                continue;
            }
            mux.write(track, packet)
        } else {
            debug!(track, "track stream closed");
            inputs.remove(index);
            guard.close(track);
            mux.close_track(track)
        };
        if let Err(error) = written {
            break mux.fail(error);
        }
    };
    guard.finish();
    report
}

/// Run [`run_split_mux_loop`] with `guard` on a new named thread, writing
/// first into `first`.
pub(crate) fn spawn_split_mux_loop(
    thread_name: impl Into<String>,
    setup: SplitSetup,
    first: Box<dyn ContainerWriter>,
    durability: Durability,
    inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    cancel: CancellationToken,
    mut guard: TimestampGuard,
) -> io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            let mux = SplitMux::new(setup, first, durability);
            run_split_mux_loop(mux, inputs, &cancel, &mut guard)
        })
}

mod parts;
mod writer;

pub use parts::PartFiles;
pub use writer::SplitWriter;

#[cfg(test)]
mod tests;
