//! The replay buffer over synthetic packets: it starts on a keyframe,
//! holds its length and never more than its cap, copies the payloads it
//! keeps, places audio with the GOP it plays in, and saves while pushes go
//! on.

use std::sync::mpsc;

use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;
use crate::ports::encoding::{AudioCodec, PacketFraming, VideoCodec};
use crate::ports::muxing::{AudioTrackConfig, Checkpoint, ContainerWriter, VideoTrackConfig};

/// Frames per GOP: half a second at 30 fps.
const GOP: i64 = 15;
/// AAC samples per packet.
const AAC_FRAME: i64 = 1024;

pub(super) fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })
}

pub(super) fn audio_track() -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: None,
        priming_samples: 0,
        frame_samples: 1024,
        name: "Program".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 160_000,
        max_bitrate: 160_000,
    })
}

/// Video frame `index` at 30 fps with a payload of `size` bytes; a
/// keyframe every [`GOP`] frames.
fn frame(index: i64, size: usize) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from(vec![u8::try_from(index % 251).unwrap(); size]),
        pts: Timestamp::new(index, 30),
        dts: Timestamp::new(index, 30),
        is_keyframe: index % GOP == 0,
    }
}

/// AAC packet `index` at 48 kHz.
fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * AAC_FRAME, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from_static(&[0x21; 64]),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

fn settings(seconds: u32, max_bytes: u64) -> ReplaySettings {
    ReplaySettings::new(seconds, max_bytes).expect("valid settings")
}

fn video_only(settings: ReplaySettings) -> ReplayBuffer {
    let buffer = ReplayBuffer::new(settings);
    buffer.begin(vec![video_track()]).expect("video track");
    buffer
}

/// The decode times (in ticks) and keyframe flags of `track` in `clip`.
fn times(clip: &ReplayClip, track: TrackIndex) -> Vec<(i64, bool)> {
    clip.packets()
        .iter()
        .filter(|(index, _)| *index == track)
        .map(|(_, packet)| (packet.dts.ticks, packet.is_keyframe))
        .collect()
}

#[test]
fn settings_take_whole_seconds_from_1_to_1200_and_a_bounded_cap() {
    let default = ReplaySettings::default();
    assert_eq!(default.seconds(), 15);
    assert_eq!(default.duration(), Duration::from_secs(15));
    assert_eq!(default.max_bytes(), ReplaySettings::DEFAULT_MAX_BYTES);
    assert!(matches!(
        ReplaySettings::new(0, MIB),
        Err(ReplayError::Seconds(0))
    ));
    assert!(matches!(
        ReplaySettings::new(1201, MIB),
        Err(ReplayError::Seconds(1201))
    ));
    assert!(ReplaySettings::new(1200, MIB).is_ok());
    assert!(matches!(
        ReplaySettings::new(15, MIB - 1),
        Err(ReplayError::MaxBytes(_))
    ));
    assert!(matches!(
        ReplaySettings::new(15, ReplaySettings::MAX_BYTES + 1),
        Err(ReplayError::MaxBytes(_))
    ));
}

#[test]
fn an_inactive_buffer_takes_nothing_and_tracks_must_be_video_then_audio() {
    let buffer = ReplayBuffer::default();
    buffer.push(0, &frame(0, 100));
    assert_eq!(buffer.status(), ReplayStatus::default());
    assert!(matches!(buffer.snapshot(), Err(ReplayError::Empty)));

    assert!(matches!(buffer.begin(Vec::new()), Err(ReplayError::Tracks)));
    assert!(matches!(
        buffer.begin(vec![audio_track()]),
        Err(ReplayError::Tracks)
    ));
    assert!(matches!(
        buffer.begin(vec![video_track(), video_track()]),
        Err(ReplayError::Tracks)
    ));
    buffer
        .begin(vec![video_track(), audio_track()])
        .expect("video then audio");
    assert!(buffer.status().active);
}

