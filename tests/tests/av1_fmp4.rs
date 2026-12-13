//! End to end: rav1e encodes, the fragmented MP4 muxer writes a file, and
//! ffprobe decodes every frame of it (ADR-0009, ADR-0010). A cut file and
//! a modelled power loss are recovered from (ADR-0012, ADR-0013).
//!
//! ffprobe is required when `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI
//! runner installs ffmpeg). Without it, the file is still written and its
//! structure checked, and the decode check is reported as skipped.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod common;

use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Container, DataSync, MuxingPort, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_application::services::mux_loop::{
    run_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_recovery::{read_journal, JournalHeader, JournalWriter};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;

/// A moving gradient with a moving bright square, in I420.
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

fn track(av1c: bytes::Bytes) -> VideoTrackConfig {
    VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1c),
        color_space: ColorSpace::BT709_SDR,
    }
}

#[test]
fn rav1e_output_muxed_as_fragmented_mp4_decodes_in_ffprobe() {
    let (packets, av1c) = encode();
    assert_eq!(packets.len(), 60);

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("av1_fmp4_e2e.mp4");
    let file = std::fs::File::create(&path).expect("create output");
    let mut writer = Muxer::default()
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(track(av1c))],
            Box::new(file),
        )
        .expect("open muxer");
    for packet in &packets {
        writer.write_packet(0, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    drop(writer);

    println!("{}: {summary:?}", path.display());
    assert_eq!(summary.samples, 60);
    assert_eq!(summary.fragments, 2, "one fragment per 30-frame GOP");
    assert_eq!(summary.duration, Duration::from_secs(2));
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        summary.bytes_written
    );

    if let Some(report) = common::probe_video(&path) {
        common::assert_decoded(&report, (WIDTH, HEIGHT), 60, 2.0);
        common::assert_bt709_limited(&report);
    }

    // A crash in the middle of the second fragment: the scanner keeps the
    // init segment and the first fragment, and that prefix, copied to a
    // new file, decodes on its own (ADR-0012).
    let data = std::fs::read(&path).expect("read output");
    let cut = &data[..data.len() - 10];
    let scan = scan_fragmented_mp4(cut).expect("recoverable");
    assert_eq!((scan.fragments, scan.samples), (1, 30));
    let recovered = path.with_file_name("av1_fmp4_recovered.mp4");
    std::fs::write(
        &recovered,
        &cut[..usize::try_from(scan.readable_len).unwrap()],
    )
    .unwrap();
    if let Some(report) = common::probe_video(&recovered) {
        common::assert_decoded(&report, (WIDTH, HEIGHT), 30, 1.0);
    }
}

/// A file as a power cut sees it: what was written, and the prefix known
/// to be on stable storage.
#[derive(Debug, Default)]
struct ModelFile {
    written: Vec<u8>,
    durable: usize,
}

/// The recording and its journal, with the state of both after every
/// write and every sync: (media written, media durable, journal written,
/// journal durable).
#[derive(Debug, Default)]
struct Model {
    media: ModelFile,
    journal: ModelFile,
    points: Vec<[usize; 4]>,
}

impl Model {
    fn point(&mut self) {
        let point = [
            self.media.written.len(),
            self.media.durable,
            self.journal.written.len(),
            self.journal.durable,
        ];
        self.points.push(point);
    }
}

#[derive(Debug, Clone)]
struct ModelSink {
    model: Arc<Mutex<Model>>,
    journal: bool,
    /// Offer a [`ModelSync`] to sync the media from another thread.
    sync_handle: bool,
}

/// Syncs the media from another thread, as a second file handle does: the
/// sync covers what was written when it started, and the mux thread keeps
/// writing meanwhile.
#[derive(Debug)]
struct ModelSync {
    model: Arc<Mutex<Model>>,
}

impl DataSync for ModelSync {
    fn sync_data(&mut self) -> std::io::Result<()> {
        let started = self.model.lock().unwrap().media.written.len();
        std::thread::sleep(Duration::from_millis(2));
        let mut model = self.model.lock().unwrap();
        model.media.durable = model.media.durable.max(started);
        model.point();
        Ok(())
    }
}

impl ModelSink {
    fn with<T>(&self, work: impl FnOnce(&mut ModelFile) -> T) -> T {
        let mut model = self.model.lock().unwrap();
        let file = if self.journal {
            &mut model.journal
        } else {
            &mut model.media
        };
        let result = work(file);
        model.point();
        result
    }
}

