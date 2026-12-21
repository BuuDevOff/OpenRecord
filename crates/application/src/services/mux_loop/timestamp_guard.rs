//! Timestamp guard in front of a container writer (TASK.md 7.6,
//! ADR-0100).
//!
//! The writers refuse a decode time that does not follow the last one of
//! its track with [`MuxError::InvalidPacket`](crate::ports::muxing::MuxError),
//! and a mux loop stops on the first refused packet: one bad timestamp
//! from an encoder ended the whole recording. The guard looks at every
//! packet before it reaches the writer and gives a [`Verdict`]:
//!
//! - **Rejected** (not written, counted, logged): a decode time that does
//!   not strictly increase on its track, a presentation time before the
//!   decode time, or a timestamp that cannot be read (a zero time base, a
//!   value out of range). After a rejected video packet the following
//!   video packets reference a picture the file does not hold, so they are
//!   rejected too until the next keyframe; an audio packet stands alone.
//! - **Reported** (written, counted, logged): a forward jump of a track's
//!   decode time beyond [`TimestampBounds::max_gap`], and audio and video
//!   decode times more than [`TimestampBounds::max_drift`] apart. A jump
//!   moves the track's reference forward, so the packets after it are
//!   judged against it and are not rejected in a cascade.
//!
//! Times are compared in nanoseconds, so tracks with different time bases
//! compare exactly enough (one tick of 48 kHz or 90 kHz is microseconds).
//! The guard knows a track's kind by its packets: a packet with a video
//! codec is video, one without is audio.
//!
//! Drift is measured on arrival, between the newest decode time of each
//! open audio track and that of the video track, once both have started.
//! Encoders and bounded queues deliver tracks with some skew (a video
//! encoder's lookahead, up to a queue's capacity of packets per track),
//! which is why the default bound is several seconds: it catches clocks
//! that have come apart, not lip sync.
//!
//! Reasons come from a fixed enum with a fixed text; nothing from a
//! packet's payload is logged. Each reason is logged the first time it
//! happens on a track, and the totals once at the end.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_media_core::Timestamp;
use tracing::warn;

use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::TrackIndex;

/// How far timestamps may move before the guard reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimestampBounds {
    /// Largest forward step of one track's decode time that is not
    /// reported as a gap.
    pub max_gap: Duration,
    /// Largest distance between the video's and an audio track's newest
    /// decode times that is not reported as drift.
    pub max_drift: Duration,
}

impl TimestampBounds {
    /// Default [`max_gap`](Self::max_gap): the canvas drops frames under
    /// load, so a few missing frames are normal, two seconds of them are
    /// not.
    pub const DEFAULT_MAX_GAP: Duration = Duration::from_secs(2);
    /// Default [`max_drift`](Self::max_drift); see the module
    /// documentation.
    pub const DEFAULT_MAX_DRIFT: Duration = Duration::from_secs(5);
}

impl Default for TimestampBounds {
    fn default() -> Self {
        Self {
            max_gap: Self::DEFAULT_MAX_GAP,
            max_drift: Self::DEFAULT_MAX_DRIFT,
        }
    }
}

/// What is wrong with a packet's timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Anomaly {
    /// Its decode time does not follow the last one of its track.
    DecodeNotIncreasing,
    /// It is presented before it is decoded.
    PresentationBeforeDecode,
    /// A timestamp has a zero time base or is out of range.
    UnreadableTime,
    /// A video packet after a rejected one, before the next keyframe.
    AwaitingKeyframe,
    /// Its decode time jumps forward beyond the bound.
    Gap,
    /// Audio and video are further apart than the bound.
    Drift,
}

impl Anomaly {
    #[cfg(test)]
    const ALL: [Self; 6] = [
        Self::DecodeNotIncreasing,
        Self::PresentationBeforeDecode,
        Self::UnreadableTime,
        Self::AwaitingKeyframe,
        Self::Gap,
        Self::Drift,
    ];

    fn bit(self) -> u8 {
        1 << (self as u8)
    }

    /// Whether a packet with this anomaly is kept out of the file.
    #[must_use]
    pub const fn rejects(self) -> bool {
        matches!(
            self,
            Self::DecodeNotIncreasing
                | Self::PresentationBeforeDecode
                | Self::UnreadableTime
                | Self::AwaitingKeyframe
        )
    }
}

impl fmt::Display for Anomaly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DecodeNotIncreasing => "decode time does not increase",
            Self::PresentationBeforeDecode => "presented before it is decoded",
            Self::UnreadableTime => "timestamp cannot be read",
            Self::AwaitingKeyframe => "waiting for a keyframe after a rejected packet",
            Self::Gap => "decode time jumps forward beyond the bound",
            Self::Drift => "audio and video apart beyond the bound",
        })
    }
}

