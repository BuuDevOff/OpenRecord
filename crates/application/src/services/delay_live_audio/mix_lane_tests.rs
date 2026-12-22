//! Offline audio tests of the mixing lane: time-marked delayed and live
//! parts through exact PCM codecs, checked sample by sample.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bytes::Bytes;
use openrecord_domain::audio_routing::InputId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;

use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use crate::services::delay_controller::guarded::GuardedLane;
use crate::services::delay_controller::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use crate::services::delay_controller::store_source::StorePacket;

use super::fakes::{
    delayed_marker, live_index, live_marker, live_sample, permit, sample_start_ns, stored,
    timed_samples, ClockFeed, LaneEvent, PcmCodecs, RecLane, FORMAT, FRAME_NS, MIXED,
};
use super::mix_lane::{LiveMixError, LiveMixLane, MixFormat};

const MARGIN: Duration = Duration::from_millis(20);
const MARGIN_NS: i64 = 20_000_000;
const DELAY_NS: i64 = 30_000_000_000;
/// The first stored frame, at 100 s.
const P0: i64 = 100 * 48_000;

fn capture_of(pts: i64) -> i64 {
    Timestamp::new(pts, 48_000).as_nanos().unwrap()
}

fn lane(codecs: &PcmCodecs, feed: &ClockFeed) -> LiveMixLane<RecLane> {
    LiveMixLane::new(
        RecLane::default(),
        permit(),
        MIXED,
        FORMAT,
        Box::new(codecs.clone()),
        Box::new(feed.clone()),
        MARGIN,
    )
    .unwrap()
}

/// Send stored frames `first..first + count` of a segment starting at
/// `start` (in samples), each played `delay_ns` after its capture.
fn play(
    lane: &mut impl DelayLane<StorePacket>,
    start: i64,
    frames: std::ops::Range<i64>,
    delay_ns: i64,
) {
    for k in frames {
        let pts = start + k * 1024;
        let capture = capture_of(pts);
        lane.send(
            stored(pts, delayed_marker),
            Content::Delayed,
            capture,
            capture + delay_ns,
        )
        .unwrap();
    }
}

/// Check every sample at or after `origin` of `samples` until `end`: the
/// left channel holds the delayed part of that very time, the right one
/// the live part read from `live_first` on, with nothing skipped or
/// repeated.
fn assert_aligned(samples: &[(i64, f32, f32)], origin: i64, end: i64, live_first: i64) {
    let mut checked = 0;
    for &(t, left, right) in samples {
        if t < origin || t >= end {
            continue;
        }
        assert_eq!(left, delayed_marker(t), "delayed part at {t}");
        assert_eq!(
            right,
            live_marker(live_first + t - origin),
            "live part at {t}"
        );
        checked += 1;
    }
    assert_eq!(
        checked,
        end - origin,
        "every sample of the span is there once"
    );
}

#[test]
fn mixes_the_live_part_into_the_delayed_part_at_the_stored_times() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..40, DELAY_NS);

    let mixed = lane.inner().mixed();
    assert_eq!(mixed.len(), 40);
    for (k, packet) in mixed.iter().enumerate() {
        assert_eq!(
            packet.pts,
            Timestamp::new(P0 + i64::try_from(k).unwrap() * 1024, 48_000)
        );
        assert_eq!(packet.dts, packet.pts);
    }
    let live_first = live_sample(capture_of(P0) + DELAY_NS - MARGIN_NS);
    assert_aligned(&timed_samples(&mixed), P0, P0 + 40 * 1024, live_first);
    let counts = lane.counts();
    assert_eq!(counts.mixed_frames, 40);
    assert_eq!(counts.live_short_frames, 0);
    // Each packet keeps its frame's capture time and content.
    for event in &lane.inner().events {
        if let LaneEvent::Send {
            packet,
            capture_ns,
            content,
            ..
        } = event
        {
            let after = packet.pts.ticks - P0;
            assert_eq!(*capture_ns, capture_of(P0) + sample_start_ns(after));
            assert_eq!(*content, Content::Delayed);
        }
    }
}

#[test]
fn live_reads_follow_one_another_with_no_gap_and_no_overlap() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    // Sent in bursts: the live part follows the stored times, not the
    // moments the frames happen to be sent.
    for k in 0..30_i64 {
        let pts = P0 + k * 1024;
        let capture = capture_of(pts);
        let jitter = (k % 4) * 7_000_000;
        lane.send(
            stored(pts, delayed_marker),
            Content::Delayed,
            capture,
            capture + DELAY_NS + jitter,
        )
        .unwrap();
    }
    let reads = feed.reads.lock().unwrap().clone();
    assert_eq!(reads.len(), 30);
    let origin = live_sample(capture_of(P0) + DELAY_NS - MARGIN_NS);
    for (k, from) in reads.iter().enumerate() {
        let sample = origin + i64::try_from(k).unwrap() * 1024;
        assert_eq!(*from, sample_start_ns(sample), "read {k}");
        assert_eq!(live_index(*from), sample, "read {k} names its sample");
    }
}

