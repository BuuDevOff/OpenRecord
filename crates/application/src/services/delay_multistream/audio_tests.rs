//! Audio delayed with the video (17.9a): over a real store, two audio
//! tracks stored with the video and ahead of it, several destinations at
//! different delays that splice again and again, at the frame rates and
//! sample rates of the specification. Every packet leaves at least the
//! delay after its capture, each segment moves audio and video by the
//! same shift, and the A/V offset at each splice is measured.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{FrameRate, Timestamp};

use super::audio::{check_stored_audio, StoredAudioError};
use super::outputs::{DelayedDestinations, DestinationsError};
use super::test_support::{FakeLane, Format, Program, Received};
use crate::ports::streaming::Track as StreamTrack;
use crate::services::delay_timeline::{TimelineLayout, TrackTiming};
use crate::services::packet_store::StoreSettings;

const MIB: u64 = 1024 * 1024;
const NS: i128 = 1_000_000_000;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

fn rate(num: u32, den: u32) -> FrameRate {
    FrameRate { num, den }
}

/// The largest A/V measures over every splice of every lane.
#[derive(Debug, Default, Clone, Copy)]
struct Measured {
    splices: u64,
    /// Largest |audio shift − video shift| within a segment, in ns.
    in_segment_ns: i128,
    /// Earliest and latest start of a segment's first audio frame
    /// against its keyframe, in ns.
    first_audio_min_ns: i128,
    first_audio_max_ns: i128,
    /// Smallest age of any packet at release, minus the target, in ns.
    margin_ns: i64,
}

/// The shift of `seen` from its stored time, in seconds as a fraction
/// `ticks / base`: output minus stored ticks.
fn shift(format: Format, seen: &Received) -> (i128, i128) {
    let (track, index) = seen.content;
    if track == 0 {
        let stored = index * format.frame_ticks();
        (
            i128::from(seen.pts.ticks - stored),
            i128::from(format.rate.num),
        )
    } else {
        let stored = index * 1_024;
        (
            i128::from(seen.pts.ticks - stored),
            i128::from(format.sample_rate),
        )
    }
}

/// `a − b` of two fractions, in ns.
fn difference_ns(a: (i128, i128), b: (i128, i128)) -> i128 {
    (a.0 * b.1 - b.0 * a.1) * NS / (a.1 * b.1)
}

fn ticks_ns(ticks: i64, base: u32) -> i128 {
    i128::from(ticks) * NS / i128::from(base)
}

/// Measure what `lane` received from `program` at `target`.
fn measure(program: &Program, lane: &FakeLane, target: StreamDelay, into: &mut Measured) {
    let format = program.format;
    let received = lane.received();
    assert_eq!(lane.rejected(), 0, "the DTS check holds on every track");
    let mut video_shift: Option<(i128, i128)> = None;
    let mut last_video: Option<i64> = None;
    // The keyframe of the current segment and, per audio track, whether
    // its first audio frame was seen.
    let mut key_pts_ns = 0_i128;
    let mut first_seen = [true; 2];
    let floor = i64::from(target.seconds()) * 1_000_000_000;
    for seen in &received {
        let (track, index) = seen.content;
        let capture = if track == 0 {
            program.video_capture(index)
        } else {
            program.audio_capture(index)
        };
        let margin = seen.at_ns - capture - floor;
        into.margin_ns = into.margin_ns.min(margin);
        assert!(margin >= 0, "{seen:?} left {margin} ns before its delay");
        match seen.track {
            StreamTrack::Video => {
                let splice = last_video.is_none_or(|last| index != last + 1);
                if splice {
                    assert!(seen.keyframe, "a splice at a keyframe: {seen:?}");
                    into.splices += 1;
                    key_pts_ns = ticks_ns(seen.pts.ticks, format.rate.num);
                    first_seen = [false; 2];
                }
                last_video = Some(index);
                video_shift = Some(shift(format, seen));
            }
            StreamTrack::Audio(audio) => {
                let Some(video) = video_shift else {
                    panic!("audio before the first keyframe: {seen:?}");
                };
                let offset = difference_ns(shift(format, seen), video).abs();
                into.in_segment_ns = into.in_segment_ns.max(offset);
                let slot = usize::from(audio);
                if !first_seen[slot] {
                    first_seen[slot] = true;
                    let start = ticks_ns(seen.pts.ticks, format.sample_rate) - key_pts_ns;
                    into.first_audio_min_ns = into.first_audio_min_ns.min(start);
                    into.first_audio_max_ns = into.first_audio_max_ns.max(start);
                }
            }
        }
    }
    // Both mixes carry the same frames at the same times.
    let of = |track| {
        received
            .iter()
            .filter(|seen| seen.track == track)
            .map(|seen| (seen.content.1, seen.pts, seen.at_ns))
            .collect::<Vec<_>>()
    };
    let first = of(StreamTrack::Audio(0));
    assert_ne!(first.len(), 0, "audio was sent");
    assert_eq!(first, of(StreamTrack::Audio(1)));
}

