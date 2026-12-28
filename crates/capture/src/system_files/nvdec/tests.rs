//! Decoding through NVDEC, on an NVIDIA card.

use std::path::Path;

use openrecord_application::ports::decoding::DecodedVideo;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::program::VideoFileReader;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp, VideoFrame};

use super::super::media::Colour;
use super::super::tests::cards::{self, samples};
use super::super::tests::support::{ffmpeg, fixture, Folder};
use super::super::{video_decoding, OwnVideoFiles};
use super::*;

#[test]
#[ignore = "needs a graphics card that decodes H.264 through NVDEC"]
fn h264_is_decoded_as_ffmpeg_does_live() {
    cards::h264_is_decoded_as_ffmpeg_does(open);
}

#[test]
#[ignore = "needs a graphics card that decodes HEVC through NVDEC"]
fn hevc_is_decoded_as_ffmpeg_does_live() {
    cards::hevc_is_decoded_as_ffmpeg_does(open);
}

/// Through what opens files, which takes the first decoder there is.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn a_seek_gives_the_same_pictures_live() {
    cards::a_seek_gives_the_same_pictures();
}

/// Damaged pictures are left out, or shown damaged: the app goes on.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn damaged_pictures_are_survived_live() {
    cards::damaged_pictures_are_survived();
}

/// Passes with an NVIDIA card or without: it only says what there is.
#[test]
fn without_the_driver_the_sentence_names_the_format() {
    for (name, format) in [("h264", "H.264"), ("hevc", "HEVC")] {
        let path = fixture(&format!("nvenc/{name}_256x144_10f.mp4"));
        let container = cards::container(&path);
        match open(&container.tracks()[0]) {
            Ok(_) => println!("{format}: decoded by a card"),
            Err(reason) => {
                println!("{format}: refused");
                assert_eq!(
                    reason,
                    format!("This computer has no decoder for this video's format ({format}).")
                );
            }
        }
    }
}

/// A drawn video of `size`, made by ffmpeg's `codec` and `more`.
fn drawn(path: &Path, size: &str, codec: &str, more: &[&str]) -> bool {
    let source = format!("testsrc2=s={size}:r=30:d=2");
    let args = ["-f", "lavfi", "-i", &source, "-pix_fmt", "yuv420p"];
    ffmpeg(&[&args[..], &["-c:v", codec], more].concat(), path)
}

/// Every picture is held to the end, long after its place on the card was
/// given to others.
#[test]
#[ignore = "needs a graphics card that decodes H.264 through NVDEC"]
fn pictures_held_are_not_overwritten_live() {
    let folder = Folder::new("nvdec-held");
    let path = folder.0.join("a.mp4");
    assert!(drawn(&path, "642x362", "libx264", &["-bf", "3"]));
    let mut container = cards::container(&path);
    let mut decoder = open(&container.tracks()[0].clone()).unwrap();
    let mut held = Vec::new();
    while let Some(packet) = container.next(0).unwrap() {
        decoder.send(&packet).unwrap();
        held.extend(std::iter::from_fn(|| decoder.receive().unwrap()));
    }
    decoder.finish().unwrap();
    held.extend(std::iter::from_fn(|| decoder.receive().unwrap()));
    // The decoder ends before the pictures, and they are read elsewhere.
    drop(decoder);
    let held = std::thread::spawn(move || held.iter().map(samples).collect::<Vec<_>>().concat());
    assert!(held.join().unwrap() == cards::expected(&path, "nv12"));
}

/// The headers cut a picture on its left and top too.
#[test]
#[ignore = "needs a graphics card that decodes H.264 through NVDEC"]
fn a_picture_cut_on_every_side_is_as_ffmpeg_gives_it_live() {
    let folder = Folder::new("nvdec-crop");
    let (whole, cut) = (folder.0.join("a.mp4"), folder.0.join("b.mp4"));
    assert!(drawn(&whole, "640x368", "libx264", &["-bf", "2"]));
    let filter = "h264_metadata=crop_left=6:crop_right=10:crop_top=2:crop_bottom=12";
    let whole = whole.to_str().unwrap();
    assert!(ffmpeg(&["-i", whole, "-c", "copy", "-bsf:v", filter], &cut));
    assert!(cards::same(open, "cut", &cut, "nv12"));
}

