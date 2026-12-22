//! Where a recording runs next to the stream's encode, and what the
//! Record control says of it while live (ADR-0262).

use openrecord_media_core::FrameRate;

use super::tests::{profile, RECORDING, STREAM};
use super::*;
use crate::ports::muxing::{Codec, Container};

/// A recording of the program that leaves every setting to the stream.
fn same_as_stream(container: Container) -> RecordingVideo {
    RecordingVideo {
        source: "program".into(),
        container,
        codec: None,
        size: None,
        frame_rate: None,
        rate_control: RECORDING,
    }
}

#[test]
fn a_recording_that_can_share_runs_on_the_program_and_says_so_while_live() {
    let stream = profile("program", STREAM);
    for container in [Container::FMp4, Container::Mkv] {
        let placement = place_recording(&stream, &same_as_stream(container), true);
        assert_eq!(placement, RecordingPlacement::Program, "{container}");
        assert!(placement.on_program());
        assert_eq!(placement.live_note().as_deref(), Some(ON_STREAM_ENCODER));
    }
    // At the stream's own rate an encoder that cannot switch shares too.
    let at_the_streams_rate = RecordingVideo {
        rate_control: STREAM,
        ..same_as_stream(Container::FMp4)
    };
    assert!(place_recording(&stream, &at_the_streams_rate, false).on_program());
}

#[test]
fn an_encoder_that_cannot_switch_gives_the_recording_its_own_and_says_why() {
    let stream = profile("program", STREAM);
    let placement = place_recording(&stream, &same_as_stream(Container::FMp4), false);
    assert_eq!(
        placement,
        RecordingPlacement::OwnEncoder(vec![SharingMismatch::FixedRate])
    );
    assert!(!placement.on_program());
    assert_eq!(
        placement.live_note().as_deref(),
        Some(
            "Recording on an encoder of its own: \
             the stream's encoder cannot change its rate while it runs."
        )
    );
}

#[test]
fn every_reason_for_an_encoder_of_its_own_is_named() {
    let stream = profile("program", STREAM);
    let recording = RecordingVideo {
        source: "camera".into(),
        codec: Some(VideoCodec::Hevc),
        size: Some((3840, 2160)),
        frame_rate: Some(FrameRate::FPS_60),
        ..same_as_stream(Container::FMp4)
    };
    let placement = place_recording(&stream, &recording, false);
    let RecordingPlacement::OwnEncoder(reasons) = &placement else {
        panic!("{placement:?}");
    };
    assert_eq!(reasons.len(), 5, "{reasons:?}");
    assert_eq!(
        placement.live_note().as_deref(),
        Some(
            "Recording on an encoder of its own: \
             it records another picture than the stream; \
             it uses another codec than the stream; \
             it uses another size than the stream; \
             it uses another frame rate than the stream; \
             the stream's encoder cannot change its rate while it runs."
        )
    );
}

#[test]
fn a_container_that_refuses_the_codec_of_both_encoders_is_refused() {
    let stream = profile("program", STREAM);
    // H.264 goes neither into WebM from the stream's encoder nor from one
    // of its own that makes the same codec.
    let placement = place_recording(&stream, &same_as_stream(Container::WebM), true);
    let RecordingPlacement::Refused(refused) = &placement else {
        panic!("{placement:?}");
    };
    assert_eq!(refused.container, Container::WebM);
    assert_eq!(refused.codec, Codec::Video(VideoCodec::H264));
    assert_eq!(placement.live_note(), None);
    // An encoder of its own in a codec WebM takes cures it.
    let av1 = RecordingVideo {
        codec: Some(VideoCodec::Av1),
        ..same_as_stream(Container::WebM)
    };
    let placement = place_recording(&stream, &av1, true);
    let RecordingPlacement::OwnEncoder(reasons) = &placement else {
        panic!("{placement:?}");
    };
    assert_eq!(
        reasons.iter().map(mismatch_words).collect::<Vec<_>>(),
        [
            "it uses another codec than the stream",
            "its file type cannot hold the stream's video"
        ]
    );
}
