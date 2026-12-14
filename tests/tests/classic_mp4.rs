//! Classic MP4 and MOV (ADR-0070) from a real encoder: rav1e encodes AV1,
//! the muxer writes it next to an audio track as fragmented MP4, classic
//! MP4 and MOV, and the sample tables read back give the same samples as
//! the fragments.
//!
//! On Windows, Media Foundation decodes the same AV1 clip next to an AAC
//! track from its own encoder in the three containers. The fragmented
//! file is the control: when Media Foundation cannot decode its video
//! (no AV1 decoder installed), the video check prints SKIPPED; when it
//! can, the MP4 and MOV pictures must equal the control's. The audio is
//! decoded from every file.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxSummary, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_tests::fmp4;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;
const AUDIO_RATE: u32 = 48_000;

/// A moving gradient with a moving bright square, in I420.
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

fn output(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("classic_mp4");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Write `packets` (already interleaved by decoding time) as `container`
/// into a new file at `path`.
fn mux(
    container: Container,
    tracks: Vec<TrackConfig>,
    packets: &[(usize, EncodedPacket)],
    path: &Path,
) -> MuxSummary {
    let _ = std::fs::remove_file(path);
    let file = std::fs::File::create(path).unwrap();
    let mut writer = Muxer::new(Duration::from_millis(500))
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in packets {
        writer.write_packet(*track, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    assert_eq!(
        writer.checkpoint().committed,
        summary,
        "{container:?}: the finished file is committed"
    );
    summary
}

/// Video and audio packets interleaved by decoding time, as a mux thread
/// receives them.
fn interleave(
    video: &[EncodedPacket],
    audio: impl IntoIterator<Item = EncodedPacket>,
) -> Vec<(usize, EncodedPacket)> {
    let mut packets: Vec<(usize, EncodedPacket)> = video
        .iter()
        .cloned()
        .map(|packet| (0, packet))
        .chain(audio.into_iter().map(|packet| (1, packet)))
        .collect();
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    packets
}

/// The samples of a track as comparable tuples.
fn samples(track: &fmp4::Track) -> Vec<(u64, u32, i64, bool, &[u8])> {
    track
        .samples
        .iter()
        .map(|s| {
            (
                s.decode_time,
                s.duration,
                s.composition_offset,
                s.sync,
                &s.data[..],
            )
        })
        .collect()
}

/// Read the three files and check that the classic ones hold the same
/// samples and edits as the fragmented one, in their own layout.
fn compare_with_fragmented(fragmented: &Path, mp4: &Path, mov: &Path, audio_frames: usize) {
    let control_bytes = std::fs::read(fragmented).unwrap();
    let control = fmp4::read(&control_bytes).expect("read fMP4");
    for (path, major, entry_version, component) in
        [(mp4, *b"isom", 0, [0; 4]), (mov, *b"qt  ", 1, *b"mhlr")]
    {
        let bytes = std::fs::read(path).unwrap();
        let movie = fmp4::read(&bytes).unwrap_or_else(|error| panic!("{path:?}: {error}"));
        print!("{}", fmp4::describe(&movie));
        assert_eq!(movie.layout, [*b"ftyp", *b"mdat", *b"moov"], "{path:?}");
        assert_eq!(movie.major_brand, major);
        assert_eq!(movie.fragments, 0);
        assert_eq!(movie.tracks.len(), 2);
        let (video, sound) = (&movie.tracks[0], &movie.tracks[1]);
        assert_eq!(&video.entry, b"av01");
        assert_eq!(&sound.entry, b"mp4a");
        assert_eq!(sound.sound_version, entry_version);
        assert_eq!(video.handler_component, component);
        assert_eq!(sound.name, control.tracks[1].name);
        assert_eq!(video.codec_config, control.tracks[0].codec_config, "av1C");
        assert_eq!(sound.codec_config, control.tracks[1].codec_config, "ASC");
        assert_eq!(video.chunk_offset_box, Some(*b"stco"));
        assert_eq!(video.samples.len(), usize::try_from(FRAMES).unwrap());
        assert_eq!(sound.samples.len(), audio_frames);
        for index in 0..2 {
            assert_eq!(
                samples(&movie.tracks[index]),
                samples(&control.tracks[index]),
                "{path:?} track {index}: same samples as the fragments"
            );
            assert_eq!(
                movie.tracks[index].edit_media_time,
                control.tracks[index].edit_media_time
            );
        }
        // Two seconds of video in 500 ms chunks.
        assert_eq!(video.chunk_offsets.len(), 4);
        assert_eq!(video.media_duration, 60);
        assert_eq!(movie.timescale, 1_000);
        assert_eq!(video.duration, 2_000);
        assert_eq!(movie.duration, video.duration.max(sound.duration));
        println!(
            "{}: {} bytes, video {} samples in {} chunks, audio {} samples in {} chunks, \
             audio edits {:?}",
            path.file_name().unwrap().to_string_lossy(),
            bytes.len(),
            video.samples.len(),
            video.chunk_offsets.len(),
            sound.samples.len(),
            sound.chunk_offsets.len(),
            sound.edits
        );
    }
}

/// Packets shaped like AAC (1024 samples each, 1024 samples of priming)
/// from the first picture for two seconds; their payload is not AAC.
fn fake_aac(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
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
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: Some(Bytes::from_static(&[0x11, 0x88])),
        priming_samples: 1024,
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"eng",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    });
    (track, packets)
}

#[test]
fn rav1e_av1_in_mp4_and_mov_reads_back_as_the_fragments_do() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = fake_aac(video[0].pts);
    let audio_count = audio.len();
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c), audio_track];
    let paths = [
        output("av1-fake-aac.fmp4.mp4"),
        output("av1-fake-aac.mp4"),
        output("av1-fake-aac.mov"),
    ];
    let mut summaries = Vec::new();
    for (container, path) in [Container::FMp4, Container::Mp4, Container::Mov]
        .into_iter()
        .zip(&paths)
    {
        summaries.push(mux(container, tracks.clone(), &packets, path));
    }
    for (summary, path) in summaries.iter().zip(&paths).skip(1) {
        assert_eq!(summary.samples, summaries[0].samples);
        assert_eq!(summary.fragments, 0);
        assert_eq!(
            summary.bytes_written,
            std::fs::metadata(path).unwrap().len()
        );
    }
    compare_with_fragmented(&paths[0], &paths[1], &paths[2], audio_count);
    // The audio edit hides the priming for its real length:
    // (95 x 1024 - 1024) samples = 2005.33 ms.
    for path in &paths[1..] {
        let movie = fmp4::read(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(movie.tracks[1].edits, [(2_005, 1024)]);
        assert_eq!(movie.tracks[0].edits, []);
    }
}

