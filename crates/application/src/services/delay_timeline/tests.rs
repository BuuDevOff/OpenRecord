//! Unit tests of the output timeline (`TASK.md` 17.4a).

use openrecord_media_core::{FrameRate, Timestamp};

use super::*;

const EPOCH: u32 = 7;

/// 30 fps video counted in 1/30 s, 48 kHz AAC counted in samples.
fn layout() -> TimelineLayout {
    TimelineLayout {
        epoch: EPOCH,
        video: TrackTiming::video(30, FrameRate::FPS_30).unwrap(),
        audio: vec![TrackTiming::aac(48_000, 48_000).unwrap()],
    }
}

fn video(frame: i64, keyframe: bool) -> TimelinePacket {
    TimelinePacket {
        epoch: EPOCH,
        track: Track::Video,
        keyframe,
        pts: frame,
        dts: frame,
        capture_ns: frame.saturating_mul(33_333_333),
    }
}

fn audio(frame: i64) -> TimelinePacket {
    let at = frame * 1_024;
    TimelinePacket {
        epoch: EPOCH,
        track: Track::Audio(0),
        keyframe: true,
        pts: at,
        dts: at,
        capture_ns: at * 1_000_000 / 48,
    }
}

fn sent(mapped: Result<Mapped, TimelineError>) -> OutputTimes {
    match mapped {
        Ok(Mapped::Send(times)) => times,
        other => panic!("expected a packet to send, got {other:?}"),
    }
}

#[test]
fn the_first_segment_keeps_the_stored_timestamps() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    let splice = timeline.splice(&video(90, true)).unwrap();
    assert_eq!(splice.previous_dts, None);
    assert_eq!(splice.first_dts, Timestamp::new(90, 30));
    assert_eq!(splice.shift.units, 0);
    assert_eq!(
        sent(timeline.map(&video(90, true))).dts,
        Timestamp::new(90, 30)
    );
    assert_eq!(
        sent(timeline.map(&video(91, false))).pts,
        Timestamp::new(91, 30)
    );
    // Audio frame 140 (2.987 s to 3.008 s) covers frame 90 (3 s).
    assert_eq!(
        sent(timeline.map(&audio(140))).dts,
        Timestamp::new(143_360, 48_000)
    );
}

#[test]
fn a_splice_back_in_time_continues_one_frame_later() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(300, true)).unwrap();
    for frame in 300..360 {
        sent(timeline.map(&video(frame, frame == 300)));
    }
    // Replay from frame 60: its keyframe leaves right after frame 359.
    let splice = timeline.splice(&video(60, true)).unwrap();
    assert_eq!(splice.previous_dts, Some(Timestamp::new(359, 30)));
    assert_eq!(splice.first_dts, Timestamp::new(360, 30));
    assert_eq!(splice.shift.as_nanos_floor(), Some(10_000_000_000));
    assert_eq!(
        sent(timeline.map(&video(60, true))).dts,
        Timestamp::new(360, 30)
    );
    assert_eq!(
        sent(timeline.map(&video(61, false))).dts,
        Timestamp::new(361, 30)
    );
}

#[test]
fn a_skip_forward_continues_one_frame_later() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(0, true)).unwrap();
    for frame in 0..45 {
        sent(timeline.map(&video(frame, frame == 0)));
    }
    let splice = timeline.splice(&video(600, true)).unwrap();
    assert_eq!(splice.first_dts, Timestamp::new(45, 30));
    assert_eq!(
        sent(timeline.map(&video(600, true))).dts,
        Timestamp::new(45, 30)
    );
}

#[test]
fn resuming_where_the_cursor_stopped_changes_nothing() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(0, true)).unwrap();
    for frame in 0..60 {
        sent(timeline.map(&video(frame, frame % 30 == 0)));
    }
    // Audio frames 0..=93 start before frame 60 (2 s = 96 000 samples).
    for frame in 0..=93 {
        sent(timeline.map(&audio(frame)));
    }
    let splice = timeline.splice(&video(60, true)).unwrap();
    assert_eq!(splice.shift.units, 0);
    // Frame 93 covers 2 s and was sent: it is not sent twice.
    assert_eq!(timeline.map(&audio(93)), Ok(Mapped::Skip(Skipped::Overlap)));
    assert_eq!(
        sent(timeline.map(&audio(94))).dts,
        Timestamp::new(96_256, 48_000)
    );
    assert_eq!(
        sent(timeline.map(&video(60, true))).dts,
        Timestamp::new(60, 30)
    );
}