#[test]
fn it_starts_on_a_keyframe() {
    let buffer = video_only(ReplaySettings::default());
    // A buffer that joins mid-GOP leaves out what comes before the next
    // keyframe.
    for index in 7..GOP {
        buffer.push(0, &frame(index, 100));
    }
    let status = buffer.status();
    assert_eq!(status.skipped, u64::try_from(GOP - 7).unwrap());
    assert_eq!(status.packets, 0);
    assert!(matches!(buffer.snapshot(), Err(ReplayError::Empty)));

    for index in GOP..4 * GOP {
        buffer.push(0, &frame(index, 100));
    }
    let clip = buffer.snapshot().expect("held");
    let video = times(&clip, 0);
    assert_eq!(video.len(), usize::try_from(3 * GOP).unwrap());
    assert_eq!(video[0], (0, true), "from zero, on the keyframe");
    for (offset, (dts, _)) in video.iter().enumerate() {
        assert_eq!(*dts, i64::try_from(offset).unwrap());
    }
}

#[test]
fn it_holds_its_length_and_at_most_one_gop_more() {
    let buffer = video_only(settings(2, ReplaySettings::DEFAULT_MAX_BYTES));
    let length = Duration::from_secs(2);
    let gop = Duration::from_millis(500);
    for index in 0..300 {
        buffer.push(0, &frame(index, 1_000));
        let status = buffer.status();
        assert!(status.span <= length + gop, "{status:?} at {index}");
        if index >= 60 {
            assert!(status.span >= length, "{status:?} at {index}");
        }
    }
    let clip = buffer.snapshot().expect("held");
    assert!(clip.duration() >= length && clip.duration() <= length + gop);
    let video = times(&clip, 0);
    assert!(video[0].1, "starts on a keyframe");
    assert_eq!(video[0].0, 0);
    // Ten seconds were pushed; the clip is the last 2 to 2.5 of them.
    assert!((60..=75).contains(&video.len()), "{}", video.len());
}

#[test]
fn the_cap_holds_after_every_push() {
    let cap = 2 * MIB;
    let buffer = video_only(settings(15, cap));
    // 20 kB frames: 15 s would be 9 MB, four times the cap.
    for index in 0..450 {
        buffer.push(0, &frame(index, 20_000));
        let status = buffer.status();
        assert!(status.bytes <= cap, "{status:?} at {index}");
    }
    let status = buffer.status();
    assert_eq!(status.oversized, 0);
    // Whole GOPs only: the cap gave the length up, not the keyframe.
    assert_eq!(status.packets % usize::try_from(GOP).unwrap(), 0);
    let clip = buffer.snapshot().expect("held");
    assert!(clip.duration() < Duration::from_secs(15));
    assert!(times(&clip, 0)[0].1);
    let payload: u64 = clip
        .packets()
        .iter()
        .map(|(_, packet)| packet.data.len() as u64)
        .sum();
    assert_eq!(
        status.bytes,
        payload + status.packets as u64 * PACKET_OVERHEAD
    );
}

#[test]
fn a_gop_larger_than_the_cap_is_dropped_and_the_next_keyframe_awaited() {
    let cap = MIB;
    let buffer = video_only(settings(15, cap));
    // 100 kB frames: a GOP of 15 is 1.5 MB, larger than the cap alone.
    for index in 0..3 * GOP {
        buffer.push(0, &frame(index, 100_000));
        assert!(buffer.status().bytes <= cap);
    }
    let status = buffer.status();
    assert_eq!(status.oversized, 3, "{status:?}");
    // Each GOP held its first ten frames, then was dropped.
    assert_eq!(status.skipped, 3 * 4, "{status:?}");
    assert!(matches!(buffer.snapshot(), Err(ReplayError::Empty)));

    // Smaller frames fit again from the next keyframe.
    for index in 3 * GOP..5 * GOP {
        buffer.push(0, &frame(index, 1_000));
    }
    let clip = buffer.snapshot().expect("held");
    assert_eq!(times(&clip, 0).len(), usize::try_from(2 * GOP).unwrap());
}