#[cfg(windows)]
#[path = "common/media_foundation.rs"]
mod media_foundation;

#[cfg(windows)]
#[path = "common/media_foundation_audio.rs"]
mod media_foundation_audio;

/// A 440 Hz tone from `start` for two seconds through Media Foundation's
/// AAC encoder: its track and its packets.
#[cfg(windows)]
fn aac_tone(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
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
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    });
    (track, packets)
}

/// Decode the audio of `path` and check the tone; returns the decoded
/// frames and the first buffer's time.
#[cfg(windows)]
fn check_tone(path: &Path) -> (usize, i64) {
    let decoded = media_foundation_audio::decode_audio(path)
        .unwrap_or_else(|error| panic!("{path:?}: Media Foundation audio: {error}"));
    assert_eq!(decoded.sample_rate, AUDIO_RATE);
    assert_eq!(decoded.channels, 1);
    let frames = decoded.frames();
    assert!(frames >= 90_000, "{path:?}: {frames} frames decoded");
    let level = decoded.tone_level(440.0, 24_000, 48_000);
    let off = decoded.tone_level(1_000.0, 24_000, 48_000);
    println!(
        "{}: Media Foundation decoded {frames} audio frames from {} x 100 ns, 440 Hz at \
         {level:.3} of full scale (1 kHz {off:.4})",
        path.file_name().unwrap().to_string_lossy(),
        decoded.first_time_100ns
    );
    assert!(level > 0.2 && level < 0.3, "440 Hz level {level}");
    assert!(off < 0.01, "1 kHz level {off}");
    (frames, decoded.first_time_100ns)
}

#[cfg(windows)]
#[test]
fn av1_and_aac_in_mp4_and_mov_decode_in_media_foundation() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = aac_tone(video[0].pts);
    let audio_count = audio.len();
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c), audio_track];
    let paths = [
        output("av1-aac.fmp4.mp4"),
        output("av1-aac.mp4"),
        output("av1-aac.mov"),
    ];
    for (container, path) in [Container::FMp4, Container::Mp4, Container::Mov]
        .into_iter()
        .zip(&paths)
    {
        mux(container, tracks.clone(), &packets, path);
    }
    compare_with_fragmented(&paths[0], &paths[1], &paths[2], audio_count);

    let tones: Vec<(usize, i64)> = paths.iter().map(|path| check_tone(path)).collect();
    assert_eq!(tones[1], tones[2], "MP4 and MOV decode the same audio");

    match media_foundation::decode(&paths[0]) {
        Err(error) => println!(
            "SKIPPED: Media Foundation cannot decode the AV1 control (fragmented MP4): {error}"
        ),
        Ok(control) => {
            assert_eq!(control.pictures.len(), usize::try_from(FRAMES).unwrap());
            // The control shows what went in: the square, 2 px further
            // right in every frame.
            for index in 0..control.pictures.len() {
                let row = control.luma_row(index, 45);
                let first = row.iter().position(|&luma| luma > 160).unwrap();
                let last = row.iter().rposition(|&luma| luma > 160).unwrap();
                assert!(
                    first.abs_diff(index * 2) <= 3 && last.abs_diff(index * 2 + 23) <= 3,
                    "control picture {index}: square at {first}..={last}"
                );
            }
            for path in &paths[1..] {
                let decoded = media_foundation::decode(path)
                    .unwrap_or_else(|error| panic!("{path:?}: {error}"));
                assert_eq!((decoded.width, decoded.height), (WIDTH, HEIGHT));
                assert_eq!(decoded.pictures.len(), control.pictures.len());
                for (index, (picture, reference)) in
                    decoded.pictures.iter().zip(&control.pictures).enumerate()
                {
                    assert_eq!(picture.time_100ns, reference.time_100ns, "picture {index}");
                    assert!(
                        picture.luma == reference.luma,
                        "{path:?} picture {index} differs from the control"
                    );
                }
                println!(
                    "{}: {} AV1 pictures decoded by Media Foundation, equal to the \
                     fragmented control, first at {} x 100 ns",
                    path.file_name().unwrap().to_string_lossy(),
                    decoded.pictures.len(),
                    decoded.pictures[0].time_100ns
                );
            }
        }
    }
}
