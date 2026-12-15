//! Smart Recovery of Matroska recordings end to end (ADR-0073): rav1e
//! encodes AV1, the multitrack mux loop writes it next to an AAC track
//! into an MKV file on disk with its `mkv` journal and every checkpoint
//! synced, the file is cut the way a crash cuts it (at every cluster and
//! inside blocks), and the recovery use case scans, repairs and validates
//! it. The recording and its journal must come out unchanged.
//!
//! The in-repo EBML reader (`openrecord_tests::mkv`) reads each copy: it
//! is not truncated, every size is known, its `Duration` is the recovered
//! duration, its `SeekHead` names its `Cues`, and the `Cues` are the
//! finished file's for the clusters it holds. On Windows, Media Foundation
//! decodes every copy: its pictures equal those of the fragmented MP4 of
//! the same packets, and its AAC track plays the 440 Hz tone.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::recovery::{RepairExtent, SessionStatus};
use openrecord_application::services::multitrack_mux::run_multitrack_mux_loop;
use openrecord_application::services::mux_loop::{Durability, MuxLoopExit, SyncPolicy};
use openrecord_application::services::recovery::RecoveryService;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_recovery::{
    crc32, create_durable_file, create_journal_file, journal_container, journal_path_for,
    read_journal, FileRecovery, JournalHeader, RecoveryConfig,
};
use openrecord_tests::mkv;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;
const AUDIO_RATE: u32 = 48_000;
/// `CUES` in the `SeekHead`.
const CUES_ID: u32 = 0x1C53_BB6B;

/// A moving gradient with a moving bright square, in I420 (as in
/// `matroska.rs`).
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 2;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 100 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

/// 60 frames through rav1e, a keyframe every 30: the packets and the
/// `av1C` record.
fn encode_av1() -> (Vec<EncodedPacket>, Bytes) {
    let config = VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 32 },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    };
    let mut encoder =
        block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
            .expect("rav1e opens");
    let mut packets = Vec::new();
    for index in 0..FRAMES {
        let input = frame(index);
        loop {
            match encoder.feed(&input) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                Err(error) => panic!("encode failed: {error}"),
            }
        }
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    assert_eq!(packets.len(), usize::try_from(FRAMES).unwrap());
    (packets, encoder.codec_config().expect("av1C record"))
}

fn video_track(av1c: Bytes) -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1c),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// A 440 Hz tone from `start` for two seconds through Media Foundation's
/// AAC encoder: its track and its packets.
#[cfg(windows)]
fn audio(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
    use openrecord_application::ports::encoding::{AudioEncoder, AudioEncoderConfig};
    use openrecord_audio_codecs::MfAacEncoder;
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat};

    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
    let first = start.rescale(AUDIO_RATE).unwrap().ticks;
    let mut packets = Vec::new();
    for block in 0..AUDIO_RATE * 2 / 480 {
        let data: Vec<u8> = (0..480)
            .flat_map(|i| {
                let at = f64::from(block * 480 + i) / f64::from(AUDIO_RATE);
                #[allow(clippy::cast_possible_truncation)]
                let sample = (0.25 * (std::f64::consts::TAU * 440.0 * at).sin()) as f32;
                sample.to_le_bytes()
            })
            .collect();
        encoder
            .feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Mono,
                sample_rate: AUDIO_RATE,
                samples_per_channel: 480,
                data: Arc::from(data),
                pts: Timestamp::new(first + i64::from(block * 480), AUDIO_RATE),
            })
            .expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    (
        audio_track(encoder.codec_config(), encoder.delay_samples()),
        packets,
    )
}

