//! On a graphics card, against ffmpeg's own decoder: both codecs say every
//! sample exactly, so the pictures are the same to the last bit.
//!
//! An AMD driver reached through Direct3D 12 (WSL) gets the weights of
//! `matrix` wrong, and so it does for ffmpeg.

use std::path::Path;
use std::process::Command;

use super::super::containers;
use super::super::media::Container;
use super::super::source::Seekable;
use super::super::tests::{
    play_damaged,
    support::{ffmpeg, fixture, Folder},
};
use super::*;

fn container(path: &Path) -> Box<dyn Container> {
    let file = std::fs::File::open(path).unwrap();
    containers::open(Box::new(Seekable::new(file).unwrap())).unwrap()
}

/// Every picture of `path` as the card decodes it: its time, and its
/// planes one after the other.
fn decoded(path: &Path) -> Vec<(i64, Vec<u8>)> {
    let mut container = container(path);
    let track = container.tracks()[0].clone();
    let mut decoder = open(&track).unwrap();
    let mut out = Vec::new();
    let mut take = |decoder: &mut dyn PictureDecoder| {
        while let Some(picture) = decoder.receive().unwrap() {
            let planes = picture.surface.planes().expect("a picture read back");
            out.push((picture.at, [planes.luma, planes.chroma].concat()));
        }
    };
    while let Some(packet) = container.next(0).unwrap() {
        decoder.send(&packet).unwrap();
        take(decoder.as_mut());
    }
    decoder.finish().unwrap();
    take(decoder.as_mut());
    out
}

/// What ffmpeg's decoder in software makes of `path`.
fn expected(path: &Path, format: &str) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            format,
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}

/// Whether every picture is the same; what is not is said.
#[must_use]
fn same(name: &str, path: &Path, format: &str) -> bool {
    let pictures = decoded(path);
    assert!(pictures.is_sorted_by(|a, b| a.0 < b.0), "{name}: in order");
    let size = pictures[0].1.len();
    let expected = expected(path, format);
    assert_eq!(pictures.len(), expected.len() / size, "{name}: pictures");
    let mut all = true;
    for (number, ((_, ours), theirs)) in pictures.iter().zip(expected.chunks(size)).enumerate() {
        let wrong = ours.iter().zip(theirs).filter(|(a, b)| a != b).count();
        if wrong > 0 {
            println!("{name}: {wrong} samples differ in picture {number}");
            all = false;
            break;
        }
    }
    println!(
        "{name}: {} pictures, the same as ffmpeg's: {all}",
        pictures.len()
    );
    all
}

const SOURCE: [&str; 4] = ["-f", "lavfi", "-i", "testsrc2=s=642x362:r=30:d=2"];

#[test]
#[ignore = "needs a graphics card that decodes H.264 through VA-API"]
fn h264_is_decoded_as_ffmpeg_does_live() {
    let mut all = same("NVENC's", &fixture("nvenc/h264_256x144_10f.mp4"), "nv12");
    let folder = Folder::new("vaapi-h264");
    for (name, params) in [
        (
            "main",
            "keyint=20:bframes=3:b-pyramid=normal:ref=4:weightp=2:weightb=1",
        ),
        (
            "deep",
            "keyint=30:bframes=8:b-adapt=2:ref=16:slices=4:direct=temporal",
        ),
        (
            "spatial",
            "keyint=30:bframes=5:ref=5:direct=spatial:me=umh:partitions=all",
        ),
        ("matrix", "keyint=30:cqm=jvt:8x8dct=1:open-gop=1:bframes=3"),
        ("plain", "cabac=0:bframes=0:8x8dct=0:weightp=0:deblock=-2,1"),
        (
            "intra",
            "constrained-intra=1:chroma-qp-offset=4:no-deblock=1",
        ),
    ] {
        let path = folder.0.join("a.mp4");
        let codec = [
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-x264-params",
            params,
        ];
        // It fades, for the weights to be used.
        let args = [&SOURCE[..], &["-vf", "fade=in:0:30"], &codec].concat();
        if ffmpeg(&args, &path) {
            all &= same(name, &path, "nv12");
        }
    }
    assert!(all);
}