#[test]
fn an_encoder_delay_keeps_the_delayed_part_on_its_time() {
    // 1500 priming samples: the first packet is priming only and goes,
    // the second starts 476 samples early.
    let codecs = PcmCodecs::new(1500);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..40, DELAY_NS);
    lane.splice(Segment::Delayed);

    let mixed = lane.inner().mixed();
    assert_eq!(lane.counts().priming_dropped, 1);
    assert!(mixed[0].pts.ticks + 1024 > P0);
    assert!(mixed[0].pts.ticks < P0);
    let samples = timed_samples(&mixed);
    let live_first = live_sample(capture_of(P0) + DELAY_NS - MARGIN_NS);
    // A/V offset 0: every sample of the 40 frames is at its own time.
    assert_aligned(&samples, P0, P0 + 40 * 1024, live_first);
    // Timestamps go on one frame at a time.
    for pair in mixed.windows(2) {
        assert_eq!(pair[1].pts.ticks - pair[0].pts.ticks, 1024);
    }
}

#[test]
fn a_splice_flushes_the_segment_before_it_and_starts_the_next_afresh() {
    let codecs = PcmCodecs::new(1500);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..10, DELAY_NS);
    lane.splice(Segment::Delayed);
    // An Instant Skip: 500 frames later, played 10 s later than before.
    let p1 = P0 + 500 * 1024;
    play(&mut lane, p1, 0..10, DELAY_NS - 10_000_000_000);
    lane.splice(Segment::Delayed);

    let events = &lane.inner().events;
    let splices: Vec<usize> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| matches!(e, LaneEvent::Splice(_)).then_some(i))
        .collect();
    assert_eq!(splices.len(), 2);
    let before: Vec<EncodedPacket> = events[..splices[0]]
        .iter()
        .filter_map(|e| match e {
            LaneEvent::Send { packet, .. } => Some(packet.clone()),
            _ => None,
        })
        .collect();
    let after: Vec<EncodedPacket> = events[splices[0]..splices[1]]
        .iter()
        .filter_map(|e| match e {
            LaneEvent::Send { packet, .. } => Some(packet.clone()),
            _ => None,
        })
        .collect();
    // Every sample of the first segment left before the splice.
    let first_live = live_sample(capture_of(P0) + DELAY_NS - MARGIN_NS);
    assert_aligned(&timed_samples(&before), P0, P0 + 10 * 1024, first_live);
    // The second segment has its own origin, in the stored and the live
    // time alike.
    assert!(after.iter().all(|p| p.pts.ticks + 1024 > p1));
    let second_live = live_sample(capture_of(p1) + DELAY_NS - 10_000_000_000 - MARGIN_NS);
    assert_aligned(&timed_samples(&after), p1, p1 + 10 * 1024, second_live);
    // One encoder to read the header, then one per segment.
    assert_eq!(codecs.log.encoders.load(Ordering::SeqCst), 3);
}

#[test]
fn a_full_lane_keeps_the_mixed_packets_in_order_and_hands_back_the_next_frame() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    lane.inner_mut().full = true;
    let capture = capture_of(P0);
    lane.send(
        stored(P0, delayed_marker),
        Content::Delayed,
        capture,
        capture + DELAY_NS,
    )
    .unwrap();
    assert_eq!(lane.counts().mixed_frames, 1);
    let second = P0 + 1024;
    let refused = lane
        .send(
            stored(second, delayed_marker),
            Content::Delayed,
            capture_of(second),
            capture_of(second) + DELAY_NS,
        )
        .unwrap_err();
    assert_eq!(refused.1, LaneRefusal::Full);
    assert_eq!(refused.0.packet.pts.ticks, second);
    // Handed back untouched: not decoded, not mixed.
    assert_eq!(lane.counts().mixed_frames, 1);
    assert_eq!(codecs.log.decoded.load(Ordering::SeqCst), 1);

    lane.inner_mut().full = false;
    lane.send(
        refused.0,
        Content::Delayed,
        capture_of(second),
        capture_of(second) + DELAY_NS,
    )
    .unwrap();
    let mixed = lane.inner().mixed();
    let live_first = live_sample(capture + DELAY_NS - MARGIN_NS);
    assert_aligned(&timed_samples(&mixed), P0, P0 + 2048, live_first);
}