/// Packets shaped like AAC from the first picture for two seconds; their
/// payload is not AAC (no AAC encoder off Windows).
#[cfg(not(windows))]
fn audio(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
    use openrecord_application::ports::encoding::PacketFraming;

    let first = start.rescale(AUDIO_RATE).unwrap().ticks - 1024;
    let packets = (0..95)
        .map(|k| {
            let at = Timestamp::new(first + 1024 * k, AUDIO_RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(vec![0x21, u8::try_from(k % 256).unwrap(), 0x5A]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    (
        audio_track(Some(Bytes::from_static(&[0x11, 0x88])), 1024),
        packets,
    )
}

fn audio_track(codec_config: Option<Bytes>, priming_samples: u32) -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config,
        priming_samples,
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    })
}

/// Video and audio packets interleaved by decoding time, as the encoders
/// hand them over.
fn interleave(video: &[EncodedPacket], audio: Vec<EncodedPacket>) -> Vec<(usize, EncodedPacket)> {
    let mut packets: Vec<(usize, EncodedPacket)> = video
        .iter()
        .cloned()
        .map(|packet| (0, packet))
        .chain(audio.into_iter().map(|packet| (1, packet)))
        .collect();
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    packets
}

/// Record `packets` to `dir/crash.mkv` through the multitrack mux loop,
/// with clusters of at most 500 ms and every checkpoint synced and
/// journaled. The packets reach the loop one at a time, in their order.
fn record(
    dir: &Path,
    tracks: Vec<TrackConfig>,
    packets: Vec<(usize, EncodedPacket)>,
) -> (Vec<u8>, Vec<u8>) {
    let media = dir.join("crash.mkv");
    let file = create_durable_file(&media).expect("create recording");
    let journal = create_journal_file(
        &media,
        &JournalHeader {
            session: 1,
            media: "crash.mkv".into(),
            container: journal_container(Container::Mkv).into(),
        },
    )
    .expect("create journal");
    let writer = Muxer::new(Duration::from_millis(500))
        .open(Container::Mkv, tracks, Box::new(file))
        .expect("open muxer");
    let (video_tx, video_rx) = crossbeam_channel::bounded(0);
    let (audio_tx, audio_rx) = crossbeam_channel::bounded(0);
    let feeder = std::thread::spawn(move || {
        for (track, packet) in packets {
            let tx = if track == 0 { &video_tx } else { &audio_tx };
            tx.send(packet).unwrap();
        }
    });
    let (_canceller, token) = cancellation_pair();
    let report = run_multitrack_mux_loop(
        writer,
        vec![(0, video_rx), (1, audio_rx)],
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        },
        &token,
    );
    feeder.join().unwrap();
    assert!(
        matches!(report.exit, MuxLoopExit::Finished(_)),
        "{report:?}"
    );
    (
        std::fs::read(&media).unwrap(),
        std::fs::read(journal_path_for(&media)).unwrap(),
    )
}

/// The journal a crash at byte `cut` of the recording leaves when every
/// record is synced before the next write: the header and the checkpoints
/// the file already holds, never the final record.
fn journal_at(journal: &[u8], cut: u64) -> Vec<u8> {
    let mut kept = 0;
    let mut at = 0;
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        at += line.len();
        let state = read_journal(&journal[..at]).unwrap();
        let beyond = state
            .last_checkpoint
            .is_some_and(|checkpoint| checkpoint.committed.bytes_written > cut);
        if state.finalized.is_some() || beyond {
            break;
        }
        kept = at;
    }
    journal[..kept].to_vec()
}