#[test]
#[ignore = "needs a graphics card that decodes HEVC through VA-API"]
fn hevc_is_decoded_as_ffmpeg_does_live() {
    let mut all = same("NVENC's", &fixture("nvenc/hevc_256x144_10f.mp4"), "nv12");
    let folder = Folder::new("vaapi-hevc");
    for (name, format, params) in [
        ("main", "yuv420p", "keyint=20:bframes=4:weightb=1:weightp=1"),
        (
            "open",
            "yuv420p",
            "keyint=20:open-gop=1:b-pyramid=1:slices=3",
        ),
        (
            "lists",
            "yuv420p",
            "scaling-list=default:amp=1:rect=1:tskip=1",
        ),
        ("small", "yuv420p", "ctu=16:wpp=0:sao=0:deblock=-2,1"),
        ("ten bits", "yuv420p10le", "keyint=20:bframes=4"),
    ] {
        let path = folder.0.join("a.mp4");
        let params = format!("{params}:log-level=none");
        let codec = [
            "-pix_fmt",
            format,
            "-c:v",
            "libx265",
            "-x265-params",
            &params,
        ];
        let args = [&SOURCE[..], &["-vf", "fade=in:0:30"], &codec].concat();
        if ffmpeg(&args, &path) {
            let planes = if format == "yuv420p" {
                "nv12"
            } else {
                "p010le"
            };
            all &= same(name, &path, planes);
        }
    }
    assert!(all);
}

/// Anywhere in the file, the picture that shows then comes, the same as
/// when the file plays from its start.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through VA-API"]
fn a_seek_gives_the_same_pictures_live() {
    use super::super::OwnVideoFiles;
    use openrecord_application::ports::program::VideoFileReader;
    use openrecord_media_core::VideoFrame;

    let folder = Folder::new("vaapi-seek");
    for (codec, option, params) in [
        ("libx264", "-x264-params", "keyint=20:bframes=3:open-gop=1"),
        (
            "libx265",
            "-x265-params",
            "keyint=20:bframes=4:open-gop=1:log-level=none",
        ),
    ] {
        for name in ["a.mp4", "a.mkv", "a.ts"] {
            let path = folder.0.join(name);
            let codec = ["-pix_fmt", "yuv420p", "-c:v", codec, option, params];
            if !ffmpeg(&[&SOURCE[..], &codec].concat(), &path) {
                continue;
            }
            let bytes = |frame: &VideoFrame| match frame {
                VideoFrame::Cpu { data, .. } => data.clone(),
                VideoFrame::Gpu { .. } => panic!("a picture in memory"),
            };
            let mut stream = OwnVideoFiles.open(&path).unwrap();
            let mut all = Vec::new();
            while let Some(picture) = stream.next_picture().unwrap() {
                all.push((picture.at_ns, bytes(&picture.frame)));
            }
            assert_eq!(all.len(), 60, "{name}");
            for wanted in [31, 5, 59, 22, 40, 0] {
                stream.seek(all[wanted].0 + 10_000_000).unwrap();
                for (at, data) in all.iter().skip(wanted).take(12) {
                    let picture = stream.next_picture().unwrap().expect("a picture");
                    assert_eq!(picture.at_ns, *at, "{name} from {wanted}");
                    assert!(bytes(&picture.frame) == *data, "{name} from {wanted}: {at}");
                }
            }
            println!("{params} in {name}: every place gives its picture");
        }
    }
}

#[test]
fn without_a_card_the_sentence_names_the_format() {
    let mut track = Track::new(Codec::H264);
    // A size no card decodes.
    track.setup = vec![1, 100, 0, 31, 0xFF, 0xE1, 0, 0, 0];
    if let Err(reason) = open(&track) {
        assert_eq!(
            reason,
            "This computer has no decoder for this video's format (H.264)."
        );
    }
}

/// Damaged pictures are left out, or shown damaged: the app goes on.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through VA-API"]
fn damaged_pictures_are_survived_live() {
    let folder = Folder::new("vaapi-damage");
    for (codec, option, params) in [
        ("libx264", "-x264-params", "keyint=20:bframes=3"),
        (
            "libx265",
            "-x265-params",
            "keyint=20:bframes=4:log-level=none",
        ),
    ] {
        let path = folder.0.join("a.mp4");
        let codec = ["-pix_fmt", "yuv420p", "-c:v", codec, option, params];
        if ffmpeg(&[&SOURCE[..], &codec].concat(), &path) {
            play_damaged(&folder, &std::fs::read(&path).unwrap());
        }
    }
}
