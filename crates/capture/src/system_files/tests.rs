//! The readers of this module, on files written by this project's own
//! encoders and muxers (the tests of each part are beside it).

#[cfg(target_os = "linux")]
pub(super) mod cards;
pub(super) mod support;

use std::path::Path;

use openrecord_application::ports::encoding::AudioCodec;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};

use super::{refusals, sound, OwnVideoFiles};
use support::{ffmpeg, grey, luma, middle, Folder, PICTURES, SIZE};

fn open(path: &Path) -> Box<dyn VideoFileStream> {
    OwnVideoFiles.open(path).unwrap()
}

/// Which picture of the fixture `next_picture` gives.
fn next(stream: &mut dyn VideoFileStream) -> Option<(u32, u64)> {
    let picture = stream.next_picture().unwrap()?;
    assert_eq!(picture.frame.size(), SIZE);
    let [blue, green, red, alpha] = middle(&picture.frame);
    assert_eq!(alpha, 255);
    let number = (0..PICTURES)
        .min_by_key(|&number| grey(luma(number)).abs_diff(green))
        .unwrap();
    for channel in [blue, green, red] {
        assert!(
            channel.abs_diff(grey(luma(number))) <= 2,
            "{channel} for {number}"
        );
    }
    Some((number, picture.at_ns))
}

fn at(number: u32) -> u64 {
    u64::from(number) * 1_000_000_000 / 30
}

const ALL: [Container; 5] = [
    Container::FMp4,
    Container::Mp4,
    Container::Mov,
    Container::Mkv,
    Container::WebM,
];

#[test]
fn every_picture_of_every_container_comes_at_its_time() {
    let folder = Folder::new("pictures");
    let sound = support::sound(AudioCodec::Opus);
    for container in ALL {
        // MOV does not hold Opus.
        let sound = (container != Container::Mov).then_some(&sound);
        let path = folder.file("file", &support::write(container, sound));
        let mut stream = open(&path);
        let info = stream.info();
        assert_eq!((info.width, info.height), SIZE);
        assert_eq!(info.has_audio, sound.is_some());
        let length = info.duration_ns.expect("a length");
        assert!(
            length.abs_diff(2_000_000_000) < 30_000_000,
            "{container:?}: {length}"
        );
        for number in 0..PICTURES {
            let (shown, at_ns) = next(stream.as_mut()).expect("a picture");
            assert_eq!(shown, number, "{container:?}");
            // Matroska keeps milliseconds.
            assert!(
                at_ns.abs_diff(at(number)) < 1_000_000,
                "{container:?}: {at_ns}"
            );
        }
        assert_eq!(next(stream.as_mut()), None, "{container:?}");
    }
}

#[test]
fn a_seek_gives_the_picture_showing_then_and_goes_on() {
    let folder = Folder::new("seek");
    for container in ALL {
        let path = folder.file("file", &support::write(container, None));
        let mut stream = open(&path);
        for wanted in [37, 3, 15, 59, 0, 44] {
            // Half a picture later, it still shows.
            stream.seek(at(wanted) + 16_000_000).unwrap();
            assert_eq!(next(stream.as_mut()).unwrap().0, wanted, "{container:?}");
            let after = next(stream.as_mut()).map(|(number, _)| number);
            assert_eq!(after, (wanted < 59).then_some(wanted + 1), "{container:?}");
        }
        stream.seek(60_000_000_000).unwrap();
        assert_eq!(next(stream.as_mut()).unwrap().0, 59, "past the end");
        stream.seek(0).unwrap();
        assert_eq!(next(stream.as_mut()).unwrap().0, 0);
        stream.skip_to(at(20) + 1_000_000);
        assert_eq!(next(stream.as_mut()).unwrap().0, 20);
        assert_eq!(next(stream.as_mut()).unwrap().0, 21);
    }
}

#[test]
fn a_recording_that_was_cut_short_plays_up_to_there() {
    let folder = Folder::new("cut");
    let sound = support::sound(AudioCodec::Opus);
    for container in [Container::FMp4, Container::Mkv] {
        let whole = support::write(container, Some(&sound));
        for part in [2, 3] {
            let cut = &whole[..whole.len() * part / 4];
            let mut stream = open(&folder.file("file", cut));
            let mut count = 0;
            while let Some((number, _)) = next(stream.as_mut()) {
                assert_eq!(number, count, "{container:?}");
                count += 1;
            }
            println!("{container:?} cut at {part}/4: {count} pictures");
            assert!(count > 0 && count < PICTURES, "{container:?}: {count}");
            stream.seek(0).unwrap();
            assert_eq!(next(stream.as_mut()).unwrap().0, 0);
        }
    }
}

