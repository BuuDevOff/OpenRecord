//! A recording reads the stream's packets when it can (ADR-0090,
//! ADR-0246) and gets an encoder of its own, with every reason, when not.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use crossbeam_channel::bounded;
use openrecord_media_core::FrameRate;

use super::tests::{block_on, collect, feed, indexes, profile, FakePort, RECORDING, STREAM};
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
fn a_recording_that_asks_nothing_of_its_own_shares_a_switching_encoder() {
    let stream = profile("program", STREAM);
    let recording = same_as_stream(Container::FMp4);
    let encode = recording_encode(&stream, &recording, true);
    assert_eq!(encode, RecordingEncode::SharesStream);
    assert!(encode.shares());
    assert_eq!(encode.profile(&stream, &recording), stream);
    // What it fixes to the stream's own settings changes nothing.
    let pinned = RecordingVideo {
        codec: Some(VideoCodec::H264),
        size: Some((1, 1)),
        frame_rate: Some(FrameRate::FPS_30),
        ..recording
    };
    assert!(recording_encode(&stream, &pinned, true).shares());
}

#[test]
fn an_encoder_that_cannot_switch_shares_only_at_the_recordings_own_rate() {
    let stream = profile("program", STREAM);
    let recording = same_as_stream(Container::Mkv);
    assert_eq!(
        recording_encode(&stream, &recording, false),
        RecordingEncode::OwnEncoder(vec![SharingMismatch::FixedRate])
    );
    let at_the_streams_rate = RecordingVideo {
        rate_control: STREAM,
        ..recording
    };
    assert!(recording_encode(&stream, &at_the_streams_rate, false).shares());
}

#[test]
fn a_recording_that_asks_for_other_settings_gets_its_own_encoder_and_every_reason() {
    let stream = profile("program", STREAM);
    let recording = RecordingVideo {
        source: "camera".into(),
        container: Container::FMp4,
        codec: Some(VideoCodec::Hevc),
        size: Some((3840, 2160)),
        frame_rate: Some(FrameRate::FPS_60),
        rate_control: RECORDING,
    };
    let encode = recording_encode(&stream, &recording, true);
    let RecordingEncode::OwnEncoder(reasons) = &encode else {
        panic!("{encode:?}");
    };
    assert_eq!(
        reasons,
        &[
            SharingMismatch::Source,
            SharingMismatch::Codec {
                stream: VideoCodec::H264,
                recording: VideoCodec::Hevc,
            },
            SharingMismatch::Size {
                stream: (1, 1),
                recording: (3840, 2160),
            },
            SharingMismatch::FrameRate {
                stream: FrameRate::FPS_30,
                recording: FrameRate::FPS_60,
            },
        ]
    );
    assert_eq!(
        reasons[2].to_string(),
        "it asks for 3840x2160, the stream sends 1x1"
    );
    // Its own encoder: what it asked for, the stream's GOP and preset.
    let own = encode.profile(&stream, &recording);
    assert_eq!(own.source, "camera");
    assert_eq!(own.codec, VideoCodec::Hevc);
    assert_eq!((own.width, own.height), (3840, 2160));
    assert_eq!(own.frame_rate, FrameRate::FPS_60);
    assert_eq!(own.rate_control, RECORDING);
    assert_eq!((own.gop, own.preset), (stream.gop, stream.preset));
    assert_eq!(own, recording.own_profile(&stream));
}

#[test]
fn a_container_that_refuses_the_streams_codec_needs_an_encoder_of_its_own() {
    let stream = profile("program", STREAM);
    let encode = recording_encode(&stream, &same_as_stream(Container::WebM), true);
    let RecordingEncode::OwnEncoder(reasons) = encode else {
        panic!("H.264 does not go into WebM");
    };
    let [SharingMismatch::Container(refused)] = reasons.as_slice() else {
        panic!("{reasons:?}");
    };
    assert_eq!(refused.container, Container::WebM);
    assert_eq!(refused.codec, Codec::Video(VideoCodec::H264));
    assert!(reasons[0].to_string().starts_with("its container refuses:"));
}

#[test]
fn the_hub_runs_one_encoder_for_a_sharing_recording_and_two_otherwise() {
    let stream = profile("program", STREAM);
    for (recording, encoders) in [
        (same_as_stream(Container::FMp4), 1),
        (
            RecordingVideo {
                codec: Some(VideoCodec::Hevc),
                ..same_as_stream(Container::FMp4)
            },
            2,
        ),
    ] {
        let port = Arc::new(FakePort::default());
        let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
        let (stream_input, stream_frames) = bounded(64);
        let (record_input, record_frames) = bounded(64);
        let live =
            block_on(hub.subscribe(stream.clone(), Delivery::Lossy, 64, || Ok(stream_frames)))
                .unwrap();
        let encode = recording_encode(&stream, &recording, true);
        let file = block_on(hub.subscribe(
            encode.profile(&stream, &recording),
            Delivery::Reliable,
            64,
            || Ok(record_frames),
        ))
        .unwrap();
        assert_eq!(file.shared, encode.shares());
        assert_eq!(port.opened.load(Ordering::SeqCst), encoders);
        assert_eq!(hub.active_encoders(), encoders);
        feed(&stream_input, 0..20);
        if !encode.shares() {
            // An encoder of its own reads the pictures through its own
            // input; a shared one never opened it.
            feed(&record_input, 0..20);
        }
        drop((stream_input, record_input));
        let streamed = collect(&live.packets);
        let recorded = collect(&file.packets);
        assert_eq!(indexes(&streamed), (0..20).collect::<Vec<_>>());
        assert_eq!(indexes(&recorded), indexes(&streamed));
        if encode.shares() {
            // One encode: the file holds the bytes the stream sent.
            for (a, b) in streamed.iter().zip(&recorded) {
                assert_eq!(a.data.as_ptr(), b.data.as_ptr());
            }
        }
    }
}