#[test]
fn shorter_settings_apply_at_once() {
    let buffer = video_only(ReplaySettings::default());
    for index in 0..300 {
        buffer.push(0, &frame(index, 1_000));
    }
    assert!(buffer.status().span >= Duration::from_secs(10));
    buffer.set_settings(settings(1, ReplaySettings::DEFAULT_MAX_BYTES));
    let status = buffer.status();
    assert!(
        status.span >= Duration::from_secs(1) && status.span <= Duration::from_millis(1_500),
        "{status:?}"
    );
    assert_eq!(buffer.settings().seconds(), 1);
}

#[test]
fn it_keeps_its_own_copy_of_each_payload_and_no_frame() {
    let buffer = video_only(ReplaySettings::default());
    // A small packet that lives in a large encoder arena, as NVENC's do.
    let arena = Bytes::from(vec![7_u8; 4 * 1024 * 1024]);
    let inside = arena.slice(4096..4096 + 1_500);
    let range = arena.as_ptr() as usize..arena.as_ptr() as usize + arena.len();
    let packet = EncodedPacket {
        data: inside.clone(),
        ..frame(0, 0)
    };
    buffer.push(0, &packet);
    drop(packet);
    drop(inside);
    let status = buffer.status();
    // Only the payload counts, not the arena around it.
    assert_eq!(status.bytes, 1_500 + PACKET_OVERHEAD);
    let clip = buffer.snapshot().expect("held");
    let held = &clip.packets()[0].1.data;
    assert_eq!(held.len(), 1_500);
    assert!(held.iter().all(|&byte| byte == 7));
    assert!(
        !range.contains(&(held.as_ptr() as usize)),
        "the held payload must not point into the encoder's arena"
    );
    // The arena is ours alone again: the buffer let go of it.
    assert!(arena.is_unique());
}

#[test]
fn audio_goes_with_the_gop_it_plays_in_and_starts_with_the_video() {
    let buffer = ReplayBuffer::new(settings(1, ReplaySettings::DEFAULT_MAX_BYTES));
    buffer
        .begin(vec![video_track(), audio_track()])
        .expect("tracks");
    // Audio ahead of the first keyframe waits for it.
    buffer.push(1, &aac(0));
    assert_eq!(buffer.status().audio_dropped, 0);

    // Ten seconds, with audio pushed a few packets late, as the fan-out
    // may receive it after the next video frames.
    let mut next_audio = 1;
    for index in 0..300 {
        buffer.push(0, &frame(index, 500));
        // 30 fps at 48 kHz: 1600 samples a frame; keep the audio about
        // 100 ms behind the video.
        let video_end = (index + 1) * 1_600 - 4_800;
        while (next_audio + 1) * AAC_FRAME <= video_end {
            buffer.push(1, &aac(next_audio));
            next_audio += 1;
        }
    }
    // Out of order: refused.
    buffer.push(1, &aac(next_audio - 2));
    assert_eq!(buffer.status().audio_dropped, 1);

    let clip = buffer.snapshot().expect("held");
    let video = times(&clip, 0);
    assert_eq!(video[0], (0, true));
    let audio = times(&clip, 1);
    assert!(audio.len() > 30, "{}", audio.len());
    // From zero at the keyframe, never before it, each packet once and in
    // order.
    assert!(audio[0].0 >= 0 && audio[0].0 < AAC_FRAME, "{:?}", audio[0]);
    for pair in audio.windows(2) {
        assert_eq!(pair[1].0, pair[0].0 + AAC_FRAME);
    }
    // In decoding time order across the tracks.
    let order: Vec<i64> = clip
        .packets()
        .iter()
        .map(|(_, packet)| packet.dts.as_nanos().unwrap())
        .collect();
    assert!(order.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn a_new_encoder_session_empties_it() {
    let buffer = video_only(ReplaySettings::default());
    for index in 0..60 {
        buffer.push(0, &frame(index, 100));
    }
    // Decode times start over: another session.
    for index in 0..GOP {
        buffer.push(0, &frame(index, 100));
    }
    let status = buffer.status();
    assert_eq!(status.resets, 1);
    assert_eq!(status.packets, usize::try_from(GOP).unwrap());

    // `begin` also lets go of the old session, and `end` of everything.
    buffer.begin(vec![video_track()]).expect("video");
    assert_eq!(buffer.status().packets, 0);
    buffer.push(0, &frame(0, 100));
    buffer.end();
    assert_eq!(buffer.status().bytes, 0);
    assert!(!buffer.status().active);
}

/// A writer that waits for a go before each packet.
#[derive(Debug)]
struct GatedWriter {
    gate: Arc<Mutex<mpsc::Receiver<()>>>,
    written: Arc<Mutex<Vec<(TrackIndex, i64, bool)>>>,
}

impl ContainerWriter for GatedWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        lock(&self.gate)
            .recv()
            .map_err(|_| MuxError::InvalidState("gate closed".into()))?;
        lock(&self.written).push((track, packet.dts.ticks, packet.is_keyframe));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        let samples = lock(&self.written).len() as u64;
        Ok(MuxSummary {
            samples,
            ..MuxSummary::default()
        })
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

#[derive(Debug)]
struct GatedMuxing {
    gate: Arc<Mutex<mpsc::Receiver<()>>>,
    written: Arc<Mutex<Vec<(TrackIndex, i64, bool)>>>,
}

impl MuxingPort for GatedMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4, Container::Mkv]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(GatedWriter {
            gate: Arc::clone(&self.gate),
            written: Arc::clone(&self.written),
        }))
    }
}