#[test]
fn audio_moves_with_the_video_and_starts_at_the_frame_covering_the_splice() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(300, true)).unwrap();
    for frame in 300..330 {
        sent(timeline.map(&video(frame, frame == 300)));
    }
    // Back to frame 31 (1.0333 s = 49 600 samples): +299 frames, 9.9667 s.
    let splice = timeline.splice(&video(31, true)).unwrap();
    assert_eq!(splice.first_dts, Timestamp::new(330, 30));
    // Audio frame 47 ends at 49 152 samples, before the splice.
    assert_eq!(
        timeline.map(&audio(47)),
        Ok(Mapped::Skip(Skipped::BeforeSplice))
    );
    // Frame 48 (49 152 to 50 176) covers it and moves by 478 400 samples.
    assert_eq!(
        sent(timeline.map(&audio(48))).dts,
        Timestamp::new(49_152 + 478_400, 48_000)
    );
    assert_eq!(
        sent(timeline.map(&video(31, true))).pts,
        Timestamp::new(330, 30)
    );
}

#[test]
fn audio_sent_ahead_of_the_video_still_starts_within_one_frame_of_a_splice() {
    // An encoder that reorders frames hands its video over later than the
    // audio of the same moment: when the lane reconnects, the audio sent
    // runs past the video sent.
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(0, true)).unwrap();
    for frame in 0..60 {
        sent(timeline.map(&video(frame, frame % 30 == 0)));
    }
    // Audio frames 0..=96 end at 99 328 samples (2.069 s), two video
    // frames past the video sent (2 s).
    for frame in 0..=96 {
        sent(timeline.map(&audio(frame)));
    }
    // Back to frame 30 (1 s = 48 000 samples), covered by audio frame 46
    // (47 104 to 48 128). Two more frames than the video alone asks keep
    // frame 47 clear of the audio sent: 32 frames, 51 200 samples.
    let splice = timeline.splice(&video(30, true)).unwrap();
    assert_eq!(splice.shift.video_frames, 32);
    assert_eq!(splice.first_pts, Timestamp::new(62, 30));
    assert!(splice.first_dts.ticks > splice.previous_dts.unwrap().ticks);
    assert_eq!(
        sent(timeline.map(&video(30, true))).pts,
        Timestamp::new(62, 30)
    );
    // Frame 46 overlaps what was sent; frame 47 starts 128 samples after
    // the keyframe, within one AAC frame, and leaves right after it.
    assert_eq!(timeline.map(&audio(46)), Ok(Mapped::Skip(Skipped::Overlap)));
    let first = sent(timeline.map(&audio(47)));
    assert_eq!(first.pts, Timestamp::new(48_128 + 51_200, 48_000));
    assert_eq!(first.pts.ticks, 99_328, "right after the audio sent");
}

#[test]
fn b_frames_keep_pts_minus_dts_and_presentation_order() {
    // One B-frame between references: decode 0 2 1 4 3, one frame late.
    let packet = |decode: i64, present: i64, keyframe: bool| TimelinePacket {
        epoch: EPOCH,
        track: Track::Video,
        keyframe,
        pts: present,
        dts: decode - 1,
        capture_ns: 0,
    };
    let gop = |start: i64| {
        vec![
            packet(start, start, true),
            packet(start + 1, start + 2, false),
            packet(start + 2, start + 1, false),
            packet(start + 3, start + 4, false),
            packet(start + 4, start + 3, false),
        ]
    };
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    let mut presented = Vec::new();
    for start in [100, 20, 55] {
        let packets = gop(start);
        timeline.splice(&packets[0]).unwrap();
        for stored in &packets {
            let out = sent(timeline.map(stored));
            assert_eq!(out.pts.ticks - out.dts.ticks, stored.pts - stored.dts);
            presented.push(out.pts.ticks);
        }
    }
    // Three GOPs of five frames, presented 100..=114 without a hole.
    presented.sort_unstable();
    assert_eq!(presented, (100..115).collect::<Vec<_>>());
}