#[test]
fn video_and_other_tracks_pass_untouched() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    let video = StorePacket {
        track: 0,
        packet: EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from_static(b"\0\0\0\x01video"),
            pts: Timestamp::new(6000, 60),
            dts: Timestamp::new(6000, 60),
            is_keyframe: true,
        },
        origin: None,
    };
    let mut vod = stored(P0, delayed_marker);
    vod.track = 2;
    lane.send(video, Content::Delayed, 1, DELAY_NS + 1).unwrap();
    lane.send(vod.clone(), Content::Delayed, 2, DELAY_NS + 2)
        .unwrap();
    assert_eq!(codecs.log.decoded.load(Ordering::SeqCst), 0);
    let sent: Vec<(usize, Bytes)> = lane
        .inner()
        .events
        .iter()
        .filter_map(|e| match e {
            LaneEvent::Send { track, packet, .. } => Some((*track, packet.data.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        vec![
            (0, Bytes::from_static(b"\0\0\0\x01video")),
            (2, vod.packet.data)
        ]
    );
}

#[test]
fn a_frame_that_does_not_decode_is_mixed_as_silence_and_the_live_part_goes_on() {
    let mut codecs = PcmCodecs::new(0);
    let bad = P0 + 5 * 1024;
    codecs.bad_frame = Some(delayed_marker(bad));
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..10, DELAY_NS);
    assert_eq!(lane.counts().decode_failures, 1);
    let live_first = live_sample(capture_of(P0) + DELAY_NS - MARGIN_NS);
    for (t, left, right) in timed_samples(&lane.inner().mixed()) {
        let expected = if (bad..bad + 1024).contains(&t) {
            0.0
        } else {
            delayed_marker(t)
        };
        assert_eq!(left, expected, "delayed part at {t}");
        assert_eq!(right, live_marker(live_first + t - P0), "live part at {t}");
    }
}

#[test]
fn live_samples_not_there_yet_are_left_silent_and_counted() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let live_origin = capture_of(P0) + DELAY_NS - MARGIN_NS;
    feed.held_until_ns
        .store(live_origin + 3 * FRAME_NS, Ordering::SeqCst);
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..6, DELAY_NS);
    let counts = lane.counts();
    assert_eq!(counts.mixed_frames, 6);
    assert_eq!(counts.live_short_frames, 3);
    let held = live_index(live_origin + 3 * FRAME_NS);
    let live_first = live_sample(live_origin);
    for (t, left, right) in timed_samples(&lane.inner().mixed()) {
        assert_eq!(left, delayed_marker(t));
        let index = live_first + t - P0;
        let expected = if index < held {
            live_marker(index)
        } else {
            0.0
        };
        assert_eq!(right, expected, "live part at {t}");
    }
}

#[test]
fn a_failing_encoder_refuses_the_frame_and_the_next_one_opens_a_new_segment() {
    let mut codecs = PcmCodecs::new(0);
    codecs.fail_feed_at = Some(3);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    play(&mut lane, P0, 0..2, DELAY_NS);
    let third = P0 + 2 * 1024;
    let refused = lane
        .send(
            stored(third, delayed_marker),
            Content::Delayed,
            capture_of(third),
            capture_of(third) + DELAY_NS,
        )
        .unwrap_err();
    assert_eq!(refused.1, LaneRefusal::Refused);
    assert_eq!(lane.counts().encoder_failures, 1);
    play(&mut lane, P0, 3..5, DELAY_NS);
    assert_eq!(codecs.log.encoders.load(Ordering::SeqCst), 3);
    assert_eq!(lane.inner().mixed().len(), 4);
}

#[test]
fn an_encoder_with_another_configuration_record_is_refused() {
    let mut codecs = PcmCodecs::new(0);
    codecs.later_header = Some(Bytes::from_static(b"other"));
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    assert_eq!(lane.sequence_header(), Some(&Bytes::from_static(b"asc")));
    let refused = lane
        .send(
            stored(P0, delayed_marker),
            Content::Delayed,
            capture_of(P0),
            capture_of(P0) + DELAY_NS,
        )
        .unwrap_err();
    assert_eq!(refused.1, LaneRefusal::Refused);
    assert!(lane.inner().mixed().is_empty());
}