/// What to do with a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Write it.
    Accept,
    /// Write it; something about it was counted and logged.
    Report(Anomaly),
    /// Do not write it; counted and logged.
    Reject(Anomaly),
}

impl Verdict {
    /// Whether the packet goes to the writer.
    #[must_use]
    pub const fn writes(self) -> bool {
        !matches!(self, Self::Reject(_))
    }
}

/// What a guard saw.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimestampReport {
    /// Packets rejected: decode time not strictly increasing.
    pub decode_not_increasing: u64,
    /// Packets rejected: presented before decoded.
    pub presentation_before_decode: u64,
    /// Packets rejected: a timestamp that cannot be read.
    pub unreadable_time: u64,
    /// Video packets rejected while waiting for a keyframe after a
    /// rejected one.
    pub awaiting_keyframe: u64,
    /// Forward jumps beyond the bound (the packets were written).
    pub gaps: u64,
    /// Times an audio track came apart from the video beyond the bound
    /// (one per episode, until it comes back within the bound).
    pub drift_episodes: u64,
    /// Largest forward step of a track's decode time seen.
    pub largest_step: Duration,
    /// Largest distance between audio and video decode times seen.
    pub largest_drift: Duration,
}

impl TimestampReport {
    /// Packets kept out of the file.
    #[must_use]
    pub const fn rejected(&self) -> u64 {
        self.decode_not_increasing
            + self.presentation_before_decode
            + self.unreadable_time
            + self.awaiting_keyframe
    }

    /// Whether nothing was rejected or reported.
    #[must_use]
    pub const fn clean(&self) -> bool {
        self.rejected() == 0 && self.gaps == 0 && self.drift_episodes == 0
    }

    fn count(&mut self, anomaly: Anomaly) {
        let counter = match anomaly {
            Anomaly::DecodeNotIncreasing => &mut self.decode_not_increasing,
            Anomaly::PresentationBeforeDecode => &mut self.presentation_before_decode,
            Anomaly::UnreadableTime => &mut self.unreadable_time,
            Anomaly::AwaitingKeyframe => &mut self.awaiting_keyframe,
            Anomaly::Gap => &mut self.gaps,
            Anomaly::Drift => &mut self.drift_episodes,
        };
        *counter += 1;
    }
}

/// A clonable view of a guard's report, readable from another thread
/// while the guard runs and after it is gone. It is brought up to date
/// at every anomaly and when the guard finishes.
#[derive(Debug, Clone, Default)]
pub struct TimestampReportHandle(Arc<Mutex<TimestampReport>>);

impl TimestampReportHandle {
    /// The report as last published.
    #[must_use]
    pub fn get(&self) -> TimestampReport {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, report: TimestampReport) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = report;
    }
}

/// What a track carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    Audio,
}

/// One track as the guard knows it.
#[derive(Debug, Clone, Copy)]
struct TrackState {
    kind: Kind,
    /// Decode time of the last packet let through, in nanoseconds.
    last: Option<i64>,
    /// A video packet was rejected: wait for a keyframe.
    resync: bool,
    /// The track's stream closed.
    closed: bool,
    /// An audio track is apart from the video beyond the bound.
    drifting: bool,
    /// Reasons already logged for this track.
    logged: u8,
}

/// Checks packets of every track of one container; see the module
/// documentation.
#[derive(Debug, Default)]
pub struct TimestampGuard {
    bounds: TimestampBounds,
    tracks: Vec<Option<TrackState>>,
    report: TimestampReport,
    handle: TimestampReportHandle,
}

fn nanos(at: Timestamp) -> Option<i64> {
    at.as_nanos().ok()
}

fn duration(nanos: i64) -> Duration {
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
}

fn exceeds(nanos: i64, bound: Duration) -> bool {
    u128::try_from(nanos).is_ok_and(|nanos| nanos > bound.as_nanos())
}

