//! Smart Recovery end to end (ADR-0025): rav1e encodes, the mux loop
//! writes a fragmented MP4 and its journal to disk with every checkpoint
//! synced, the file is cut the way a crash cuts it, and the recovery use
//! case scans, repairs and validates it. The recording and its journal must
//! come out unchanged, and ffprobe must decode every frame of each repaired
//! copy.
//!
//! ffprobe is required when `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI
//! runner installs ffmpeg). Without it, everything else is still checked
//! and the decode check is reported as skipped.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::recovery::{RepairExtent, SessionStatus};
use openrecord_application::services::mux_loop::{
    run_mux_loop, Durability, MuxLoopExit, SyncPolicy,
};
use openrecord_application::services::recovery::RecoveryService;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_recovery::{
    crc32, create_durable_file, create_journal_file, journal_path_for, read_journal, FileRecovery,
    JournalHeader, RecoveryConfig,
};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;

/// A moving gradient with a moving bright square, in I420 (as in
/// `av1_fmp4.rs`).
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 4;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 200 + 16).unwrap()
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

/// 60 frames from rav1e, a keyframe every 30, and the `av1C` record.
fn encode() -> (Vec<EncodedPacket>, bytes::Bytes) {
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
    let av1c = encoder.codec_config().expect("av1C record");
    (packets, av1c)
}

/// Record the packets to `dir/crash.mp4` through the mux loop, with 500 ms
/// fragments (two per 30-frame GOP) and every checkpoint synced and
/// journaled.
fn record(dir: &Path, packets: Vec<EncodedPacket>, av1c: bytes::Bytes) -> (Vec<u8>, Vec<u8>) {
    let media = dir.join("crash.mp4");
    let file = create_durable_file(&media).expect("create recording");
    let journal = create_journal_file(
        &media,
        &JournalHeader {
            session: 1,
            media: "crash.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .expect("create journal");
    let track = VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1c),
        color_space: ColorSpace::BT709_SDR,
    };
    let writer = Muxer::new(Duration::from_millis(500))
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(track)],
            Box::new(file),
        )
        .expect("open muxer");
    let (tx, rx) = crossbeam_channel::unbounded();
    for packet in packets {
        tx.send(packet).unwrap();
    }
    drop(tx);
    let (_canceller, token) = cancellation_pair();
    let report = run_mux_loop(
        writer,
        0,
        &rx,
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        },
        &token,
    );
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

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn repaired_recordings_decode_and_their_originals_are_untouched() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recovery_repair");
    let _ = std::fs::remove_dir_all(&root);
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let (packets, av1c) = encode();
    assert_eq!(packets.len(), 60);
    let (media, journal) = record(&source, packets, av1c);

    // Every fragment boundary, from the journal of the clean recording.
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
    assert_eq!(boundaries.len(), 5, "the init segment and 4 fragments");
    assert_eq!(boundaries[4], media.len());
    let moof_size = |start: usize| {
        usize::try_from(u32::from_be_bytes(
            media[start..start + 4].try_into().unwrap(),
        ))
        .unwrap()
    };

    // (case, cut, fragments kept, frames kept, status)
    let cases = [
        // Inside the sample data of fragment 3: fragments 1 and 2 kept.
        (
            "mid_fragment",
            boundaries[2] + moof_size(boundaries[2]) + 8 + 100,
            2,
            30,
            SessionStatus::Recoverable,
        ),
        // Inside the moof header of fragment 4: fragments 1 to 3 kept.
        (
            "inside_moof",
            boundaries[3] + 20,
            3,
            45,
            SessionStatus::Recoverable,
        ),
        // Exactly after fragment 2: whole, never stopped.
        ("at_boundary", boundaries[2], 2, 30, SessionStatus::Whole),
    ];
    let recovery = RecoveryService::new(Arc::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })));
    for (case, cut, fragments, frames, status) in cases {
        let dir = root.join(case);
        std::fs::create_dir_all(&dir).unwrap();
        let original = dir.join("crash.mp4");
        let original_journal = journal_path_for(&original);
        std::fs::write(&original, &media[..cut]).unwrap();
        std::fs::write(&original_journal, journal_at(&journal, cut as u64)).unwrap();
        let media_before = seen(&original);
        let journal_before = seen(&original_journal);

        let report = recovery.scan(&dir, &[]).expect("scan");
        println!("{case}:\n{report}");
        let session = &report.sessions[0].scan;
        assert_eq!(session.status, status, "{case}");
        let recovered = session.recoverable.clone().unwrap();
        assert_eq!(
            (recovered.fragments, recovered.samples),
            (fragments, frames),
            "{case}"
        );
        assert_eq!(session.confirmed.as_ref(), Some(&recovered), "{case}");

        let (_canceller, cancel) = cancellation_pair();
        let results = recovery.repair(&[session], RepairExtent::AllComplete, &cancel);
        println!("{}", results[0]);
        assert!(results[0].succeeded(), "{case}: {}", results[0]);
        let output = results[0].repair.as_ref().unwrap().output.clone();
        assert_eq!(output, dir.join("crash.recovered.mp4"));
        assert!(results[0].passing_validation().unwrap().complete);

        // The recording and its journal are exactly as before; only the
        // copy was added.
        assert!(seen(&original) == media_before, "{case}: recording changed");
        assert!(
            seen(&original_journal) == journal_before,
            "{case}: journal changed"
        );
        assert_eq!(
            names(&dir),
            ["crash.mp4", "crash.mp4.orjournal", "crash.recovered.mp4"]
        );
        let copy = std::fs::read(&output).unwrap();
        assert!(copy == media[..usize::try_from(recovered.bytes).unwrap()]);

        if let Some(probe) = common::probe_video(&output) {
            common::assert_decoded(
                &probe,
                (WIDTH, HEIGHT),
                u32::try_from(frames).unwrap(),
                recovered.duration.as_secs_f64(),
            );
            common::assert_bt709_limited(&probe);
        }
    }
}
