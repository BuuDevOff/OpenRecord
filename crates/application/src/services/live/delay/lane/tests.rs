//! One delayed lane over a real store: which tracks it can time, the audio
//! that covers a splice, and the slate looped on the connection.

use std::sync::Arc;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, PixelFormat, Timestamp};

use super::*;
use crate::ports::encoding::{
    AudioEncoderConfig, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use crate::ports::streaming::Track as StreamTrack;
use crate::services::delay_controller::store_source::StoreSource;
use crate::services::delay_controller::{DelaySource, SourceRead, SourceReader};
use crate::services::delay_multistream::test_support::{FakeLane, Format, Program, Received};
use crate::services::delay_protection::slate::{SilentAudio, SlateVideo};
use crate::services::packet_store::{MemoryMedium, StoreSettings};

const CAPACITY: u64 = 16 * 1024 * 1024;

fn program() -> Program {
    Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default())
}

#[test]
fn the_layout_counts_the_video_in_its_stored_time_base_and_the_audio_in_its_timescale() {
    let program = program();
    let layout = timeline_layout(program.epoch, 30, &Format::DEFAULT.tracks()).expect("layout");
    assert_eq!(layout, Format::DEFAULT.layout(program.epoch, 1));
}

#[test]
fn a_stream_with_pcm_or_no_video_first_cannot_be_timed_and_one_with_opus_can() {
    let program = program();
    let mut tracks = Format::DEFAULT.tracks();
    let mut with = |codec, frame_samples| {
        if let TrackConfig::Audio(audio) = &mut tracks[1] {
            audio.codec = codec;
            audio.frame_samples = frame_samples;
        }
        timeline_layout(program.epoch, 30, &tracks)
    };
    assert!(with(AudioCodec::Flac, 4_096).is_none());
    // WebRTC destinations take Opus, in frames of 20 ms.
    let opus = with(AudioCodec::Opus, 960).expect("timed");
    assert_eq!(
        opus.audio,
        [TrackTiming::new(48_000, 960, 48_000).expect("20 ms")]
    );
    let mut reversed = Format::DEFAULT.tracks();
    reversed.reverse();
    assert!(timeline_layout(program.epoch, 30, &reversed).is_none());
}

/// A lane over `program` at the clock's time.
fn lane(program: &Program, now: i64) -> (StreamLane<Arc<FakeLane>>, Arc<FakeLane>) {
    let shown = Arc::new(FakeLane::default());
    let clock = ManualMediaClock::new();
    clock.set(Timestamp::from_nanos(now)).expect("time");
    let lane = StreamLane::new(Arc::clone(&shown), program.store.clone(), Arc::new(clock));
    (lane, shown)
}

/// Send `lane` everything stored from the keyframe of video frame `frame`.
fn play_from(program: &Program, lane: &mut StreamLane<Arc<FakeLane>>, frame: i64, now: i64) {
    let source = StoreSource::new(program.store.clone());
    let key = source
        .keyframe_at_or_before(program.video_capture(frame), None)
        .expect("a keyframe");
    let mut reader = source.open_reader().expect("a reader");
    reader.seek(&key);
    lane.splice(Segment::Delayed);
    while let SourceRead::Item(item) = reader.next().expect("held") {
        lane.send(item.packet, Content::Delayed, item.capture_ns, now)
            .expect("sent");
    }
}

#[test]
fn a_segment_starts_at_its_keyframe_with_the_audio_that_covers_it_right_after() {
    let mut program = program();
    let mut now = 0;
    for _ in 0..(3 * Format::DEFAULT.gop) {
        now = program.step();
    }
    let (mut lane, shown) = lane(&program, now);
    play_from(&program, &mut lane, 30, now);
    let received = shown.received();
    assert_eq!(received[0].content, (0, 30), "the keyframe first");
    // Frame 30 plays at 1 s: AAC frame 46 covers it, and was stored before.
    assert_eq!(received[1].content, (1, 46));
    let audio: Vec<i64> = received
        .iter()
        .filter(|got| got.content.0 == 1)
        .map(|got| got.content.1)
        .collect();
    let expected: Vec<i64> = (46..).take(audio.len()).collect();
    assert_eq!(audio, expected, "each audio frame once, in order");

    // Again from the first keyframe, as a Replay Loop: the times go on.
    play_from(&program, &mut lane, 0, now);
    assert_eq!(shown.rejected(), 0);
    let times: Vec<i64> = shown
        .received()
        .iter()
        .filter(|got| got.content.0 == 0)
        .map(|got| got.dts.ticks)
        .collect();
    let steps: Vec<i64> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(steps.iter().all(|step| *step == 1), "one frame at a time");
}

#[test]
fn a_packet_without_a_stored_capture_time_is_refused_while_protected() {
    let mut program = program();
    let now = program.step();
    let (mut lane, shown) = lane(&program, now);
    lane.protect(ProtectionChange::Activate {
        boundary_ns: 0,
        delay: StreamDelay::from_seconds(1).expect("delay"),
    });
    let packet = StorePacket {
        track: 0,
        packet: slate_packet(0, 30, true),
        origin: None,
    };
    let refused = lane.send(packet, Content::Delayed, 0, i64::MAX);
    assert_eq!(refused.expect_err("refused").1, LaneRefusal::Refused);
    assert_eq!(shown.received().len(), 0);
}

