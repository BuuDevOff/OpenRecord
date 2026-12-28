//! Apple's decoders against ffmpeg's: both codecs say every sample
//! exactly, so the pictures are the same to the last bit.

use std::path::Path;
use std::process::Command;

use openrecord_application::ports::audio_engine::AudioFileDecoder;
use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};
use openrecord_media_core::VideoFrame;

use super::super::tests::{
    play_damaged,
    support::{ffmpeg, fixture, Folder},
};
use super::super::video::PictureDecoder;
use super::super::{containers, media::Track, source::Seekable, OwnVideoFiles};
use super::files::{AppleSoundFiles, AppleVideoFiles};

const SOURCE: [&str; 4] = ["-f", "lavfi", "-i", "testsrc2=s=642x362:r=30:d=2"];

/// Every picture of `path` as VideoToolbox decodes it, its rows without a
/// gap: luma, then chroma.
fn decoded(path: &Path) -> Vec<Vec<u8>> {
    let file = Seekable::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut container = containers::open(Box::new(file)).unwrap();
    let track: Track = container.tracks()[0].clone();
    let mut decoder = super::video_toolbox::open(&track).unwrap();
    let mut out = Vec::new();
    let mut last = i64::MIN;
    let mut take = |decoder: &mut dyn PictureDecoder| {
        while let Some(picture) = decoder.receive().unwrap() {
            assert!(picture.at > last, "in order");
            last = picture.at;
            let planes = picture.surface.planes().expect("a picture read back");
            let bytes = if planes.ten { 2 } else { 1 };
            let row = picture.size.0 as usize * bytes;
            let rows = picture.size.1 as usize;
            let luma = planes.luma.chunks(planes.luma_pitch).take(rows);
            let chroma = planes
                .chroma
                .chunks(planes.chroma_pitch)
                .take(rows.div_ceil(2));
            out.push(
                luma.chain(chroma)
                    .flat_map(|line| &line[..row])
                    .copied()
                    .collect(),
            );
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

/// Whether every picture is the same as ffmpeg's; what is not is said.
#[must_use]
fn same(name: &str, path: &Path, format: &str) -> bool {
    let ours = decoded(path);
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
    let theirs = output.stdout.chunks(ours[0].len());
    assert_eq!(ours.len(), theirs.len(), "{name}: pictures");
    let differ = ours
        .iter()
        .zip(theirs)
        .filter(|(ours, theirs)| ours != theirs);
    let differ = differ.count();
    println!("{name}: {} pictures, {differ} not as ffmpeg's", ours.len());
    differ == 0
}

#[test]
fn h264_and_hevc_are_decoded_as_ffmpeg_does() {
    let folder = Folder::new("apple");
    let path = folder.0.join("a.mp4");
    let mut all = true;
    for (name, format, codec, option, params) in [
        (
            "main",
            "yuv420p",
            "libx264",
            "-x264-params",
            "keyint=20:bframes=3:ref=4",
        ),
        (
            "deep",
            "yuv420p",
            "libx264",
            "-x264-params",
            "bframes=8:b-adapt=2:ref=16:slices=4",
        ),
        (
            "matrix",
            "yuv420p",
            "libx264",
            "-x264-params",
            "keyint=30:cqm=jvt:open-gop=1",
        ),
        (
            "plain",
            "yuv420p",
            "libx264",
            "-x264-params",
            "cabac=0:bframes=0:8x8dct=0",
        ),
        (
            "hevc",
            "yuv420p",
            "libx265",
            "-x265-params",
            "keyint=20:bframes=4:open-gop=1",
        ),
        (
            "lists",
            "yuv420p",
            "libx265",
            "-x265-params",
            "scaling-list=default:slices=3",
        ),
        (
            "ten bits",
            "yuv420p10le",
            "libx265",
            "-x265-params",
            "keyint=20:bframes=4",
        ),
    ] {
        let codec = ["-pix_fmt", format, "-c:v", codec, option, params];
        if ffmpeg(
            &[&SOURCE[..], &["-vf", "fade=in:0:30"], &codec].concat(),
            &path,
        ) {
            let format = if format == "yuv420p" {
                "nv12"
            } else {
                "p010le"
            };
            all &= same(name, &path, format);
        }
    }
    assert!(all);
}

#[test]
fn a_file_of_this_project_is_decoded() {
    for name in ["nvenc/h264_256x144_10f.mp4", "nvenc/hevc_256x144_10f.mp4"] {
        assert_eq!(decoded(&fixture(name)).len(), 10, "{name}");
    }
}

fn bytes(frame: &VideoFrame) -> std::sync::Arc<[u8]> {
    match frame {
        VideoFrame::Cpu { data, .. } => data.clone(),
        VideoFrame::Gpu { .. } => panic!("a picture in memory"),
    }
}

/// Anywhere in the file, the picture that shows then comes, the same as
/// when the file plays from its start.
fn seeks(name: &str, stream: &mut dyn VideoFileStream) {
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
    stream.seek(60_000_000_000).unwrap();
    let last = stream.next_picture().unwrap().expect("the last picture");
    assert_eq!(last.at_ns, all[59].0, "{name}: past the end");
    assert!(stream.next_picture().unwrap().is_none(), "{name}");
}

#[test]
fn a_seek_gives_the_same_pictures() {
    let folder = Folder::new("apple-seek");
    for (codec, option, params) in [
        ("libx264", "-x264-params", "keyint=20:bframes=3:open-gop=1"),
        ("libx265", "-x265-params", "keyint=20:bframes=4:open-gop=1"),
    ] {
        for name in ["a.mp4", "a.mkv", "a.ts"] {
            let path = folder.0.join(name);
            let codec = ["-pix_fmt", "yuv420p", "-c:v", codec, option, params];
            if ffmpeg(&[&SOURCE[..], &codec].concat(), &path) {
                println!("{params} in {name}");
                seeks(name, OwnVideoFiles.open(&path).unwrap().as_mut());
            }
        }
    }
}

/// `ProRes` is read by AVFoundation alone.
#[test]
fn what_nothing_here_reads_is_given_to_avfoundation() {
    let folder = Folder::new("apple-other");
    let path = folder.0.join("a.mov");
    let codec = [
        "-c:v",
        "prores_ks",
        "-pix_fmt",
        "yuv422p10le",
        "-vendor",
        "apl0",
    ];
    if ffmpeg(&[&SOURCE[..], &codec].concat(), &path) {
        assert!(OwnVideoFiles.open(&path).is_err());
        let mut stream = AppleVideoFiles.open(&path).unwrap();
        let info = stream.info();
        assert_eq!((info.width, info.height, info.has_audio), (642, 362, false));
        assert!(info.duration_ns.unwrap().abs_diff(2_000_000_000) < 40_000_000);
        seeks("ProRes", stream.as_mut());
    }
    let path = folder.0.join("a.m4a");
    let source = "aevalsrc='0.5*between(t,1,1.1)*sin(2*PI*1000*t)':s=44100:d=2";
    let args = ["-f", "lavfi", "-i", source, "-c:a", "alac"];
    if ffmpeg(&args, &path) {
        let mut sound = AppleSoundFiles.open(&path).unwrap();
        let mut all = vec![0.0; 2 * 110_000];
        let mut frames = 0;
        while frames < 110_000 {
            match sound.read(&mut all[2 * frames..]).unwrap() {
                0 => break,
                more => frames += more,
            }
        }
        let loud = |all: &[f32]| all.iter().position(|x| x.abs() > 0.2).unwrap() / 2;
        println!("ALAC: {frames} frames, heard from {}", loud(&all));
        assert!(frames.abs_diff(96_000) < 100, "{frames}");
        assert!(loud(&all).abs_diff(48_000) < 60, "{}", loud(&all));
        sound.seek(47_000).unwrap();
        let mut after = vec![0.0; 2 * 4_000];
        assert_eq!(sound.read(&mut after).unwrap(), 4_000);
        assert!((loud(&after) + 47_000).abs_diff(loud(&all)) <= 2);
    }
}

#[test]
fn a_file_nobody_reads_keeps_its_reason() {
    let folder = Folder::new("apple-none");
    let path = folder.file("a.mov", b"nothing of the kind");
    assert_eq!(
        AppleVideoFiles.open(&path).err().as_deref(),
        Some("This computer cannot read this kind of file.")
    );
    assert!(AppleSoundFiles.open(&path).is_err());
}

/// Damaged pictures are left out, or shown damaged: the app goes on.
#[test]
fn damaged_pictures_are_survived() {
    let folder = Folder::new("apple-damage");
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