#[test]
fn nanosecond_video_stays_within_a_tick_of_whole_frames() {
    let layout = TimelineLayout {
        epoch: EPOCH,
        video: TrackTiming::video(1_000_000_000, FrameRate::FPS_60).unwrap(),
        audio: Vec::new(),
    };
    let at = |frame: i64| (frame * 1_000_000_000 + 30) / 60;
    let packet = |frame: i64| TimelinePacket {
        epoch: EPOCH,
        track: Track::Video,
        keyframe: true,
        pts: at(frame),
        dts: at(frame),
        capture_ns: at(frame),
    };
    let mut timeline = OutputTimeline::new(layout).unwrap();
    let mut emitted = 0_i64;
    for round in 0..1_000_i64 {
        // Splice somewhere else each round, then send 7 frames.
        let start = (round * 7_919) % 100_000;
        timeline.splice(&packet(start)).unwrap();
        for frame in start..start + 7 {
            let out = sent(timeline.map(&packet(frame)));
            let ideal = i128::from(emitted) * 1_000_000_000 / 60;
            assert!(
                (i128::from(out.dts.ticks) - ideal).abs() <= 1,
                "frame {emitted}"
            );
            emitted += 1;
        }
    }
}

#[test]
fn another_epoch_is_refused_and_leaves_the_timeline_unchanged() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(0, true)).unwrap();
    sent(timeline.map(&video(0, true)));
    let before = timeline.clone();
    let foreign = TimelinePacket {
        epoch: EPOCH + 1,
        ..video(30, true)
    };
    let refusal = TimelineError::EpochMismatch {
        connection: EPOCH,
        packet: EPOCH + 1,
    };
    assert_eq!(timeline.splice(&foreign), Err(refusal));
    assert_eq!(timeline.map(&foreign), Err(refusal));
    assert_eq!(timeline, before);
}

#[test]
fn malformed_feeds_are_refused() {
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    assert_eq!(timeline.map(&video(0, true)), Err(TimelineError::NoSegment));
    assert_eq!(
        timeline.splice(&video(3, false)),
        Err(TimelineError::NotAVideoKeyframe)
    );
    assert_eq!(
        timeline.splice(&audio(3)),
        Err(TimelineError::NotAVideoKeyframe)
    );
    timeline.splice(&video(30, true)).unwrap();
    assert_eq!(
        timeline.map(&video(29, false)),
        Ok(Mapped::Skip(Skipped::BeforeSplice))
    );
    assert_eq!(
        timeline.map(&video(31, false)),
        Err(TimelineError::MissingKeyframe)
    );
    sent(timeline.map(&video(30, true)));
    assert_eq!(
        timeline.map(&video(30, true)),
        Err(TimelineError::OutOfOrder)
    );
    sent(timeline.map(&audio(47)));
    assert_eq!(timeline.map(&audio(47)), Err(TimelineError::OutOfOrder));
    let stray = TimelinePacket {
        track: Track::Audio(1),
        ..audio(48)
    };
    assert_eq!(timeline.map(&stray), Err(TimelineError::UnknownTrack));
}

#[test]
fn timings_and_overflow_are_checked() {
    assert_eq!(TrackTiming::new(0, 1, 1), Err(TimelineError::InvalidTiming));
    assert_eq!(
        TrackTiming::new(30, 0, 1),
        Err(TimelineError::InvalidTiming)
    );
    assert_eq!(
        TrackTiming::new(30, 1, 0),
        Err(TimelineError::InvalidTiming)
    );
    // A 1/60 s frame is shorter than a 1/30 s tick.
    assert_eq!(
        TrackTiming::video(30, FrameRate::FPS_60),
        Err(TimelineError::InvalidTiming)
    );
    assert!(TrackTiming::video(60, FrameRate::FPS_60).is_ok());

    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&video(i64::MAX, true)).unwrap();
    sent(timeline.map(&video(i64::MAX, true)));
    // The next keyframe would leave one tick after i64::MAX.
    assert_eq!(
        timeline.splice(&video(0, true)),
        Err(TimelineError::Overflow)
    );
}