#[test]
fn every_audio_track_leaves_with_its_video_and_never_before_the_delay() {
    let rates = [
        rate(24_000, 1_001),
        rate(24, 1),
        rate(25, 1),
        rate(30_000, 1_001),
        rate(30, 1),
        rate(50, 1),
        rate(60_000, 1_001),
        rate(60, 1),
    ];
    for frame_rate in rates {
        for sample_rate in [44_100, 48_000] {
            let gop = i64::from(frame_rate.num.div_ceil(frame_rate.den));
            let format = Format {
                rate: frame_rate,
                gop,
                sample_rate,
                audio_tracks: 2,
                audio_lead_ns: 30_000_000,
            };
            let mut program = Program::new(format, 32 * MIB, StoreSettings::default());
            let mut set = DelayedDestinations::<u8, Arc<FakeLane>>::new();
            set.add_store(0, program.store.clone()).expect("store");
            let targets = [delay(1), delay(2), delay(3)];
            let lanes: Vec<Arc<FakeLane>> = targets.iter().map(|_| Arc::default()).collect();
            for (index, (target, lane)) in targets.iter().zip(&lanes).enumerate() {
                set.add_destination(
                    DestinationId::from_raw(u64::try_from(index).unwrap() + 1),
                    &0,
                    program.epoch,
                    format.layout(program.epoch, 2),
                    *target,
                    Arc::clone(lane),
                )
                .expect("destination");
            }
            // 12 s of stream; each lane reconnects at its own points,
            // inside GOPs and at their edges.
            let seeks = [gop * 5 + 7, gop * 6 + gop - 1, gop * 8, gop * 9 + gop / 2];
            for frame in 0..(12 * gop) {
                let now = program.step();
                for (index, lane) in lanes.iter().enumerate() {
                    let offset = i64::try_from(index).unwrap() * 3;
                    if seeks.contains(&(frame - offset)) {
                        lane.ask_seek();
                    }
                    lane.set_now(now);
                }
                set.pump(Timestamp::from_nanos(now));
            }
            let mut measured = Measured {
                margin_ns: i64::MAX,
                ..Measured::default()
            };
            for (target, lane) in targets.iter().zip(&lanes) {
                measure(&program, lane, *target, &mut measured);
            }
            let audio_tick_ns = NS / i128::from(sample_rate) + 1;
            let audio_frame_ns = i128::from(format.audio_frame_ns());
            eprintln!(
                "{}/{} fps, {sample_rate} Hz: {} splices, A/V offset within segments at most \
                 {} ns, first audio frame from {} to {} ns of its keyframe, earliest release \
                 {} ns past the delay",
                frame_rate.num,
                frame_rate.den,
                measured.splices,
                measured.in_segment_ns,
                measured.first_audio_min_ns,
                measured.first_audio_max_ns,
                measured.margin_ns,
            );
            // Each lane's first splice and its reconnects that went back
            // into a GOP.
            assert!(measured.splices >= 3 * 3, "{measured:?}");
            // Within a segment audio and video move by the same shift: at
            // most the rounding of one audio tick.
            assert!(measured.in_segment_ns <= audio_tick_ns, "{measured:?}");
            // At a splice the new segment's audio starts within one AAC
            // frame before the keyframe. After it: just under two frames
            // in the timeline's model (ADR-0213), plus the audio lead,
            // because the feed does not cut the old segment's audio at
            // the old video's end and audio stored ahead of the video
            // went out ahead of it; the new audio that would overlap it
            // is skipped (measured up to 49.3 ms at 59.94 fps, 48 kHz).
            assert!(
                measured.first_audio_min_ns > -audio_frame_ns,
                "{measured:?}"
            );
            assert!(
                measured.first_audio_max_ns < 2 * audio_frame_ns + i128::from(format.audio_lead_ns),
                "{measured:?}"
            );
        }
    }
}

#[test]
fn a_connection_must_carry_audio_stored_with_the_video() {
    let format = Format {
        audio_tracks: 2,
        ..Format::DEFAULT
    };
    let program = Program::new(format, MIB, StoreSettings::default());
    let stored = format.tracks();
    // Both mixes, or the first alone: stored with the video.
    assert_eq!(
        check_stored_audio(&stored, &format.layout(program.epoch, 2)),
        Ok(())
    );
    assert_eq!(
        check_stored_audio(&stored, &format.layout(program.epoch, 1)),
        Ok(())
    );
    // A third mix the store does not hold would not be delayed with it.
    assert_eq!(
        check_stored_audio(&stored, &format.layout(program.epoch, 3)),
        Err(StoredAudioError::NotStored(2))
    );
    // Timed at another sample rate or frame rate than stored.
    let mut other = format.layout(program.epoch, 2);
    other.audio[1] = TrackTiming::aac(44_100, 44_100).expect("timing");
    assert_eq!(
        check_stored_audio(&stored, &other),
        Err(StoredAudioError::Timing(1))
    );
    let video = TimelineLayout {
        video: TrackTiming::video(60, rate(60, 1)).expect("timing"),
        ..format.layout(program.epoch, 2)
    };
    assert_eq!(
        check_stored_audio(&stored, &video),
        Err(StoredAudioError::VideoTiming)
    );
    assert_eq!(
        check_stored_audio(&stored[1..], &format.layout(program.epoch, 1)),
        Err(StoredAudioError::NoVideo)
    );
    // The set refuses such a connection before opening a cursor.
    let mut set = DelayedDestinations::<u8, Arc<FakeLane>>::new();
    set.add_store(0, program.store.clone()).expect("store");
    assert_eq!(
        set.add_destination(
            DestinationId::from_raw(1),
            &0,
            program.epoch,
            format.layout(program.epoch, 3),
            delay(2),
            Arc::default(),
        ),
        Err(DestinationsError::Audio(StoredAudioError::NotStored(2)))
    );
    assert_eq!(program.store.cursors().len(), 0, "no cursor opened");
}