fn slate_packet(index: i64, hz: u32, video: bool) -> EncodedPacket {
    let mut data = vec![if video { 90 } else { 91 }];
    data.extend_from_slice(&index.to_le_bytes());
    let ticks = if video { index } else { index * 1024 };
    EncodedPacket {
        video_codec: video.then_some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(data),
        pts: Timestamp::new(ticks, hz),
        dts: Timestamp::new(ticks, hz),
        is_keyframe: !video || index == 0,
    }
}

/// A slate of `frames` frames whose encoders made `config`.
pub(in crate::services::live::delay) fn slate(
    frames: i64,
    config: Option<Bytes>,
) -> Arc<EmergencySlate> {
    let video = SlateVideo::from_packets(
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: 16,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 30 },
            gop: GopConfig {
                keyframe_interval_frames: 30,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        },
        config,
        (0..frames).map(|at| slate_packet(at, 30, true)).collect(),
    )
    .expect("a clip");
    let audio = SilentAudio::from_packets(
        AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        },
        None,
        (0..=frames * 1600 / 1024)
            .map(|at| slate_packet(at, 48_000, false))
            .collect(),
    );
    Arc::new(EmergencySlate::new(video, audio).expect("a slate"))
}

#[test]
fn the_slate_loops_at_the_clock_s_pace_after_what_played() {
    let mut program = program();
    let mut now = 0;
    for _ in 0..Format::DEFAULT.gop {
        now = program.step();
    }
    let (lane, shown) = lane(&program, now);
    let mut lane = lane.with_slate(slate(30, None));
    assert!(!lane.slate_ready(), "no connection yet");
    play_from(&program, &mut lane, 0, now);
    let before = shown.received().len();
    assert!(lane.slate_ready());
    lane.splice(Segment::Slate);
    // Ten steps of 100 ms, three times: a slate of one second, looped.
    for step in 0..30 {
        lane.slate(now + step * 100_000_000);
    }
    let played = &shown.received()[before..];
    let video = played.iter().filter(|got| got.content.0 == 90).count();
    let audio = played.iter().filter(|got| got.content.0 == 91).count();
    // 2.9 s: 88 frames, and the audio that covers them.
    assert_eq!(video, 88);
    assert!((134..=138).contains(&audio), "{audio} audio frames");
    assert_eq!(shown.rejected(), 0, "the times only grow");
    lane.suspend();
    lane.slate(now + 10_000_000_000);
    assert_eq!(shown.received().len(), before + played.len());
}

/// The stream of a WHIP destination beside the others (ADR-0312): its mix
/// is one more track of the store, in Opus. Every delayed destination goes
/// on, slate included, and the Opus track is timed as it was encoded.
#[test]
fn an_opus_track_for_whip_stops_neither_the_delayed_stream_nor_the_slate() {
    let format = Format {
        audio_tracks: 2,
        ..Format::DEFAULT
    };
    let mut tracks = format.tracks();
    if let TrackConfig::Audio(audio) = &mut tracks[2] {
        audio.codec = AudioCodec::Opus;
        audio.frame_samples = 960;
        audio.codec_config = Some(Bytes::from_static(b"OpusHead"));
    }
    let mut program = Program::storing(
        format,
        tracks.clone(),
        Box::new(MemoryMedium::new(CAPACITY)),
        StoreSettings::default(),
    );
    let layout = timeline_layout(program.epoch, 30, &tracks).expect("layout");
    assert_eq!(
        layout.audio[1],
        TrackTiming::new(48_000, 960, 48_000).unwrap()
    );
    let mut now = 0;
    for _ in 0..format.gop {
        now = program.step();
    }
    let (lane, shown) = lane(&program, now);
    let mut lane = lane.with_slate(slate(30, None));
    play_from(&program, &mut lane, 0, now);
    assert!(!lane.is_broken());
    let sent = |track: u8| {
        let received = shown.received();
        received.iter().filter(|got| got.content.0 == track).count()
    };
    assert_eq!(sent(0), 30);
    assert!(sent(1) > 40 && sent(2) > 40, "{} {}", sent(1), sent(2));

    // The slate has no Opus silence: its picture and the AAC play.
    assert!(lane.slate_ready());
    lane.splice(Segment::Slate);
    lane.slate(now);
    lane.slate(now + 500_000_000);
    assert!(sent(90) > 10 && sent(91) > 10);
    let received = shown.received();
    let on_opus = |got: &&Received| got.track == StreamTrack::Audio(1);
    assert!(received
        .iter()
        .filter(on_opus)
        .all(|got| got.content.0 == 2));
    assert_eq!(shown.rejected(), 0);
}

#[test]
fn a_slate_the_connection_s_headers_do_not_describe_is_not_ready() {
    let mut program = program();
    let mut now = 0;
    for _ in 0..5 {
        now = program.step();
    }
    let (lane, _shown) = lane(&program, now);
    let mut lane = lane.with_slate(slate(30, Some(Bytes::from_static(&[9, 9]))));
    play_from(&program, &mut lane, 0, now);
    assert!(!lane.slate_ready());
}