impl Write for ModelSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.with(|file| file.written.extend_from_slice(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for ModelSink {
    fn sync_data(&mut self) -> std::io::Result<()> {
        self.with(|file| file.durable = file.written.len());
        Ok(())
    }

    fn sync_handle(&self) -> std::io::Result<Option<Box<dyn DataSync>>> {
        Ok(self.sync_handle.then(|| {
            Box::new(ModelSync {
                model: Arc::clone(&self.model),
            }) as Box<dyn DataSync>
        }))
    }
}

/// What may survive a power cut of a file written up to `written` and
/// synced up to `durable`: the synced prefix, everything, a torn middle,
/// and everything with the unsynced part lost to zeros (a file whose size
/// was updated but not its data).
fn survivors(data: &[u8], written: usize, durable: usize) -> Vec<Vec<u8>> {
    let mut out = vec![data[..durable].to_vec(), data[..written].to_vec()];
    if written > durable {
        out.push(data[..durable + (written - durable) / 2].to_vec());
        out.push(data[..written - 1].to_vec());
        let mut zeroed = data[..written].to_vec();
        zeroed[durable..].fill(0);
        out.push(zeroed);
    }
    out
}

#[test]
fn a_modelled_power_loss_never_leaves_the_journal_ahead_of_the_file() {
    let (report, recovered_samples) = power_loss(false);
    assert!(!report.durability.asynchronous);
    assert_eq!(
        report.durability.checkpoints, 5,
        "init segment and 4 fragments"
    );
    assert_eq!(recovered_samples, vec![0, 15, 30, 45, 60]);
}

#[test]
fn a_modelled_power_loss_with_syncs_beside_the_writes_never_leaves_the_journal_ahead() {
    let (report, recovered_samples) = power_loss(true);
    let durability = report.durability;
    assert!(durability.asynchronous);
    assert_eq!(durability.checkpoints, 5, "init segment and 4 fragments");
    assert_eq!(
        durability.journal_records,
        durability.checkpoints - durability.checkpoints_coalesced + 1
    );
    // Checkpoints replaced while a sync was in flight are never journaled;
    // the last one always is.
    assert!(recovered_samples
        .iter()
        .all(|samples| [0, 15, 30, 45, 60].contains(samples)));
    assert_eq!(recovered_samples.last(), Some(&60));
}

/// Record through the mux loop into a modelled file and journal, syncing
/// every checkpoint, from another thread when `beside`; then check every
/// state a power cut could leave after each write and sync. The report and
/// the sample counts recoverable from those states.
fn power_loss(beside: bool) -> (MuxLoopReport, Vec<u64>) {
    let (packets, av1c) = encode();
    let model = Arc::new(Mutex::new(Model::default()));
    let media = ModelSink {
        model: Arc::clone(&model),
        journal: false,
        sync_handle: beside,
    };
    let journal = JournalWriter::new(
        ModelSink {
            model: Arc::clone(&model),
            journal: true,
            sync_handle: false,
        },
        &JournalHeader {
            session: 1,
            media: "model.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .unwrap();
    // 500 ms fragments: two per 30-frame GOP, the second starting mid-GOP.
    let writer = Muxer::new(Duration::from_millis(500))
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(track(av1c))],
            Box::new(media),
        )
        .unwrap();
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
    println!("{report:?}");
    assert!(matches!(report.exit, MuxLoopExit::Finished(_)));

    let model = model.lock().unwrap();
    let (media, journal) = (&model.media.written, &model.journal.written);
    let mut cases = 0;
    let mut recovered_samples = Vec::new();
    for &[media_written, media_durable, journal_written, journal_durable] in &model.points {
        for journal_bytes in survivors(journal, journal_written, journal_durable) {
            let Ok(state) = read_journal(&journal_bytes) else {
                // Only before the header was synced, which is before the
                // recording wrote anything.
                assert_eq!((journal_durable, media_written), (0, 0));
                continue;
            };
            let Some(checkpoint) = state.last_durable_checkpoint else {
                continue;
            };
            let claimed = usize::try_from(checkpoint.committed.bytes_written).unwrap();
            // The invariant: a durable record never claims more than the
            // recording holds on stable storage.
            assert!(
                claimed <= media_durable,
                "journal claims {claimed} bytes, {media_durable} durable"
            );
            if let Some(finalized) = state.finalized.filter(|f| f.durable) {
                assert!(
                    usize::try_from(finalized.committed.bytes_written).unwrap() <= media_durable
                );
            }
            for media_bytes in survivors(media, media_written, media_durable) {
                cases += 1;
                // Whatever survived, the claimed prefix is whole fragments
                // holding exactly the journaled samples.
                let prefix = scan_fragmented_mp4(&media_bytes[..claimed]).unwrap();
                assert_eq!(prefix.readable_len, checkpoint.committed.bytes_written);
                assert_eq!(prefix.fragments, checkpoint.committed.fragments);
                assert_eq!(prefix.samples, checkpoint.committed.samples);
                assert_eq!(prefix.duration, Some(checkpoint.committed.duration));
                let whole = scan_fragmented_mp4(&media_bytes).unwrap();
                assert!(whole.readable_len >= checkpoint.committed.bytes_written);
                recovered_samples.push(prefix.samples);
            }
        }
    }
    recovered_samples.sort_unstable();
    recovered_samples.dedup();
    println!(
        "{} crash points, {cases} surviving states checked; recoverable sample counts {recovered_samples:?}",
        model.points.len()
    );
    drop(model);
    (report, recovered_samples)
}