#[test]
fn a_save_writes_a_snapshot_while_pushes_go_on() {
    let buffer = Arc::new(video_only(settings(1, ReplaySettings::DEFAULT_MAX_BYTES)));
    for index in 0..60 {
        buffer.push(0, &frame(index, 100));
    }
    let (go, gate) = mpsc::channel();
    let written = Arc::default();
    let muxing = Arc::new(GatedMuxing {
        gate: Arc::new(Mutex::new(gate)),
        written: Arc::clone(&written),
    });
    let clip = buffer.snapshot().expect("held");
    let saved = clip.packets().len();
    let save = spawn_save(
        clip,
        muxing as Arc<dyn MuxingPort>,
        Container::FMp4,
        Box::new(Vec::<u8>::new()),
    )
    .expect("the save thread starts");

    // The writer is held at its first packet: pushes still go through,
    // and the oldest GOPs still leave.
    for index in 60..150 {
        buffer.push(0, &frame(index, 100));
    }
    let status = buffer.status();
    assert!(status.span <= Duration::from_millis(1_500), "{status:?}");
    assert_eq!(lock(&written).len(), 0, "the save waits at its gate");

    for _ in 0..saved {
        go.send(()).expect("the writer waits");
    }
    let summary = save.join().expect("no panic").expect("saved");
    assert_eq!(summary.samples, saved as u64);
    let written = lock(&written).clone();
    // What was held when the save began, from its keyframe.
    assert_eq!(written[0], (0, 0, true));
    assert_eq!(written.len(), saved);
    assert!(written.windows(2).all(|pair| pair[1].1 == pair[0].1 + 1));
}

#[test]
fn saving_an_empty_buffer_says_so() {
    let buffer = video_only(ReplaySettings::default());
    let (_go, gate) = mpsc::channel();
    let muxing = GatedMuxing {
        gate: Arc::new(Mutex::new(gate)),
        written: Arc::default(),
    };
    let saved = buffer.save(&muxing, Container::FMp4, Box::new(Vec::<u8>::new()));
    assert!(matches!(saved, Err(ReplayError::Empty)));
}
