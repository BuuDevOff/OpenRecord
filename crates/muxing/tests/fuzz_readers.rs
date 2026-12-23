//! Malformed and randomized input for this crate's readers
//! (`docs/security/fuzzing.md`): the fragmented MP4 scanner, the
//! Matroska scanners (from memory and from a reader with an element
//! cap), the remux planners of fragmented MP4 and Matroska, which
//! read the boxes and elements of a finished recording to rewrite it,
//! and the stem exporter's reader of all three containers.
//!
//! The seeds are real files written by this crate's writers: AV1 or
//! H.264 video with AAC audio, as fragmented MP4, classic MP4 and
//! Matroska. Every reader must return, with a value or an error, for
//! every cut and mutation of them, without a panic, a hang, or holding
//! more memory than a cap of a few times the input.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::remux::stems::{
    StemCodec, StemDecoder, StemDecoders, StemError, StemExporter, StemPlan, StemRefusal,
    StemSample,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{
    plan_defragment, plan_matroska_remux, scan_fragmented_mp4, scan_matroska, scan_matroska_reader,
    write_defragmented, FileStemExporter, Muxer,
};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random cases of each check unless `OPENRECORD_FUZZ_ITERATIONS` says
/// otherwise.
const ITERATIONS: usize = 1500;

/// Element cap given to the reader scanner, as the app gives its own.
const MAX_ELEMENT: u64 = 1 << 20;

/// Most bytes a reader may hold for an input of `len` bytes: the
/// planners copy the index of the file, the scanners its samples'
/// positions; 16 times the input and 1 MiB is far above both, and far
/// below what a 32-bit length taken at its word would ask for.
fn cap(len: usize) -> usize {
    16 * len + (1 << 20)
}

/// Tests run at the same time: each file gets its own name.
static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
const ASC: [u8; 2] = [0x11, 0x90];
const SPS: [u8; 4] = [0x67, 0x64, 0x00, 0x1F];
const PPS: [u8; 3] = [0x68, 0xEE, 0x3C];

/// An `avcC` record of High profile level 3.1 with [`SPS`] and [`PPS`].
fn avcc() -> Bytes {
    let mut out = vec![1, 0x64, 0x00, 0x1F, 0xFF, 0xE1, 0, 4];
    out.extend_from_slice(&SPS);
    out.extend_from_slice(&[1, 0, 3]);
    out.extend_from_slice(&PPS);
    out.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0]);
    Bytes::from(out)
}

fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

fn video(codec: VideoCodec, index: i64) -> EncodedPacket {
    let keyframe = index % 10 == 0;
    let fill = [u8::try_from(index % 251).unwrap(); 40];
    let (framing, data) = if codec == VideoCodec::H264 {
        let mut data = Vec::new();
        if keyframe {
            for set in [&SPS[..], &PPS[..]] {
                data.extend_from_slice(&[0, 0, 0, 1]);
                data.extend_from_slice(set);
            }
        }
        data.extend_from_slice(&[0, 0, 0, 1, if keyframe { 0x65 } else { 0x41 }]);
        data.extend_from_slice(&fill);
        (PacketFraming::AnnexB, data)
    } else {
        let mut data = obu(2, &[]);
        if keyframe {
            data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
        }
        data.extend(obu(6, &fill));
        (PacketFraming::Obu, data)
    };
    EncodedPacket {
        video_codec: Some(codec),
        framing,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: keyframe,
    }
}

fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![0x21, u8::try_from(index % 256).unwrap(), 0xA0]),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

fn tracks(codec: VideoCodec) -> Vec<TrackConfig> {
    let config = match codec {
        VideoCodec::H264 => avcc(),
        _ => Bytes::from_static(&AV1C),
    };
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec,
            width: 64,
            height: 36,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: Some(config),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&ASC)),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Program".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        }),
    ]
}

/// A file of 24 video frames (fragments or clusters every 10) and the
/// audio between them, written by this crate's muxer.
fn written(container: Container, codec: VideoCodec) -> Vec<u8> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fuzz-readers");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "{codec:?}-{}-{}.{}",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        container.extension()
    ));
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::default()
        .open(container, tracks(codec), Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?} {codec:?}: {error}"));
    let mut next_audio = 0;
    for index in 0..24 {
        writer.write_packet(0, &video(codec, index)).unwrap();
        while (next_audio + 1) * 1024 * 30 <= (index + 1) * 48_000 {
            writer.write_packet(1, &aac(next_audio)).unwrap();
            next_audio += 1;
        }
    }
    writer.finish().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    bytes
}