#[test]
fn the_lane_takes_only_a_live_mix_of_the_permitted_inputs_in_its_format() {
    let codecs = PcmCodecs::new(0);
    let build = |feed: ClockFeed, format: MixFormat| {
        LiveMixLane::new(
            RecLane::default(),
            permit(),
            MIXED,
            format,
            Box::new(codecs.clone()),
            Box::new(feed),
            MARGIN,
        )
        .map(|_| ())
    };
    let mut more = ClockFeed::new();
    more.inputs = BTreeSet::from([super::fakes::MIC, InputId::from_raw(8)]);
    assert_eq!(build(more, FORMAT), Err(LiveMixError::InputsNotPermitted));
    let mut other = ClockFeed::new();
    other.inputs = BTreeSet::from([InputId::from_raw(8)]);
    assert_eq!(build(other, FORMAT), Err(LiveMixError::InputsNotPermitted));
    let mut rate = ClockFeed::new();
    rate.rate = 44_100;
    assert_eq!(build(rate, FORMAT), Err(LiveMixError::Mismatch));
    let surround = MixFormat {
        channels: 6,
        ..FORMAT
    };
    assert_eq!(build(ClockFeed::new(), surround), Err(LiveMixError::Format));
    let mono = MixFormat {
        channels: 1,
        ..FORMAT
    };
    // The encoder is stereo.
    let mut mono_feed = ClockFeed::new();
    mono_feed.channels = 1;
    assert_eq!(build(mono_feed, mono), Err(LiveMixError::Mismatch));
    assert_eq!(build(ClockFeed::new(), FORMAT), Ok(()));
}

#[test]
fn slate_suspend_and_end_reach_the_lane_and_close_the_segment() {
    let codecs = PcmCodecs::new(0);
    let feed = ClockFeed::new();
    let mut lane = lane(&codecs, &feed);
    let change = ProtectionChange::Raise(StreamDelay::from_seconds(60).unwrap());
    lane.protect(change);
    play(&mut lane, P0, 0..2, DELAY_NS);
    lane.slate(5);
    play(&mut lane, P0, 2..3, DELAY_NS);
    lane.suspend();
    play(&mut lane, P0, 3..4, DELAY_NS);
    lane.end();
    lane.splice(Segment::Slate);
    let kinds: Vec<String> = lane
        .inner()
        .events
        .iter()
        .map(|e| match e {
            LaneEvent::Protect(change) => format!("protect {change:?}"),
            LaneEvent::Splice(segment) => format!("splice {segment:?}"),
            LaneEvent::Send { .. } => "send".into(),
            LaneEvent::Slate(until) => format!("slate {until}"),
            LaneEvent::Suspend => "suspend".into(),
            LaneEvent::End => "end".into(),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            &format!("protect {change:?}"),
            "send",
            "send",
            "slate 5",
            "send",
            "suspend",
            "send",
            "end",
            "splice Slate"
        ]
    );
    // A new segment after each: one encoder for the header, three more.
    assert_eq!(codecs.log.encoders.load(Ordering::SeqCst), 4);
}

/// Behind the leak guard, no delayed sample reaches the mix early: a
/// frame captured less than the delay ago is refused before it is
/// decoded, and every mixed packet sent holds only delayed content at
/// least the delay old.
#[test]
fn behind_the_leak_guard_no_delayed_sample_is_mixed_early() {
    let codecs = PcmCodecs::new(1500);
    let feed = ClockFeed::new();
    let mut guarded = GuardedLane::new(lane(&codecs, &feed));
    let delay = StreamDelay::from_seconds(30).unwrap();
    guarded.protect(ProtectionChange::Activate {
        boundary_ns: capture_of(P0),
        delay,
    });
    let mut refused = 0;
    let mut decoded_before = 0;
    for k in 0..200_i64 {
        let pts = P0 + k * 1024;
        let capture = capture_of(pts);
        // The scheduler sends some frames up to 2 s early.
        let early = if k % 3 == 0 { 2_000_000_000 - k } else { 0 };
        let now = capture + DELAY_NS - early;
        match guarded.send(stored(pts, delayed_marker), Content::Delayed, capture, now) {
            Ok(()) => {}
            Err((_, LaneRefusal::Refused)) => {
                refused += 1;
                // Not decoded: the guard stopped it first.
                assert_eq!(codecs.log.decoded.load(Ordering::SeqCst), decoded_before);
                continue;
            }
            Err((_, LaneRefusal::Full)) => unreachable!("the lane is never full"),
        }
        decoded_before = codecs.log.decoded.load(Ordering::SeqCst);
    }
    assert_eq!(refused, 67);
    for event in &guarded.inner().inner().events {
        let LaneEvent::Send { packet, now_ns, .. } = event else {
            continue;
        };
        for (t, left, _) in timed_samples(std::slice::from_ref(packet)) {
            assert!([0.0, delayed_marker(t)].contains(&left), "sample at {t}");
            if left != 0.0 {
                // The guard clears a stored frame by its capture time,
                // the time of its first sample.
                let frame = P0 + (t - P0).div_euclid(1024) * 1024;
                let held = capture_of(frame) + DELAY_NS;
                assert!(held <= *now_ns, "delayed sample at {t} sent early");
            }
        }
    }
}
