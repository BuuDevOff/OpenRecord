//! The replay buffer as a cursor of the packet store (TASK.md 17.2d): its
//! memory is the store's and never passes the cap, a new cap moves the
//! window into a store of that size, and audio stored before its keyframe
//! is saved with it.

use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;
use crate::ports::encoding::{AudioCodec, PacketFraming, VideoCodec};
use crate::ports::muxing::{AudioTrackConfig, VideoTrackConfig};

/// Frames per GOP: half a second at 30 fps.
const GOP: i64 = 15;
const MIB: u64 = 1024 * 1024;

fn tracks(audio: bool) -> Vec<TrackConfig> {
    let mut tracks = vec![TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })];
    if audio {
        tracks.push(TrackConfig::Audio(AudioTrackConfig {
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
        }));
    }
    tracks
}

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

fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(index.to_le_bytes().to_vec()),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

fn settings(seconds: u32, max_bytes: u64) -> ReplaySettings {
    ReplaySettings::new(seconds, max_bytes).expect("valid settings")
}

/// The first byte of each video payload: the frame index modulo 251.
fn video_marks(clip: &ReplayClip) -> Vec<u8> {
    clip.packets()
        .iter()
        .filter(|(track, _)| *track == 0)
        .map(|(_, packet)| packet.data[0])
        .collect()
}

#[test]
fn the_store_never_takes_more_memory_than_the_cap() {
    let buffer = ReplayBuffer::new(settings(60, MIB));
    assert_eq!(buffer.status().memory, 0, "nothing before it begins");
    buffer.begin(tracks(false)).expect("tracks");
    // A minute of 10 kB frames: 18 MB through a 1 MiB store.
    for index in 0..1800 {
        buffer.push(0, &frame(index, 10_000));
        if index % 100 == 0 {
            let status = buffer.status();
            assert!(status.memory <= MIB, "{status:?} at {index}");
            assert!(status.bytes <= MIB, "{status:?} at {index}");
        }
    }
    let status = buffer.status();
    // The ring wrapped: it holds the whole cap, and no more.
    assert_eq!(status.memory, MIB);
    assert_eq!(status.oversized, 0);
    let clip = buffer.snapshot().expect("held");
    assert!(clip.packets()[0].1.is_keyframe);
    assert_eq!(
        *video_marks(&clip).last().unwrap(),
        u8::try_from(1799 % 251).unwrap()
    );
    // Let go at the end: the memory goes with the store.
    buffer.end();
    assert_eq!(buffer.status().memory, 0);
}

#[test]
fn a_new_cap_moves_the_window_into_a_store_of_that_size() {
    let buffer = ReplayBuffer::new(settings(15, 64 * MIB));
    buffer.begin(tracks(false)).expect("tracks");
    // Ten seconds of 20 kB frames: 6 MB.
    for index in 0..300 {
        buffer.push(0, &frame(index, 20_000));
    }
    let before = buffer.status();
    assert!(before.span >= Duration::from_secs(10));
    buffer.set_settings(settings(15, 2 * MIB));
    let after = buffer.status();
    assert!(
        after.bytes <= 2 * MIB && after.memory <= 2 * MIB,
        "{after:?}"
    );
    assert!(after.packets > 0 && after.packets < before.packets);
    let clip = buffer.snapshot().expect("held");
    // The newest whole GOPs that fit, from a keyframe, up to the newest
    // frame.
    assert!(clip.packets()[0].1.is_keyframe);
    assert_eq!(clip.packets().len() % usize::try_from(GOP).unwrap(), 0);
    assert_eq!(
        *video_marks(&clip).last().unwrap(),
        u8::try_from(299 % 251).unwrap()
    );
    assert_eq!(after.oversized, 0);

    // Pushes go on in the smaller store.
    for index in 300..330 {
        buffer.push(0, &frame(index, 20_000));
        assert!(buffer.status().bytes <= 2 * MIB);
    }
    // A larger cap keeps everything held and lets the window grow.
    let held = buffer.status().packets;
    buffer.set_settings(settings(15, 16 * MIB));
    assert_eq!(buffer.status().packets, held);
    for index in 330..630 {
        buffer.push(0, &frame(index, 20_000));
    }
    let grown = buffer.status();
    assert!(grown.span >= Duration::from_secs(10), "{grown:?}");
    assert_eq!(buffer.settings().max_bytes(), 16 * MIB);
}