fn fragmented() -> Vec<Vec<u8>> {
    vec![
        written(Container::FMp4, VideoCodec::Av1),
        written(Container::FMp4, VideoCodec::H264),
    ]
}

fn matroska() -> Vec<Vec<u8>> {
    vec![
        written(Container::Mkv, VideoCodec::Av1),
        written(Container::Mkv, VideoCodec::H264),
    ]
}

#[test]
fn fuzz_the_fragmented_mp4_scanner() {
    let mut seeds = fragmented();
    // Classic MP4 is not fragmented: the scanner must refuse it cleanly.
    seeds.push(written(Container::Mp4, VideoCodec::Av1));
    assert!(scan_fragmented_mp4(&seeds[0]).is_ok());
    harness::check("mp4 scan", seeds, ITERATIONS, |input| {
        alloc::bounded("scan_fragmented_mp4", cap(input.len()), || {
            let _ = scan_fragmented_mp4(input);
        });
    });
}

#[test]
fn fuzz_the_fragmented_mp4_remux_planner() {
    let seeds = fragmented();
    assert!(plan_defragment(&mut Cursor::new(&seeds[0])).is_ok());
    harness::check("mp4 defragment", seeds, ITERATIONS, |input| {
        alloc::bounded("plan_defragment", cap(input.len()), || {
            let mut source = Cursor::new(input);
            if let Ok(plan) = plan_defragment(&mut source) {
                // A plan made from the input must copy only what is in it.
                let mut output = Vec::new();
                let _ = write_defragmented(&plan, &mut source, &mut output, &|| false);
            }
        });
    });
}

#[test]
fn fuzz_the_matroska_scanners() {
    let seeds = matroska();
    assert!(scan_matroska(&seeds[0]).is_ok());
    harness::check("matroska scan", seeds, ITERATIONS, |input| {
        alloc::bounded("scan_matroska", cap(input.len()), || {
            let _ = scan_matroska(input);
            let _ = scan_matroska_reader(&mut Cursor::new(input), MAX_ELEMENT);
        });
    });
}

#[test]
fn fuzz_the_matroska_remux_planner() {
    let seeds = matroska();
    assert!(plan_matroska_remux(&mut Cursor::new(&seeds[0])).is_ok());
    harness::check("matroska remux", seeds, ITERATIONS, |input| {
        alloc::bounded("plan_matroska_remux", cap(input.len()), || {
            let mut source = Cursor::new(input);
            if let Ok(plan) = plan_matroska_remux(&mut source) {
                let mut output = Vec::new();
                let _ = write_defragmented(&plan, &mut source, &mut output, &|| false);
            }
        });
    });
}

/// A Matroska element whose size says 2^56 - 2 bytes, in a 40-byte
/// file: the reader scanner must refuse it, not try to read it.
#[test]
fn a_lying_matroska_size_is_refused_without_allocating_it() {
    let mut input = vec![0x1A, 0x45, 0xDF, 0xA3, 0x01];
    input.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE]);
    input.resize(40, 0);
    alloc::bounded("scan_matroska_reader", 1 << 20, || {
        assert!(scan_matroska_reader(&mut Cursor::new(&input), MAX_ELEMENT).is_err());
        assert!(scan_matroska(&input).is_err());
    });
}

/// A box whose 64-bit size says 2^64 - 1 bytes.
#[test]
fn a_lying_mp4_box_size_is_refused_without_allocating_it() {
    let mut input = vec![0, 0, 0, 1];
    input.extend_from_slice(b"moov");
    input.extend_from_slice(&u64::MAX.to_be_bytes());
    input.resize(40, 0);
    alloc::bounded("mp4 readers", 1 << 20, || {
        assert!(scan_fragmented_mp4(&input).is_err());
        assert!(plan_defragment(&mut Cursor::new(&input)).is_err());
    });
}

