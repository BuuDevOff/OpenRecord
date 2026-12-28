use openrecord_media_core::FrameRate;

use super::super::tests::support::{self, luma, BEEP, PICTURES, RATE, SIZE};
use super::*;

fn av1() -> DecodedVideo {
    DecodedVideo {
        codec: VideoCodec::Av1,
        width: SIZE.0,
        height: SIZE.1,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        codec_config: Some(support::av1().1.clone()),
    }
}

#[test]
fn the_pictures_of_a_stream_come_back_with_their_times() {
    let packets = &support::av1().0;
    let mut decoder = StreamVideoDecoding.open(&av1()).unwrap();
    let mut frames = Vec::new();
    for packet in packets {
        decoder.feed(packet).unwrap();
        decoder.drain(&mut frames).unwrap();
    }
    decoder.flush(&mut frames).unwrap();
    assert_eq!(frames.len(), PICTURES as usize);
    for (number, frame) in (0..).zip(&frames) {
        let VideoFrame::Cpu {
            format,
            data,
            pts,
            color_space,
            ..
        } = frame
        else {
            panic!("a picture in memory");
        };
        assert_eq!(*format, PixelFormat::Nv12);
        assert_eq!(frame.size(), SIZE);
        assert_eq!(*color_space, ColorSpace::BT709_SDR);
        assert_eq!(*pts, Timestamp::new(i64::from(number), 30));
        assert_eq!(data.len(), (SIZE.0 * SIZE.1 * 3 / 2) as usize);
        assert!(data[1_000].abs_diff(luma(number)) <= 2, "{number}");
    }
    // It goes on from a key picture after the end.
    let start = frames.len();
    for packet in &packets[15..20] {
        decoder.feed(packet).unwrap();
        decoder.drain(&mut frames).unwrap();
    }
    decoder.flush(&mut frames).unwrap();
    assert_eq!(frames.len() - start, 5);
}

#[test]
fn a_format_nothing_decodes_is_said_when_it_is_opened() {
    let video = DecodedVideo {
        codec: VideoCodec::Vp9,
        ..av1()
    };
    let error = StreamVideoDecoding.open(&video).expect_err("refused");
    assert!(matches!(error, DecodeError::Unsupported(_)), "{error}");
}

#[test]
fn the_sound_of_a_stream_is_decoded() {
    for codec in [AudioCodec::Opus, AudioCodec::Flac] {
        let sound = support::sound(codec);
        let config = AudioEncoderConfig {
            codec,
            sample_rate: RATE,
            channels: 2,
            bitrate_kbps: 160,
        };
        let record = sound.track.codec_config.as_ref();
        let mut decoder = StreamAudioDecoding.open(&config, record).unwrap();
        let mut out = Vec::new();
        for packet in sound
            .packets
            .iter()
            .filter(|packet| !packet.data.is_empty())
        {
            decoder.decode(&packet.data, &mut out).unwrap();
        }
        let skipped = sound.track.priming_samples as usize;
        let first = out.iter().position(|sample| sample.abs() > 0.2).unwrap() / 2;
        assert!(
            (first - skipped).abs_diff(BEEP.start) < 30,
            "{codec:?}: {first}"
        );
        assert!(
            out.len() / 2 >= 96_000 + skipped,
            "{codec:?}: {}",
            out.len()
        );
    }
}

/// Its threads never lose a picture.
#[test]
fn pictures_are_decoded_again_and_again() {
    let times = std::env::var("STRESS").map_or(5, |times| times.parse().unwrap());
    let packets = &support::av1().0;
    let mut wrong = Vec::new();
    for time in 0..times {
        let mut decoder = StreamVideoDecoding.open(&av1()).unwrap();
        let mut frames = Vec::new();
        for (number, packet) in packets.iter().enumerate() {
            if let Err(error) = decoder
                .feed(packet)
                .and_then(|()| decoder.drain(&mut frames))
            {
                wrong.push(format!("{time}: packet {number}: {error}"));
            }
        }
        if let Err(error) = decoder.flush(&mut frames) {
            wrong.push(format!("{time}: the end: {error}"));
        }
        if frames.len() != PICTURES as usize {
            wrong.push(format!("{time}: {} pictures", frames.len()));
        }
    }
    println!("{} of {times} wrong", wrong.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
}