/// A one-second buffer fed `frames` video frames, with the audio
/// pushed about 50 ms ahead of the video it plays with.
fn leading_audio(frames: i64) -> ReplayBuffer {
    let buffer = ReplayBuffer::new(settings(1, ReplaySettings::DEFAULT_MAX_BYTES));
    buffer.begin(tracks(true)).expect("tracks");
    let mut next_audio = 0;
    for index in 0..frames {
        let lead = (index + 1) * 1_600 + 2_400;
        while (next_audio + 1) * 1024 <= lead {
            buffer.push(1, &aac(next_audio));
            next_audio += 1;
        }
        buffer.push(0, &frame(index, 500));
    }
    buffer
}

#[test]
fn audio_pushed_ahead_of_the_window_keyframe_is_kept_while_its_gop_is() {
    for frames in 120..=135 {
        let buffer = leading_audio(frames);
        let clip = buffer.snapshot().expect("held");
        assert!(clip.packets()[0].1.is_keyframe);
        let audio: Vec<i64> = clip
            .packets()
            .iter()
            .filter(|(track, _)| *track == 1)
            .map(|(_, packet)| packet.pts.ticks)
            .collect();
        // Never before the keyframe, every frame once, and at most the
        // audio's lead after it: 50 ms past the end of the frame pushed
        // with it, under four AAC frames.
        assert!((0..4 * 1024).contains(&audio[0]), "{frames}: {audio:?}");
        for pair in audio.windows(2) {
            assert_eq!(pair[1], pair[0] + 1024);
        }
        if frames == 120 {
            // The store still holds the GOP before the window's keyframe:
            // the frame pushed before it and playing at it is kept.
            assert!((0..1024).contains(&audio[0]), "{audio:?}");
        }
        // The same window measured without the payloads.
        let status = buffer.status();
        assert_eq!(status.packets, clip.packets().len());
        let payloads: u64 = clip
            .packets()
            .iter()
            .map(|(_, packet)| packet.data.len() as u64)
            .sum();
        assert_eq!(
            status.bytes,
            payloads + status.packets as u64 * PACKET_OVERHEAD
        );
    }
}

#[test]
fn the_replay_is_one_cursor_of_its_store_among_others() {
    let replay = settings(1, 8 * MIB);
    let mut session = Session::new(replay, &tracks(false)).expect("session");
    let frame_ns = 33_333_333;
    let push = |session: &mut Session, index: i64| {
        let packet = frame(index, 1_000);
        let capture = session.video_capture(packet.dts.as_nanos().unwrap());
        session.append(0, &packet, capture).expect("appended");
    };
    for index in 0..150 {
        push(&mut session, index);
    }
    // Another reader of the same store, three seconds behind: Instant
    // Delay's cursor. The store keeps what the slowest one needs.
    let store = session.store().clone();
    let delayed = store
        .open_cursor(openrecord_domain::stream::delay::StreamDelay::from_seconds(3).unwrap())
        .expect("a second cursor");
    for index in 150..300 {
        push(&mut session, index);
    }
    assert_eq!(store.cursors().len(), 2, "the replay's and the other");
    let stats = store.stats();
    assert!(stats.span >= Duration::from_secs(3), "{stats:?}");
    // The replay's window is still its own second.
    let window = session
        .view(replay, frame_ns)
        .read(false, |count: &mut usize, _| *count += 1)
        .expect("read")
        .expect("a window");
    assert!(
        window.span >= Duration::from_secs(1) && window.span < Duration::from_millis(1_500),
        "{:?}",
        window.span
    );
    assert!(window.gathered >= 30 && window.gathered < 45);
    drop(delayed);
    assert_eq!(store.cursors().len(), 1);
}
