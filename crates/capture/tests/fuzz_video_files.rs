//! Malformed and randomized video files (`docs/security/fuzzing.md`):
//! a video file source reads any file the user picks with Media
//! Foundation's source reader and the system's decoders (ADR-0193). The
//! parsers and decoders are Windows' own; what is checked here is that
//! Open Record lives through what they answer.
//!
//! The seeds are small files of this workspace: H.264 in fragmented MP4,
//! and AV1 with AAC in classic MP4 and Matroska. The cases are those files
//! cut short and mutated. Each is opened, read to its end or to a bound,
//! sought and read again:
//!
//! - no panic and no hang;
//! - every picture is a whole BGRA picture of the size it says, at most
//!   one of the reader's documented ends stops it (the end, or a
//!   sentence), and no sentence names the file or its folder;
//! - the good file still plays afterwards, in the same process.
//!
//! Decoding happens on the CPU: the reader is given no Direct3D device.

#![cfg(windows)]

#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::path::{Path, PathBuf};

use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};
use openrecord_capture::video_file::MediaFoundationVideoFiles;
use openrecord_media_core::{PixelFormat, VideoFrame};

/// The extension each seed's file takes, with the seed.
const SEEDS: [(&str, &[u8]); 3] = [
    (
        "mp4",
        include_bytes!("../../../tests/fixtures/nvenc/h264_256x144_10f.mp4"),
    ),
    (
        "mp4",
        include_bytes!("../../muxing/tests/fixtures/golden/av1-aac.mp4"),
    ),
    (
        "mkv",
        include_bytes!("../../muxing/tests/fixtures/golden/av1-aac.mkv"),
    ),
];

/// Lengths each seed is cut at.
const CUTS: usize = 24;

/// Random files unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise: each
/// starts the system's decoders, so the default run stays short.
const ITERATIONS: usize = 90;

/// Most pictures read of one file; the seeds hold ten at most.
const MOST_PICTURES: usize = 40;

/// Pictures larger than this are a decoder's answer to a mutated size.
const MOST_PIXELS: u64 = 8192 * 8192;

fn check_sentence(sentence: &str, file: &Path) {
    assert!(!sentence.trim().is_empty(), "an empty refusal");
    for part in [file.file_name(), file.parent().and_then(Path::file_name)] {
        let part = part.expect("a part").to_string_lossy();
        assert!(!sentence.contains(&*part), "{sentence}");
    }
}

/// Read at most [`MOST_PICTURES`]; how many came.
fn read(stream: &mut dyn VideoFileStream, file: &Path) -> usize {
    for count in 0..MOST_PICTURES {
        let picture = match stream.next_picture() {
            Ok(Some(picture)) => picture,
            Ok(None) => return count,
            Err(sentence) => {
                check_sentence(&sentence, file);
                return count;
            }
        };
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = &picture.frame
        else {
            panic!("a picture outside the CPU");
        };
        assert_eq!(*format, PixelFormat::Bgra8);
        assert!(*width > 0 && *height > 0 && *stride >= *width * 4);
        assert!(u64::from(*width) * u64::from(*height) <= MOST_PIXELS);
        assert!(data.len() >= (*stride as usize) * (*height as usize - 1) + *width as usize * 4);
    }
    MOST_PICTURES
}

/// Open `file`, read it, go back into it and read it again; how many
/// pictures the first reading gave.
fn play(file: &Path) -> usize {
    let mut stream = match MediaFoundationVideoFiles::new().open(file) {
        Ok(stream) => stream,
        Err(sentence) => {
            check_sentence(&sentence, file);
            return 0;
        }
    };
    let count = read(stream.as_mut(), file);
    let length = stream.info().duration_ns.unwrap_or(0);
    for at in [length / 2, u64::MAX] {
        match stream.seek(at) {
            Ok(()) => {
                read(stream.as_mut(), file);
            }
            Err(sentence) => check_sentence(&sentence, file),
        }
    }
    count
}

#[test]
fn fuzz_video_files_play_or_are_refused() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("fuzz-video-files-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // One byte in front says which seed, and so which extension.
    let seeds = SEEDS
        .iter()
        .enumerate()
        .map(|(index, (_, bytes))| {
            let mut seed = vec![u8::try_from(index).unwrap()];
            seed.extend_from_slice(bytes);
            seed
        })
        .collect();
    let dir = folder.clone();
    let write = move |input: &[u8]| {
        let (seed, bytes) = input.split_first().map_or((0, input), |(s, b)| (*s, b));
        let extension = SEEDS[usize::from(seed) % SEEDS.len()].0;
        let file = dir.join(format!("a-private-name.{extension}"));
        std::fs::write(&file, bytes).unwrap();
        file
    };
    // Read whole first: ten pictures, or none on a system without the
    // decoder.
    let mut whole = vec![0];
    whole.extend_from_slice(SEEDS[0].1);
    let before = play(&write(&whole));
    assert!(before == 10 || before == 0, "{before} pictures");

    let write_case = write.clone();
    let cases = harness::check_with(
        "video files",
        seeds,
        CUTS,
        ITERATIONS,
        harness::mutate,
        move |input| {
            play(&write_case(input));
        },
    );
    assert!(cases > ITERATIONS);

    // It plays as before: nothing above broke the decoders of this
    // process.
    assert_eq!(play(&write(&whole)), before);
    std::fs::remove_dir_all(&folder).unwrap();
}