/// Two streams one after the other through one decoder, as after a change
/// of settings: the second is of another size, and says so in its packets.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn the_size_changes_inside_a_stream_live() {
    let folder = Folder::new("nvdec-size");
    for (codec, name) in [("libx264", "h264"), ("libx265", "hevc")] {
        let mut decoder = None;
        for size in ["642x362", "320x240", "1280x720", "642x362"] {
            let path = folder.0.join(format!("{size}.{name}.ts"));
            assert!(drawn(&path, size, codec, &["-bf", "2"]));
            let mut container = cards::container(&path);
            let track = container.tracks()[0].clone();
            let decoder = decoder.get_or_insert_with(|| open(&track).unwrap());
            let mut out = Vec::new();
            // The last pictures of the stream before come with these.
            let mut take = |decoder: &mut dyn PictureDecoder| {
                while let Some(picture) = decoder.receive().unwrap() {
                    if format!("{}x{}", picture.size.0, picture.size.1) == size {
                        out.extend(samples(&picture));
                    }
                }
            };
            while let Some(packet) = container.next(0).unwrap() {
                decoder.send(&packet).unwrap();
                take(decoder.as_mut());
            }
            decoder.finish().unwrap();
            take(decoder.as_mut());
            assert!(out == cards::expected(&path, "nv12"), "{name} {size}");
        }
        println!("{name}: four sizes through one decoder");
    }
}

/// What the headers say of the colour is given, and nothing when they do
/// not.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn the_colour_of_the_headers_is_given_live() {
    let folder = Folder::new("nvdec-colour");
    let path = folder.0.join("a.mp4");
    for (codec, params) in [("libx264", "-x264-params"), ("libx265", "-x265-params")] {
        for (said, colour) in [
            (
                "keyint=20",
                // "Not said", for H.273.
                Colour {
                    primaries: 2,
                    transfer: 2,
                    matrix: 2,
                    full: None,
                },
            ),
            (
                "colorprim=bt709:transfer=bt709:colormatrix=smpte170m:range=pc",
                Colour {
                    primaries: 1,
                    transfer: 1,
                    matrix: 6,
                    full: Some(true),
                },
            ),
        ] {
            // ffmpeg does not know, so that the encoder alone says.
            let said = said.replace(
                "range=pc",
                if codec == "libx264" {
                    "fullrange=on"
                } else {
                    "range=full"
                },
            );
            assert!(drawn(&path, "320x240", codec, &[params, &said]));
            let mut container = cards::container(&path);
            let mut decoder = open(&container.tracks()[0].clone()).unwrap();
            while let Some(packet) = container.next(0).unwrap() {
                decoder.send(&packet).unwrap();
            }
            let given = decoder.receive().unwrap().expect("a picture").colour;
            println!("{codec} {said}: {given:?}");
            assert_eq!(given, colour);
        }
    }
}

/// A file cut short plays up to its last whole picture when its index comes
/// first, as every video here does, and is refused when the index is gone. A
/// packet cut short is an error.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn a_file_cut_short_is_survived_live() {
    let folder = Folder::new("nvdec-short");
    let path = folder.0.join("a.mp4");
    let half = |path: &Path| {
        let whole = std::fs::read(path).unwrap();
        folder.file("cut.mp4", &whole[..whole.len() / 2])
    };
    for codec in ["libx264", "libx265"] {
        assert!(drawn(&path, "642x362", codec, &["-movflags", "faststart"]));
        let mut stream = OwnVideoFiles.open(&half(&path)).unwrap();
        let mut pictures = 0;
        while stream.next_picture().unwrap().is_some() {
            pictures += 1;
        }
        println!("{codec}: {pictures} pictures of 60");
        assert!(pictures > 0 && pictures < 60);

        let mut container = cards::container(&path);
        let mut decoder = open(&container.tracks()[0].clone()).unwrap();
        let mut packet = container.next(0).unwrap().unwrap();
        packet.data.truncate(packet.data.len() / 2);
        assert_eq!(decoder.send(&packet), Err("a packet cut short"));

        assert!(drawn(&path, "642x362", codec, &[]));
        let refused = OwnVideoFiles.open(&half(&path)).err();
        assert_eq!(refused.as_deref(), Some("The video could not be opened."));
    }
}