#[test]
fn what_is_no_video_is_refused_in_one_sentence() {
    let folder = Folder::new("refusals");
    let refusal = |path: &Path| OwnVideoFiles.open(path).err().expect("refused");
    assert_eq!(
        refusal(&folder.0.join("gone.mp4")),
        "The video file is missing."
    );
    assert_eq!(refusal(&folder.0), "This is a folder, not a video file.");
    let text = folder.file("text.mp4", b"not a video at all");
    assert_eq!(refusal(&text), refusals::UNKNOWN_KIND);
    assert_eq!(refusal(&folder.file("empty", b"")), refusals::UNKNOWN_KIND);
    let vp9 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hdr/hdr10_vp9.webm");
    assert_eq!(
        refusal(&vp9),
        "This computer has no decoder for this video's format (VP9)."
    );
}

/// Files damaged anywhere are refused or cut short, never a panic nor a
/// read without end.
#[test]
fn damaged_files_are_survived() {
    let folder = Folder::new("damage");
    let sounds = [AudioCodec::Opus, AudioCodec::Flac].map(support::sound);
    for container in [Container::FMp4, Container::Mp4, Container::Mkv] {
        let sound = &sounds[usize::from(container == Container::Mkv)];
        let whole = support::write(container, Some(sound));
        play_damaged(&folder, &whole);
    }
}

/// Play forty damaged copies of the file `whole`: nothing is asked of
/// them but to end.
pub(super) fn play_damaged(folder: &Folder, whole: &[u8]) {
    let mut seed = 0x2545_F491_u32;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    for round in 0..40 {
        let mut bytes = whole.to_vec();
        // The headers are at the start, or at the end.
        let within = if round % 2 == 0 { 2_048 } else { bytes.len() };
        for _ in 0..=round / 4 {
            let place = random(within.min(whole.len()));
            bytes[place] = random(256).to_le_bytes()[0];
        }
        let path = folder.file("file", &bytes);
        if let Ok(mut stream) = OwnVideoFiles.open(&path) {
            for _ in 0..200 {
                if !matches!(stream.next_picture(), Ok(Some(_))) {
                    break;
                }
            }
            let _ = stream.seek(1_000_000_000);
            let _ = stream.next_picture();
        }
        if let Ok(mut sound) = super::audio_files().open(&path) {
            let mut out = vec![0.0; 9_600];
            for _ in 0..100 {
                if !matches!(sound.read(&mut out), Ok(1..)) {
                    break;
                }
            }
        }
    }
}

#[test]
fn ten_bits_and_hdr_are_brought_to_sdr() {
    let hdr = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hdr/hdr10_av1.mp4");
    let mut stream = open(&hdr);
    let picture = stream.next_picture().unwrap().expect("a picture");
    let info = stream.info();
    assert_eq!(picture.frame.size(), (info.width, info.height));
    assert_eq!(middle(&picture.frame)[3], 255);
}

#[test]
fn the_sound_of_a_video_alone_has_no_picture() {
    let folder = Folder::new("no-video");
    let sound = support::sound(AudioCodec::Flac);
    let flac = sound::tests::flac_file(&sound);
    let refused = OwnVideoFiles.open(&folder.file("sound.flac", &flac));
    assert_eq!(refused.err().as_deref(), Some("This file has no video."));
}

#[test]
#[ignore = "measures how long 1080p pictures take; run it in release"]
fn a_1080p_video_takes() {
    let folder = Folder::new("measure");
    let source = "testsrc2=s=1920x1080:r=60:d=4";
    for (name, codec) in [
        ("AV1", &["-c:v", "libsvtav1", "-preset", "8"][..]),
        ("H.264", &["-c:v", "libx264", "-preset", "fast"]),
        ("HEVC", &["-c:v", "libx265", "-preset", "fast"]),
    ] {
        let path = folder.0.join("a.mp4");
        let args = [
            "-f", "lavfi", "-i", source, "-pix_fmt", "yuv420p", "-b:v", "8M",
        ];
        if !ffmpeg(&[&args[..], codec].concat(), &path) {
            continue;
        }
        let mut stream = match OwnVideoFiles.open(&path) {
            Ok(stream) => stream,
            Err(reason) => {
                println!("{name}: {reason}");
                continue;
            }
        };
        let started = std::time::Instant::now();
        let mut pictures = 0_u32;
        while stream.next_picture().unwrap().is_some() {
            pictures += 1;
        }
        let each = started.elapsed() / pictures;
        println!("{name}: {pictures} pictures of 1080p, {each:?} each");
    }
}