/// Length, modification time, CRC-32 and content of a file.
fn seen(path: &Path) -> (u64, SystemTime, u32, Vec<u8>) {
    let metadata = std::fs::metadata(path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    (
        metadata.len(),
        metadata.modified().unwrap(),
        crc32(&bytes),
        bytes,
    )
}

// Each test binary uses part of these helpers.
#[cfg(windows)]
#[allow(dead_code)]
#[path = "common/media_foundation.rs"]
mod media_foundation;

#[cfg(windows)]
#[allow(dead_code)]
#[path = "common/media_foundation_audio.rs"]
mod media_foundation_audio;

/// The fragmented MP4 of the same packets, written whole, decoded by
/// Media Foundation: what every copy's pictures are compared with.
/// `None` when Media Foundation cannot decode AV1 here.
#[cfg(windows)]
fn control(
    dir: &Path,
    tracks: Vec<TrackConfig>,
    packets: &[(usize, EncodedPacket)],
) -> Option<media_foundation::Decoded> {
    let path = dir.join("control.mp4");
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::new(Duration::from_secs(2))
        .open(Container::FMp4, tracks, Box::new(file))
        .unwrap();
    for (track, packet) in packets {
        writer.write_packet(*track, packet).unwrap();
    }
    writer.finish().unwrap();
    match media_foundation::decode(&path) {
        Ok(decoded) => Some(decoded),
        Err(error) => {
            println!("SKIPPED: Media Foundation cannot decode the AV1 control: {error}");
            None
        }
    }
}

/// Media Foundation decodes the copy at `path`: its `pictures` pictures
/// equal the control's first ones, and its audio plays the tone.
#[cfg(windows)]
fn assert_decodes(path: &Path, pictures: usize, control: Option<&media_foundation::Decoded>) {
    let Some(control) = control else {
        return;
    };
    let decoded = media_foundation::decode(path)
        .unwrap_or_else(|error| panic!("{path:?}: Media Foundation: {error}"));
    assert_eq!(decoded.pictures.len(), pictures, "{path:?}");
    for (index, (picture, control)) in decoded.pictures.iter().zip(&control.pictures).enumerate() {
        assert!(
            picture.luma == control.luma,
            "{path:?} picture {index} differs from the control"
        );
        assert!((picture.time_100ns - control.time_100ns).abs() <= 5_000);
    }
    let audio = media_foundation_audio::decode_audio(path)
        .unwrap_or_else(|error| panic!("{path:?}: Media Foundation audio: {error}"));
    // Half a second at most, past the start.
    let level = audio.tone_level(440.0, audio.frames() / 4, (audio.frames() / 2).min(24_000));
    assert!(audio.frames() >= 12_000, "{} audio frames", audio.frames());
    assert!(level > 0.2 && level < 0.3, "440 Hz level {level}");
    println!(
        "    Media Foundation: {} pictures equal to the control's, {} audio frames, 440 Hz at \
         {level:.3}",
        decoded.pictures.len(),
        audio.frames()
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn matroska_recordings_cut_anywhere_are_repaired_into_whole_files() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recovery_matroska");
    let _ = std::fs::remove_dir_all(&root);
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = audio(video[0].pts);
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c), audio_track];
    let (media, journal) = record(&source, tracks.clone(), packets.clone());
    #[cfg(windows)]
    let control = control(&source, tracks, &packets);
    #[cfg(not(windows))]
    drop((tracks, packets));

    let finished = mkv::read(&media).unwrap();
    assert!(!finished.truncated && !finished.cues.is_empty());
    // Every cluster end, from the journal of the clean recording.
    let mut boundaries = Vec::new();
    let mut at = 0;
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        at += line.len();
        if let Some(checkpoint) = read_journal(&journal[..at]).unwrap().last_checkpoint {
            let bytes = usize::try_from(checkpoint.committed.bytes_written).unwrap();
            if boundaries.last() != Some(&bytes) {
                boundaries.push(bytes);
            }
        }
    }
    assert_eq!(boundaries.len(), finished.clusters.len());
    println!(
        "crash.mkv: {} bytes, {} clusters, {} cue points, {} video and {} audio blocks",
        media.len(),
        finished.clusters.len(),
        finished.cues.len(),
        finished.blocks(1).len(),
        finished.blocks(2).len()
    );

    // (case, cut): at every cluster end but the last (whose cut is the
    // finished file less its Cues), then inside blocks: in the next
    // cluster's first block header, and half-way through it.
    let mut cases = Vec::new();
    for (index, &end) in boundaries[..boundaries.len() - 1].iter().enumerate() {
        let next = boundaries[index + 1];
        cases.push((format!("cluster_{}", index + 1), end));
        cases.push((format!("cluster_{}_block_header", index + 1), end + 20));
        cases.push((
            format!("cluster_{}_half_way", index + 1),
            end + (next - end) / 2,
        ));
    }
    let recovery = RecoveryService::new(Arc::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })));
    for (case, cut) in cases {
        let dir = root.join(&case);
        std::fs::create_dir_all(&dir).unwrap();
        let original = dir.join("crash.mkv");
        let original_journal = journal_path_for(&original);
        std::fs::write(&original, &media[..cut]).unwrap();
        std::fs::write(&original_journal, journal_at(&journal, cut as u64)).unwrap();
        let media_before = seen(&original);
        let journal_before = seen(&original_journal);
        let kept = boundaries.iter().filter(|&&end| end <= cut).count();

        let report = recovery.scan(&dir, &[]).expect("scan");
        let session = &report.sessions[0].scan;
        let status = if boundaries.contains(&cut) {
            SessionStatus::Whole
        } else {
            SessionStatus::Recoverable
        };
        assert_eq!(session.status, status, "{case}");
        let recovered = session.recoverable.clone().unwrap();
        assert_eq!(recovered.fragments, kept as u64, "{case}");
        assert_eq!(session.confirmed.as_ref(), Some(&recovered), "{case}");

        let (_canceller, cancel) = cancellation_pair();
        let results = recovery.repair(&[session], RepairExtent::AllComplete, &cancel);
        assert!(results[0].succeeded(), "{case}: {}", results[0]);
        let output = results[0].repair.as_ref().unwrap().output.clone();
        assert_eq!(output, dir.join("crash.recovered.mkv"));
        assert!(results[0].passing_validation().unwrap().complete);
        assert!(seen(&original) == media_before, "{case}: recording changed");
        assert!(
            seen(&original_journal) == journal_before,
            "{case}: journal changed"
        );

        let copy = std::fs::read(&output).unwrap();
        let read = mkv::read(&copy).unwrap_or_else(|error| panic!("{case}: {error}"));
        assert!(!read.truncated, "{case}");
        assert_eq!(
            read.segment_size,
            Some(copy.len() as u64 - read.segment_start),
            "{case}"
        );
        assert_eq!(read.clusters.len(), kept, "{case}");
        assert!(
            read.clusters.iter().all(|cluster| cluster.size.is_some()),
            "{case}: a cluster size is unknown"
        );
        for (cluster, whole) in read.clusters.iter().zip(&finished.clusters) {
            assert_eq!(
                (cluster.position, cluster.time, &cluster.blocks),
                (whole.position, whole.time, &whole.blocks),
                "{case}"
            );
        }
        let last = read.clusters.last().unwrap().position;
        let cues: Vec<_> = finished
            .cues
            .iter()
            .filter(|cue| cue.cluster_position <= last)
            .copied()
            .collect();
        assert_eq!(read.cues, cues, "{case}: the Cues are the writer's");
        let cues_at = read.layout.iter().position(|&id| id == CUES_ID).unwrap();
        assert!(
            read.seeks.contains(&(CUES_ID, read.positions[cues_at])),
            "{case}: {:?}",
            read.seeks
        );
        #[allow(clippy::cast_precision_loss)]
        let duration_ms = recovered.duration.as_nanos() as f64 / 1e6;
        assert_eq!(read.duration, Some(duration_ms), "{case}");
        println!(
            "{case}: cut at {cut} of {}, {} clusters ({} pictures, {} audio blocks, {:.1} ms) \
             repaired to {} bytes with {} cue points; validation passed",
            media.len(),
            kept,
            read.blocks(1).len(),
            read.blocks(2).len(),
            duration_ms,
            copy.len(),
            read.cues.len()
        );
        #[cfg(windows)]
        assert_decodes(&output, read.blocks(1).len(), control.as_ref());
    }
}