/// Packets cut in half reach the driver, which cannot tell: with start codes
/// nothing says how long they were. It goes on, and the next whole pictures
/// come.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn packets_cut_short_are_survived_by_the_driver_live() {
    let folder = Folder::new("nvdec-halves");
    let path = folder.0.join("a.ts");
    for codec in ["libx264", "libx265"] {
        assert!(drawn(&path, "642x362", codec, &["-g", "20", "-bf", "2"]));
        let mut container = cards::container(&path);
        let mut decoder = open(&container.tracks()[0].clone()).unwrap();
        let (mut faults, mut pictures, mut last) = (0, 0, 0);
        let mut number = 0;
        while let Some(mut packet) = container.next(0).unwrap() {
            // The keyframes too: 0 and 20 are, 40 is whole.
            if number < 40 && number % 4 == 0 {
                packet.data.truncate(packet.data.len() / 2);
            }
            number += 1;
            faults += u32::from(decoder.send(&packet).is_err());
            while let Some(picture) = decoder.receive().unwrap() {
                assert_eq!(samples(&picture).len(), 642 * 362 * 3 / 2);
                pictures += 1;
                last = last.max(picture.at);
            }
        }
        faults += u32::from(decoder.finish().is_err());
        while let Some(picture) = decoder.receive().unwrap() {
            pictures += 1;
            last = last.max(picture.at);
        }
        println!("{codec}: {pictures} pictures of {number}, {faults} faults, the last at {last}");
        assert_eq!(number, 60);
        assert!(pictures >= 20);
    }
}

/// Opened and closed on several threads, again and again: a context is
/// left current on none.
#[test]
#[ignore = "needs a graphics card that decodes H.264 through NVDEC"]
fn no_context_stays_on_a_thread_live() {
    let folder = Folder::new("nvdec-threads");
    let path = folder.0.join("a.mp4");
    assert!(drawn(&path, "320x240", "libx264", &["-bf", "2"]));
    let expected = cards::expected(&path, "nv12");
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..5 {
                    let pictures = cards::decoded(open, &path);
                    let all: Vec<u8> = pictures.into_iter().flat_map(|(_, data)| data).collect();
                    assert!(all == expected);
                    assert!(card::current().is_null());
                }
            });
        }
    });
}

/// NVENC's packets through the port of Instant Delay, which gives each
/// picture as soon as its packet is there, and goes on after a flush.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through NVDEC"]
fn instant_delay_decodes_a_stream_live() {
    for (codec, name) in [
        (VideoCodec::H264, "nvenc/h264_256x144_10f.mp4"),
        (VideoCodec::Hevc, "nvenc/hevc_256x144_10f.mp4"),
    ] {
        let path = fixture(name);
        let mut container = cards::container(&path);
        let video = DecodedVideo {
            codec,
            width: 256,
            height: 144,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            codec_config: Some(container.tracks()[0].setup.clone().into()),
        };
        let mut packets = Vec::new();
        while let Some(packet) = container.next(0).unwrap() {
            packets.push(EncodedPacket {
                video_codec: Some(codec),
                framing: PacketFraming::LengthPrefixed4,
                pts: Timestamp::from_nanos(packet.at),
                dts: Timestamp::from_nanos(packet.from.unwrap_or(packet.at)),
                is_keyframe: packet.key,
                data: packet.data.into(),
            });
        }
        let mut decoder = video_decoding().open(&video).unwrap();
        let expected = cards::expected(&path, "nv12");
        for round in 0..2 {
            let mut frames = Vec::new();
            let mut waiting = 0;
            for (fed, packet) in (1..).zip(&packets) {
                decoder.feed(packet).unwrap();
                decoder.drain(&mut frames).unwrap();
                waiting = waiting.max(fed - frames.len());
            }
            decoder.flush(&mut frames).unwrap();
            println!("{codec:?}, round {round}: at most {waiting} pictures wait");
            assert_eq!(waiting, 0);
            let mut all = Vec::new();
            for (frame, packet) in frames.iter().zip(&packets) {
                let VideoFrame::Cpu { data, pts, .. } = frame else {
                    panic!("a picture in memory");
                };
                assert_eq!(*pts, packet.pts);
                all.extend_from_slice(data);
            }
            assert!(all == expected, "{codec:?}, round {round}");
        }
    }
}
