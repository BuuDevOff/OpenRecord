//! Audio delayed with the video (`TASK.md` 17.9a, ADR-0089 § 8,
//! `docs/architecture/instant-delay.md` § 10, ADR-0235).
//!
//! By default every routed source is delayed with the video: the stream
//! carries the AAC mixes of the program (the stream mix, and a second
//! track such as Twitch's VOD track), and those tracks are stored in the
//! same epoch as the video, read by the same cursor and moved by the same
//! shift of the output timeline. Nothing else reaches a delayed lane, so
//! a source routed to the stream cannot leave before the video it plays
//! with.
//!
//! [`check_stored_audio`] holds that at the moment a destination is fed:
//! every audio track the connection carries must be a track of the stored
//! epoch with the same frame duration, so the timeline times it as it
//! was encoded. A connection that names an audio track the store does
//! not hold is refused instead of fed silence or fed from elsewhere.
//!
//! Keeping a source live (microphone, music, alerts) is 17.9b: a separate
//! mix decoded and re-encoded after the delay, off in the Competitive
//! profile. Nothing here does it.

use thiserror::Error;

use crate::ports::muxing::TrackConfig;
use crate::services::delay_timeline::{TimelineLayout, TrackTiming};

/// Why a connection's tracks are not the stored ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum StoredAudioError {
    /// The epoch stores no video track.
    #[error("the stored epoch has no video track")]
    NoVideo,
    /// The connection carries an audio track the epoch does not store.
    #[error("audio track {0} is not stored with the video")]
    NotStored(usize),
    /// The connection times an audio track with another frame duration
    /// than the stored one.
    #[error("audio track {0} is stored with another frame duration")]
    Timing(usize),
    /// The connection times the video at another frame rate than the
    /// stored one.
    #[error("the video is stored at another frame rate")]
    VideoTiming,
}

/// Whether `a` and `b` last the same: `a_num / a_den == b_num / b_den`.
fn same_duration(timing: TrackTiming, num: u32, den: u32) -> bool {
    u64::from(timing.frame_num()) * u64::from(den) == u64::from(num) * u64::from(timing.frame_den())
}

/// Check that every track `layout` carries is stored in the epoch whose
/// tracks are `stored`: the first video track at the same frame rate, and
/// the `i`-th audio track for the layout's `i`-th, with the same frame
/// duration. Stored audio tracks the layout does not carry are allowed: a
/// destination may stream a subset (ADR-0181).
///
/// # Errors
///
/// The first track that is not stored as the layout times it.
pub fn check_stored_audio(
    stored: &[TrackConfig],
    layout: &TimelineLayout,
) -> Result<(), StoredAudioError> {
    let video = stored
        .iter()
        .find_map(|track| match track {
            TrackConfig::Video(video) => Some(video),
            TrackConfig::Audio(_) => None,
        })
        .ok_or(StoredAudioError::NoVideo)?;
    // A frame lasts den / num seconds of the frame rate.
    if !same_duration(layout.video, video.frame_rate.den, video.frame_rate.num) {
        return Err(StoredAudioError::VideoTiming);
    }
    let mut audio = stored.iter().filter_map(|track| match track {
        TrackConfig::Audio(audio) => Some(audio),
        TrackConfig::Video(_) => None,
    });
    for (index, timing) in layout.audio.iter().enumerate() {
        let track = audio.next().ok_or(StoredAudioError::NotStored(index))?;
        if !same_duration(*timing, track.frame_samples, track.sample_rate) {
            return Err(StoredAudioError::Timing(index));
        }
    }
    Ok(())
}