impl TimestampGuard {
    /// A guard with these bounds.
    #[must_use]
    pub fn new(bounds: TimestampBounds) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }

    /// A view of the report that outlives the guard.
    #[must_use]
    pub fn handle(&self) -> TimestampReportHandle {
        self.handle.clone()
    }

    /// What the guard saw so far.
    #[must_use]
    pub fn report(&self) -> TimestampReport {
        self.report
    }

    /// Check `packet` of `track`; see [`Verdict`].
    pub fn check(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Verdict {
        let kind = if packet.video_codec.is_some() {
            Kind::Video
        } else {
            Kind::Audio
        };
        if self.tracks.len() <= track {
            self.tracks.resize(track + 1, None);
        }
        let state = self.tracks[track].get_or_insert(TrackState {
            kind,
            last: None,
            resync: false,
            closed: false,
            drifting: false,
            logged: 0,
        });
        let (Some(dts), Some(pts)) = (nanos(packet.dts), nanos(packet.pts)) else {
            return self.reject(track, Anomaly::UnreadableTime);
        };
        if pts < dts {
            return self.reject(track, Anomaly::PresentationBeforeDecode);
        }
        let step = state.last.map(|last| dts.saturating_sub(last));
        if step.is_some_and(|step| step <= 0) {
            return self.reject(track, Anomaly::DecodeNotIncreasing);
        }
        if state.kind == Kind::Video && state.resync {
            if !packet.is_keyframe {
                return self.reject(track, Anomaly::AwaitingKeyframe);
            }
            state.resync = false;
        }
        state.last = Some(dts);
        let mut verdict = Verdict::Accept;
        if let Some(step) = step {
            self.report.largest_step = self.report.largest_step.max(duration(step));
            if exceeds(step, self.bounds.max_gap) {
                verdict = self.flag(track, Anomaly::Gap);
            }
        }
        if self.drifted() {
            verdict = self.flag(track, Anomaly::Drift);
        }
        verdict
    }

    /// The stream of `track` closed: it no longer counts for drift.
    pub fn close(&mut self, track: TrackIndex) {
        if let Some(Some(state)) = self.tracks.get_mut(track) {
            state.closed = true;
        }
    }

    /// Publish the final report and log its totals when it is not clean.
    pub fn finish(&mut self) -> TimestampReport {
        let report = self.report;
        self.handle.set(report);
        if !report.clean() {
            warn!(
                rejected = report.rejected(),
                decode_not_increasing = report.decode_not_increasing,
                presentation_before_decode = report.presentation_before_decode,
                unreadable_time = report.unreadable_time,
                awaiting_keyframe = report.awaiting_keyframe,
                gaps = report.gaps,
                drift_episodes = report.drift_episodes,
                largest_step_ms = report.largest_step.as_millis(),
                largest_drift_ms = report.largest_drift.as_millis(),
                "the timestamp guard saw bad packets"
            );
        }
        report
    }

    /// Whether an audio track has just come apart from the video beyond
    /// the bound; also ends the episodes of tracks back within it.
    fn drifted(&mut self) -> bool {
        let Some(video) = self
            .tracks
            .iter()
            .flatten()
            .find(|state| state.kind == Kind::Video && !state.closed)
            .and_then(|state| state.last)
        else {
            return false;
        };
        let bound = self.bounds.max_drift;
        let mut started = false;
        let mut largest = self.report.largest_drift;
        for state in self.tracks.iter_mut().flatten() {
            if state.kind == Kind::Video || state.closed {
                continue;
            }
            let Some(audio) = state.last else {
                continue;
            };
            let apart = video.saturating_sub(audio).saturating_abs();
            largest = largest.max(duration(apart));
            let beyond = exceeds(apart, bound);
            started |= beyond && !state.drifting;
            state.drifting = beyond;
        }
        self.report.largest_drift = largest;
        started
    }

    fn reject(&mut self, track: TrackIndex, anomaly: Anomaly) -> Verdict {
        if let Some(Some(state)) = self.tracks.get_mut(track) {
            if state.kind == Kind::Video {
                state.resync = true;
            }
        }
        match self.flag(track, anomaly) {
            Verdict::Report(anomaly) => Verdict::Reject(anomaly),
            other => other,
        }
    }

    /// Count `anomaly`, log it the first time on `track`, publish.
    fn flag(&mut self, track: TrackIndex, anomaly: Anomaly) -> Verdict {
        self.report.count(anomaly);
        if let Some(Some(state)) = self.tracks.get_mut(track) {
            if state.logged & anomaly.bit() == 0 {
                state.logged |= anomaly.bit();
                warn!(
                    track,
                    video = state.kind == Kind::Video,
                    reason = %anomaly,
                    kept = !anomaly.rejects(),
                    "bad packet timestamps; later ones on this track are counted only"
                );
            }
        }
        self.handle.set(self.report);
        Verdict::Report(anomaly)
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;
    use crate::ports::encoding::{PacketFraming, VideoCodec};

    const VIDEO: TrackIndex = 0;
    const AUDIO: TrackIndex = 1;

    fn packet(video: bool, pts_ms: i64, dts_ms: i64, keyframe: bool) -> EncodedPacket {
        EncodedPacket {
            video_codec: video.then_some(VideoCodec::H264),
            framing: PacketFraming::LengthPrefixed4,
            data: Bytes::from_static(b"x"),
            pts: Timestamp::new(pts_ms, 1_000),
            dts: Timestamp::new(dts_ms, 1_000),
            is_keyframe: keyframe,
        }
    }

    fn video(ms: i64, keyframe: bool) -> EncodedPacket {
        packet(true, ms, ms, keyframe)
    }

    fn audio(ms: i64) -> EncodedPacket {
        packet(false, ms, ms, true)
    }

    #[test]
    fn a_steady_stream_is_accepted_and_the_report_stays_clean() {
        let mut guard = TimestampGuard::default();
        for frame in 0..100 {
            let ms = frame * 33;
            assert_eq!(
                guard.check(VIDEO, &video(ms, frame % 30 == 0)),
                Verdict::Accept
            );
            assert_eq!(guard.check(AUDIO, &audio(ms)), Verdict::Accept);
        }
        let report = guard.finish();
        assert!(report.clean(), "{report:?}");
        assert_eq!(report.largest_step, Duration::from_millis(33));
        assert_eq!(guard.handle().get(), report);
    }

    #[test]
    fn a_repeated_or_earlier_decode_time_is_rejected() {
        let mut guard = TimestampGuard::default();
        assert!(guard.check(AUDIO, &audio(0)).writes());
        assert!(guard.check(AUDIO, &audio(21)).writes());
        assert_eq!(
            guard.check(AUDIO, &audio(21)),
            Verdict::Reject(Anomaly::DecodeNotIncreasing)
        );
        assert_eq!(
            guard.check(AUDIO, &audio(10)),
            Verdict::Reject(Anomaly::DecodeNotIncreasing)
        );
        // The reference stays the last packet let through.
        assert_eq!(guard.check(AUDIO, &audio(22)), Verdict::Accept);
        assert_eq!(guard.report().decode_not_increasing, 2);
        assert_eq!(guard.report().rejected(), 2);
    }

    #[test]
    fn a_packet_presented_before_it_is_decoded_is_rejected() {
        let mut guard = TimestampGuard::default();
        assert_eq!(
            guard.check(VIDEO, &packet(true, 66, 100, true)),
            Verdict::Reject(Anomaly::PresentationBeforeDecode)
        );
        // B-frames: presented after their decode time is fine.
        assert_eq!(
            guard.check(VIDEO, &packet(true, 166, 100, true)),
            Verdict::Accept
        );
        assert_eq!(guard.report().presentation_before_decode, 1);
    }

    #[test]
    fn an_unreadable_timestamp_is_rejected() {
        let mut guard = TimestampGuard::default();
        let mut zero_base = audio(0);
        zero_base.dts = Timestamp::new(0, 0);
        assert_eq!(
            guard.check(AUDIO, &zero_base),
            Verdict::Reject(Anomaly::UnreadableTime)
        );
        let mut overflow = audio(0);
        overflow.pts = Timestamp::new(i64::MAX, 1);
        assert_eq!(
            guard.check(AUDIO, &overflow),
            Verdict::Reject(Anomaly::UnreadableTime)
        );
        assert_eq!(guard.check(AUDIO, &audio(0)), Verdict::Accept);
        assert_eq!(guard.report().unreadable_time, 2);
    }

    #[test]
    fn video_after_a_rejected_packet_waits_for_the_next_keyframe() {
        let mut guard = TimestampGuard::default();
        assert!(guard.check(VIDEO, &video(0, true)).writes());
        assert!(guard.check(VIDEO, &video(33, false)).writes());
        assert_eq!(
            guard.check(VIDEO, &video(33, false)),
            Verdict::Reject(Anomaly::DecodeNotIncreasing)
        );
        for ms in [66, 100, 133] {
            assert_eq!(
                guard.check(VIDEO, &video(ms, false)),
                Verdict::Reject(Anomaly::AwaitingKeyframe)
            );
        }
        assert_eq!(guard.check(VIDEO, &video(166, true)), Verdict::Accept);
        assert_eq!(guard.check(VIDEO, &video(200, false)), Verdict::Accept);
        let report = guard.report();
        assert_eq!(report.decode_not_increasing, 1);
        assert_eq!(report.awaiting_keyframe, 3);
        assert_eq!(report.rejected(), 4);
    }

    #[test]
    fn a_rejected_audio_packet_does_not_hold_back_the_next() {
        let mut guard = TimestampGuard::default();
        assert!(guard.check(AUDIO, &audio(0)).writes());
        assert!(!guard.check(AUDIO, &packet(false, 0, 21, true)).writes());
        assert_eq!(guard.check(AUDIO, &audio(21)), Verdict::Accept);
        assert_eq!(guard.check(AUDIO, &audio(42)), Verdict::Accept);
        assert_eq!(guard.report().rejected(), 1);
    }

    #[test]
    fn a_forward_jump_is_reported_and_kept_without_a_cascade() {
        let mut guard = TimestampGuard::default();
        assert!(guard.check(VIDEO, &video(0, true)).writes());
        assert_eq!(
            guard.check(VIDEO, &video(5_000, false)),
            Verdict::Report(Anomaly::Gap)
        );
        // The next packets are judged against the jump.
        assert_eq!(guard.check(VIDEO, &video(5_033, false)), Verdict::Accept);
        assert_eq!(guard.check(VIDEO, &video(5_066, false)), Verdict::Accept);
        // A step up to the bound is no gap.
        assert_eq!(guard.check(VIDEO, &video(7_066, false)), Verdict::Accept);
        let report = guard.finish();
        assert_eq!(report.gaps, 1);
        assert_eq!(report.rejected(), 0);
        assert_eq!(report.largest_step, Duration::from_millis(5_000));
    }

    #[test]
    fn tracks_are_judged_on_their_own() {
        let mut guard = TimestampGuard::default();
        assert!(guard.check(VIDEO, &video(1_000, true)).writes());
        // Earlier than the video's last, but the first of its track.
        assert_eq!(guard.check(AUDIO, &audio(990)), Verdict::Accept);
        assert_eq!(guard.check(2, &audio(500)), Verdict::Accept);
        assert_eq!(guard.check(AUDIO, &audio(1_011)), Verdict::Accept);
        assert!(guard.report().clean());
    }

    #[test]
    fn drift_is_reported_once_per_episode_and_only_when_both_have_started() {
        let bounds = TimestampBounds {
            max_gap: Duration::from_secs(60),
            max_drift: Duration::from_secs(1),
        };
        let mut guard = TimestampGuard::new(bounds);
        // Only video so far: nothing to drift from.
        for ms in [0, 1_000, 2_000, 3_000] {
            assert_eq!(guard.check(VIDEO, &video(ms, ms == 0)), Verdict::Accept);
        }
        // Audio starts 3 s behind: one episode, reported once.
        assert_eq!(
            guard.check(AUDIO, &audio(0)),
            Verdict::Report(Anomaly::Drift)
        );
        assert_eq!(guard.check(AUDIO, &audio(100)), Verdict::Accept);
        assert_eq!(guard.check(VIDEO, &video(3_100, false)), Verdict::Accept);
        // Back within the bound ends the episode.
        assert_eq!(guard.check(AUDIO, &audio(2_500)), Verdict::Accept);
        // Apart again: a second episode.
        assert_eq!(
            guard.check(VIDEO, &video(4_000, false)),
            Verdict::Report(Anomaly::Drift)
        );
        let report = guard.finish();
        assert_eq!(report.drift_episodes, 2);
        assert_eq!(report.largest_drift, Duration::from_millis(3_000));
        assert_eq!(report.rejected(), 0);
    }

    #[test]
    fn a_closed_track_no_longer_drifts() {
        let bounds = TimestampBounds {
            max_gap: Duration::from_secs(60),
            max_drift: Duration::from_secs(1),
        };
        let mut guard = TimestampGuard::new(bounds);
        assert!(guard.check(VIDEO, &video(0, true)).writes());
        assert!(guard.check(AUDIO, &audio(0)).writes());
        guard.close(AUDIO);
        assert_eq!(guard.check(VIDEO, &video(5_000, false)), Verdict::Accept);
        assert_eq!(guard.report().drift_episodes, 0);
    }

    #[test]
    fn the_handle_follows_anomalies_and_outlives_the_guard() {
        let mut guard = TimestampGuard::default();
        let handle = guard.handle();
        assert!(guard.check(AUDIO, &audio(5)).writes());
        assert!(handle.get().clean());
        assert!(!guard.check(AUDIO, &audio(5)).writes());
        assert_eq!(handle.get().decode_not_increasing, 1);
        drop(guard);
        assert_eq!(handle.get().rejected(), 1);
    }

    #[test]
    fn every_reason_has_its_own_text_and_policy() {
        let texts: std::collections::HashSet<String> =
            Anomaly::ALL.iter().map(ToString::to_string).collect();
        assert_eq!(texts.len(), Anomaly::ALL.len());
        let rejecting = Anomaly::ALL.iter().filter(|a| a.rejects()).count();
        assert_eq!(rejecting, 4);
        assert!(!Anomaly::Gap.rejects() && !Anomaly::Drift.rejects());
    }
}