/// The first track run of a recording set to announce 2^32 - 1 samples
/// without per-sample fields (the input that made the remux planner
/// allocate gigabytes): every fragmented MP4 reader must refuse it or
/// read it without holding more than for the file itself.
#[test]
fn a_track_run_announcing_2_32_samples_is_bounded_in_every_reader() {
    for mut file in fragmented() {
        let trun = file
            .windows(4)
            .position(|window| window == b"trun")
            .unwrap();
        file[trun + 4..trun + 8].fill(0);
        file[trun + 8..trun + 12].copy_from_slice(&u32::MAX.to_be_bytes());
        alloc::bounded("lying track run", cap(file.len()), || {
            let _ = scan_fragmented_mp4(&file);
            assert!(plan_defragment(&mut Cursor::new(&file)).is_err());
        });
    }
}

/// Decoders that would take every track: only the reader is tried here.
struct AnyTrack;

impl StemDecoders for AnyTrack {
    fn output(&self, _: &StemCodec, _: u16) -> Result<StemSample, StemRefusal> {
        Ok(StemSample::I16)
    }

    fn open(&self, codec: &StemCodec, _: u32, _: u16) -> Result<Box<dyn StemDecoder>, StemRefusal> {
        Err(StemRefusal::NoDecoder {
            codec: codec.name().to_owned(),
        })
    }
}

/// What the stem exporter reads of `file`, written at `path`, holding no
/// more than for the file itself.
fn stem_plan(path: &Path, file: &[u8]) -> Result<StemPlan, StemError> {
    std::fs::write(path, file).unwrap();
    let exporter = FileStemExporter::new(Arc::new(AnyTrack));
    alloc::bounded("stem reader", cap(file.len()), || exporter.plan(path))
}

/// A path of this test's own, for the files the stem exporter reads.
fn stem_path() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fuzz-readers");
    std::fs::create_dir_all(&dir).unwrap();
    let number = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("stems-{}-{number}", std::process::id()))
}

#[test]
fn fuzz_the_stem_reader() {
    let mut seeds = fragmented();
    seeds.push(written(Container::Mp4, VideoCodec::Av1));
    seeds.push(written(Container::Mov, VideoCodec::H264));
    seeds.extend(matroska());
    let path = stem_path();
    for seed in &seeds {
        assert_eq!(stem_plan(&path, seed).unwrap().tracks.len(), 1);
    }
    let file = path.clone();
    harness::check("stem reader", seeds, ITERATIONS, move |input| {
        let _ = stem_plan(&file, input);
    });
    let _ = std::fs::remove_file(&path);
}

/// Where the payload of each `kind` box after `from` starts.
fn payloads(file: &[u8], kind: [u8; 4], from: usize) -> Vec<usize> {
    (from..file.len() - 4)
        .filter(|&at| file[at..at + 4] == kind)
        .map(|at| at + 4)
        .collect()
}

fn put(file: &mut [u8], at: usize, value: u32) {
    file[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

/// A sample count that costs four bytes to write, whatever it says: in a
/// track run without per-sample fields, and in the sample tables of a
/// classic file, with one size for all and with a size table that is not
/// there. The small count comes first, so that a reader that believes it
/// fails here before it asks for the 64 GB of the other.
#[test]
fn a_lying_sample_count_is_refused_by_the_stem_reader() {
    let path = stem_path();
    for count in [2_000_000, u32::MAX] {
        for size in [0, 1, 16] {
            let mut runs = written(Container::FMp4, VideoCodec::Av1);
            for at in payloads(&runs, *b"trex", 0) {
                put(&mut runs, at + 16, size);
            }
            for at in payloads(&runs, *b"trun", 0) {
                put(&mut runs, at, 0);
                put(&mut runs, at + 4, count);
            }
            assert_eq!(
                stem_plan(&path, &runs),
                Err(StemError::NotFinished),
                "a run of {count} samples of {size} bytes"
            );

            let mut tables = written(Container::Mp4, VideoCodec::Av1);
            let sound = payloads(&tables, *b"soun", 0)[0];
            let sizes = payloads(&tables, *b"stsz", sound)[0];
            put(&mut tables, sizes + 4, size);
            put(&mut tables, sizes + 8, count);
            let times = payloads(&tables, *b"stts", sound)[0];
            put(&mut tables, times + 4, 1);
            put(&mut tables, times + 8, count);
            assert_eq!(
                stem_plan(&path, &tables),
                Err(StemError::NotFinished),
                "tables of {count} samples of {size} bytes"
            );
        }
    }
    let _ = std::fs::remove_file(&path);
}