#[test]
fn a_cut_inside_a_b_frame_gop_keeps_presentation_monotonic() {
    let packet = |decode: i64, present: i64, keyframe: bool| TimelinePacket {
        epoch: EPOCH,
        track: Track::Video,
        keyframe,
        pts: present,
        dts: decode - 1,
        capture_ns: 0,
    };
    let mut timeline = OutputTimeline::new(layout()).unwrap();
    timeline.splice(&packet(100, 100, true)).unwrap();
    sent(timeline.map(&packet(100, 100, true)));
    // The P-frame shown at 102 leaves; the B-frame shown at 101 does not.
    let cut = sent(timeline.map(&packet(101, 102, false)));
    assert_eq!((cut.dts.ticks, cut.pts.ticks), (100, 102));
    // The next keyframe shows after 102, so its DTS skips one frame.
    let splice = timeline.splice(&packet(20, 20, true)).unwrap();
    assert_eq!(splice.shift.video_frames, 83);
    assert_eq!(splice.first_dts, Timestamp::new(102, 30));
    assert_eq!(splice.first_pts, Timestamp::new(103, 30));
    let mut last_dts = cut.dts.ticks;
    for (decode, present) in [(20, 20), (21, 22), (22, 21), (23, 24), (24, 23)] {
        let out = sent(timeline.map(&packet(decode, present, decode == 20)));
        assert!(out.dts.ticks > last_dts);
        assert!(out.pts.ticks > cut.pts.ticks);
        assert_eq!(out.pts.ticks - out.dts.ticks, present - (decode - 1));
        last_dts = out.dts.ticks;
    }
}

#[test]
fn packets_from_timestamps_keep_their_ticks_or_are_refused() {
    let layout = layout();
    let video = TimelinePacket::from_timestamps(
        &layout,
        EPOCH,
        Track::Video,
        true,
        Timestamp::new(31, 30),
        Timestamp::new(30, 30),
        Timestamp::from_nanos(5),
    );
    assert_eq!(
        video,
        Ok(TimelinePacket {
            epoch: EPOCH,
            track: Track::Video,
            keyframe: true,
            pts: 31,
            dts: 30,
            capture_ns: 5,
        })
    );
    let at = Timestamp::new(1_024, 48_000);
    let audio = TimelinePacket::from_timestamps(
        &layout,
        EPOCH,
        Track::Audio(0),
        true,
        at,
        at,
        Timestamp::new(3, 1_000),
    )
    .unwrap();
    assert_eq!(
        (audio.pts, audio.dts, audio.capture_ns),
        (1_024, 1_024, 3_000_000)
    );
    // Another time base would need rounding: refused, PTS or DTS.
    let refuse = |pts: Timestamp, dts: Timestamp, track: Track, capture: Timestamp| {
        TimelinePacket::from_timestamps(&layout, EPOCH, track, false, pts, dts, capture)
    };
    let zero = Timestamp::from_nanos(0);
    assert_eq!(
        refuse(
            Timestamp::new(31, 1_000),
            Timestamp::new(30, 30),
            Track::Video,
            zero
        ),
        Err(TimelineError::TimeBase)
    );
    assert_eq!(
        refuse(
            Timestamp::new(31, 30),
            Timestamp::new(30, 90_000),
            Track::Video,
            zero
        ),
        Err(TimelineError::TimeBase)
    );
    assert_eq!(
        refuse(at, at, Track::Audio(1), zero),
        Err(TimelineError::UnknownTrack)
    );
    assert_eq!(
        refuse(at, at, Track::Audio(0), Timestamp::new(i64::MAX, 1)),
        Err(TimelineError::Overflow)
    );
}
