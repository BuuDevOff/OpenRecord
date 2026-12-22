//! Tests of the splice rules (`TASK.md` 17.4b).

use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::FrameRate;

use super::splice::*;
use super::TrackTiming;

const SECOND: i64 = 1_000_000_000;

fn key(epoch: u32, seconds_tenths: i64) -> KeyframeKey {
    KeyframeKey {
        epoch,
        capture_ns: seconds_tenths * SECOND / 10,
    }
}

#[test]
fn the_resume_keyframe_is_the_latest_not_newer_of_the_connections_epoch() {
    let keys = [
        key(1, 0),
        key(2, 20),
        key(2, 40),
        key(2, 60),
        key(2, 60),
        key(2, 80),
    ];
    // Bound at 5.9 s: the keyframe at 4 s, never the one at 6 s.
    assert_eq!(
        latest_keyframe_not_newer(keys, 2, 59 * SECOND / 10),
        KeyframeChoice::At {
            index: 2,
            capture_ns: 4 * SECOND
        }
    );
    // Exactly at a keyframe: that one, the later of two equal ones.
    assert_eq!(
        latest_keyframe_not_newer(keys, 2, 6 * SECOND),
        KeyframeChoice::At {
            index: 4,
            capture_ns: 6 * SECOND
        }
    );
    // Only the old epoch is old enough.
    assert_eq!(
        latest_keyframe_not_newer(keys, 2, SECOND),
        KeyframeChoice::OtherEpochOnly
    );
    assert_eq!(
        latest_keyframe_not_newer(keys, 2, -1),
        KeyframeChoice::NotFound
    );
    assert_eq!(
        latest_keyframe_not_newer([], 2, SECOND),
        KeyframeChoice::NotFound
    );
}

#[test]
fn the_hold_keyframe_is_the_first_not_older() {
    let keys = [key(2, 20), key(2, 40), key(2, 40), key(3, 60)];
    assert_eq!(
        first_keyframe_not_older(keys, 2, 21 * SECOND / 10),
        KeyframeChoice::At {
            index: 1,
            capture_ns: 4 * SECOND
        }
    );
    assert_eq!(
        first_keyframe_not_older(keys, 2, 0),
        KeyframeChoice::At {
            index: 0,
            capture_ns: 2 * SECOND
        }
    );
    assert_eq!(
        first_keyframe_not_older(keys, 2, 5 * SECOND),
        KeyframeChoice::OtherEpochOnly
    );
    assert_eq!(
        first_keyframe_not_older(keys, 2, 7 * SECOND),
        KeyframeChoice::NotFound
    );
}

#[test]
fn the_release_bound_follows_the_delay_and_refuses_overflow() {
    assert_eq!(
        release_bound_ns(1_300 * SECOND, StreamDelay::MAX),
        Some(100 * SECOND)
    );
    assert_eq!(release_bound_ns(5, StreamDelay::OFF), Some(5));
    assert_eq!(release_bound_ns(i64::MIN, StreamDelay::MAX), None);
    assert_eq!(built_delay_ns(10 * SECOND, 4 * SECOND), Some(6 * SECOND));
    assert_eq!(built_delay_ns(i64::MIN, 1), None);
}

/// xorshift64*, as in the session tests.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}

#[test]
fn the_effective_delay_lies_between_the_target_and_one_gop_more() {
    let mut rng = Rng(0x0174_B000_0000_0001);
    for round in 0..400 {
        // 22 minutes of keyframes, GOPs of 0.5 to 4 s, the first minute
        // in an older epoch, capture times jittered by the clock.
        let mut keys = Vec::new();
        let mut at = i64::try_from(rng.below(10 * 1_000)).unwrap() * 1_000_000 - 5 * SECOND;
        let start = at;
        while at < start + 1_320 * SECOND {
            let epoch = if at < start + 60 * SECOND { 1 } else { 2 };
            keys.push(KeyframeKey {
                epoch,
                capture_ns: at,
            });
            at += SECOND / 2 + i64::try_from(rng.below(3_500)).unwrap() * 1_000_000;
        }
        let newest = keys.last().unwrap().capture_ns;
        for _ in 0..50 {
            let delay =
                StreamDelay::from_seconds(u32::try_from(rng.below(1_201)).unwrap()).unwrap();
            let now = newest + i64::try_from(rng.below(4 * 1_000)).unwrap() * 1_000_000;
            let bound = release_bound_ns(now, delay).unwrap();
            let choice = latest_keyframe_not_newer(keys.iter().copied(), 2, bound);
            let KeyframeChoice::At { index, capture_ns } = choice else {
                panic!("round {round}: no keyframe for {delay:?}");
            };
            let built = built_delay_ns(now, capture_ns).unwrap();
            let target = i64::from(delay.seconds()) * SECOND;
            // Never below the target: rounding goes toward older content.
            assert!(built >= target, "round {round}: {built} below {target}");
            // Within the GOP that holds the bound.
            if let Some(next) = keys.get(index + 1) {
                assert!(
                    next.capture_ns > bound,
                    "round {round}: a newer keyframe qualified"
                );
                assert!(built < target + (next.capture_ns - capture_ns));
            }
            assert!(built < target + 4 * SECOND + SECOND / 2, "round {round}");
        }
    }
}

#[test]
fn the_audio_frame_covers_the_video_splice() {
    let audio = TrackTiming::aac(48_000, 48_000).unwrap();
    let video = TrackTiming::video(30, FrameRate::FPS_30).unwrap();
    let starts = [0, 1_024, 2_048, 3_072, 4_096];
    // Frame 1 at 1/30 s = 1600 samples: the frame from 1024.
    assert_eq!(audio_splice_frame(starts, audio, video, 1), Some(1));
    // A frame starting exactly at the splice is that frame.
    let exact = TrackTiming::new(375, 1, 375).unwrap();
    assert_eq!(audio_splice_frame(starts, audio, exact, 8), Some(1));
    // A splice past the last frame's end has no covering frame.
    assert_eq!(audio_splice_frame(starts, audio, video, 4), None);
    // An audio gap at the splice: none either.
    assert_eq!(audio_splice_frame([0, 3_072], audio, video, 1), None);
    // Before every frame: none.
    assert_eq!(audio_splice_frame(starts, audio, video, -1), None);
}

#[test]
fn the_audio_choice_is_exact_across_time_bases() {
    // 29.97 fps in nanoseconds against 44.1 kHz in samples.
    let audio = TrackTiming::aac(44_100, 44_100).unwrap();
    let video = TrackTiming::video(
        1_000_000_000,
        FrameRate {
            num: 30_000,
            den: 1_001,
        },
    )
    .unwrap();
    // Audio frame 2 starts at 2048 / 44100 s = 46 439 909.3 ns.
    let starts = [0, 1_024, 2_048, 3_072];
    assert_eq!(
        audio_splice_frame(starts, audio, video, 46_439_909),
        Some(1)
    );
    assert_eq!(
        audio_splice_frame(starts, audio, video, 46_439_910),
        Some(2)
    );
}
