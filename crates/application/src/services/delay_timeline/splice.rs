//! Where a cursor may splice (`TASK.md` 17.4b).
//!
//! Video splices only at a stored keyframe of the connection's epoch.
//! Rounding always goes toward older content: the resume point for a delay
//! is the latest keyframe captured at or before `now − delay`, so the
//! effective delay lies between the target and the target plus one GOP.
//! Audio splices at the AAC frame that covers the video splice, the
//! nearest frame boundary not newer than it.

use openrecord_domain::stream::delay::StreamDelay;

use super::exact::Units;
use super::packet::{TimelineLayout, TrackTiming};

/// What the selection needs of a stored keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyframeKey {
    /// The keyframe's epoch.
    pub epoch: u32,
    /// Its capture time on the media clock, in nanoseconds.
    pub capture_ns: i64,
}

/// The keyframe chosen for a splice, or why there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyframeChoice {
    /// The keyframe at `index` of the candidates.
    At {
        /// Position among the candidates given.
        index: usize,
        /// Its capture time, in nanoseconds.
        capture_ns: i64,
    },
    /// No keyframe of the connection's epoch qualifies, but one of another
    /// epoch would: splicing there needs new sequence headers or the slate.
    OtherEpochOnly,
    /// No keyframe qualifies in any epoch.
    NotFound,
}

/// The latest keyframe of `epoch` captured at or before `newest_ns`: the
/// resume point after filler, the target of an Instant Skip, the seek of
/// a lane that (re)connects. At equal capture times the later candidate
/// wins.
pub fn latest_keyframe_not_newer(
    keyframes: impl IntoIterator<Item = KeyframeKey>,
    epoch: u32,
    newest_ns: i64,
) -> KeyframeChoice {
    choose(
        keyframes,
        epoch,
        |capture| capture <= newest_ns,
        |best, new| new >= best,
    )
}

/// The first keyframe of `epoch` captured at or after `oldest_ns`: where a
/// cursor holds its position when the delay grows. At equal capture times
/// the earlier candidate wins.
pub fn first_keyframe_not_older(
    keyframes: impl IntoIterator<Item = KeyframeKey>,
    epoch: u32,
    oldest_ns: i64,
) -> KeyframeChoice {
    choose(
        keyframes,
        epoch,
        |capture| capture >= oldest_ns,
        |best, new| new < best,
    )
}

fn choose(
    keyframes: impl IntoIterator<Item = KeyframeKey>,
    epoch: u32,
    qualifies: impl Fn(i64) -> bool,
    better: impl Fn(i64, i64) -> bool,
) -> KeyframeChoice {
    let mut best: Option<(usize, i64)> = None;
    let mut other_epoch = false;
    for (index, key) in keyframes.into_iter().enumerate() {
        if !qualifies(key.capture_ns) {
            continue;
        }
        if key.epoch != epoch {
            other_epoch = true;
            continue;
        }
        if best.is_none_or(|(_, capture)| better(capture, key.capture_ns)) {
            best = Some((index, key.capture_ns));
        }
    }
    match best {
        Some((index, capture_ns)) => KeyframeChoice::At { index, capture_ns },
        None if other_epoch => KeyframeChoice::OtherEpochOnly,
        None => KeyframeChoice::NotFound,
    }
}

/// `now − delay` on the media clock: nothing captured after it may leave
/// a cursor held at `delay`. `None` when it leaves 64 bits.
pub fn release_bound_ns(now_ns: i64, delay: StreamDelay) -> Option<i64> {
    now_ns.checked_sub(i64::from(delay.seconds()) * 1_000_000_000)
}

/// How far behind `now` content captured at `capture_ns` is: the built
/// delay once that content leaves. `None` when it leaves 64 bits.
pub fn built_delay_ns(now_ns: i64, capture_ns: i64) -> Option<i64> {
    now_ns.checked_sub(capture_ns)
}

/// The audio frame to splice with a video splice at `video_pts` (video
/// ticks): the frame whose start is the nearest one not newer than the
/// splice and that still covers it, so the audio splice lies within one
/// frame of the video splice.
///
/// `starts` are the candidate frames' start times in audio ticks. `None`
/// when no frame covers the splice (an audio gap there), or when the two
/// timings do not fit one exact unit; the timeline then starts the
/// segment's audio at the first frame after the splice.
pub fn audio_splice_frame(
    starts: impl IntoIterator<Item = i64>,
    audio: TrackTiming,
    video: TrackTiming,
    video_pts: i64,
) -> Option<usize> {
    let layout = TimelineLayout {
        epoch: 0,
        video,
        audio: vec![audio],
    };
    let units = Units::of(&layout).ok()?;
    let frame = units.audio[0];
    let splice = units.video.of_ticks(video_pts);
    let mut best: Option<(usize, i128)> = None;
    for (index, start) in starts.into_iter().enumerate() {
        let start = frame.of_ticks(start);
        if start <= splice && best.is_none_or(|(_, best)| start >= best) {
            best = Some((index, start));
        }
    }
    best.filter(|&(_, start)| splice < start + frame.frame)
        .map(|(index, _)| index)
}
