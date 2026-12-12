//! Six AAC tracks next to an AV1 track, from synthetic audio (one tone
//! per track, no capture) and synthetic video, encoded with Media
//! Foundation and rav1e and written by the multitrack fMP4 writer; then
//! read back with the test demuxer and decoded with the Media Foundation
//! AAC decoder to check each track's tone, its isolation from the other
//! tones and its timing against the video.
//!
//! The file goes to the target directory. With
//! `OPENRECORD_WRITE_FIXTURES=1` the test also rewrites the committed
//! fixture `tests/fixtures/audio/six_track_av1_aac.mp4` (0.1 s), which
//! CI decodes with ffprobe and ffmpeg on Ubuntu.
//!
//! Skipped (with a printed note) when Media Foundation has no AAC
//! encoder, unless `OPENRECORD_REQUIRE_MF=1`.

#![cfg(windows)]

use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, GopConfig, LatencyMode,
    QualityPreset, RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoder, MfAacEncoder};
use openrecord_encoding::Rav1eVideoEncoder;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_tests::fmp4;

const RATE: u32 = 48_000;
const TONES: [f32; 6] = [300.0, 500.0, 700.0, 1100.0, 1300.0, 1700.0];
const SIZE: (u32, u32) = (64, 36);
/// First video frame, in frames of 1/30 s on the media clock.
const FIRST_SLOT: i64 = 1000;
/// A noise burst in every track, this many samples after the start.
const BURST_AT: usize = 4800;
const BURST_LEN: usize = 960;

fn available() -> bool {
    if AudioCodecRegistry::mf_aac_descriptor().is_some() {
        return true;
    }
    assert!(
        std::env::var("OPENRECORD_REQUIRE_MF").as_deref() != Ok("1"),
        "OPENRECORD_REQUIRE_MF=1 but the Media Foundation AAC encoder is missing"
    );
    println!("SKIPPED: the Media Foundation AAC encoder is not available");
    false
}

fn burst(track: usize) -> Vec<f32> {
    let mut state = 0x9E37_79B9_u32.wrapping_add(u32::try_from(track).unwrap() * 7919);
    (0..BURST_LEN)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            #[allow(clippy::cast_precision_loss)]
            let unit = (state >> 8) as f32 / (1_u32 << 24) as f32;
            0.6 * (unit - 0.5)
        })
        .collect()
}

/// Track `track`'s mono signal: its tone at 0.3, plus its noise burst.
fn signal(track: usize, count: usize) -> Vec<f32> {
    let noise = burst(track);
    (0..count)
        .map(|n| {
            #[allow(clippy::cast_precision_loss)]
            let t = n as f32 / RATE as f32;
            let tone = 0.3 * (TAU * TONES[track] * t).sin();
            let extra = n
                .checked_sub(BURST_AT)
                .and_then(|i| noise.get(i))
                .copied()
                .unwrap_or(0.0);
            tone + extra
        })
        .collect()
}

fn video_config() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: SIZE.0,
        height: SIZE.1,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 60 },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

fn video_frame(index: i64) -> VideoFrame {
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let mut data = vec![128_u8; width * height * 3 / 2];
    // A bright bar that moves one column per frame.
    let column = usize::try_from(index).unwrap() * 4 % width;
    for row in 0..height {
        for x in column..(column + 8).min(width) {
            data[row * width + x] = 220;
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: SIZE.0,
        height: SIZE.1,
        stride: SIZE.0,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(FIRST_SLOT + index, 30),
    }
}

/// What one run produced: the file and the per-track encoder delays.
struct Output {
    file: Vec<u8>,
    delays: Vec<u32>,
    frames: i64,
    audio_samples: usize,
}

/// Encode `frames` video frames and the same duration of audio on six
/// mono tracks at 96 kbps, and mux them.
fn produce(frames: i64) -> Output {
    let audio_samples = usize::try_from(frames).unwrap() * 1600;
    let origin48 = FIRST_SLOT * 1600;

    let mut video = Rav1eVideoEncoder::new(video_config()).unwrap();
    let mut video_packets = Vec::new();
    for index in 0..frames {
        video.feed(&video_frame(index)).unwrap();
        video.drain(&mut video_packets).unwrap();
    }
    video.flush(&mut video_packets).unwrap();

    let mut tracks = vec![TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: SIZE.0,
        height: SIZE.1,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: video.codec_config(),
        color_space: ColorSpace::BT709_SDR,
    })];
    let mut packets: Vec<(usize, EncodedPacket)> =
        video_packets.into_iter().map(|p| (0, p)).collect();
    let mut delays = Vec::new();
    for track in 0..6 {
        let config = AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 1,
            bitrate_kbps: 96,
        };
        let mut encoder = MfAacEncoder::open(config).unwrap();
        let samples = signal(track, audio_samples);
        let mut out = Vec::new();
        for (block, chunk) in samples.chunks(480).enumerate() {
            let frame = AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Mono,
                sample_rate: RATE,
                samples_per_channel: u32::try_from(chunk.len()).unwrap(),
                data: Arc::from(
                    chunk
                        .iter()
                        .flat_map(|s| s.to_le_bytes())
                        .collect::<Vec<u8>>(),
                ),
                pts: Timestamp::new(origin48 + i64::try_from(block * 480).unwrap(), RATE),
            };
            encoder.feed(&frame).unwrap();
            encoder.drain(&mut out).unwrap();
        }
        encoder.flush(&mut out).unwrap();
        delays.push(encoder.delay_samples());
        tracks.push(TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 1,
            timescale: RATE,
            codec_config: encoder.codec_config(),
            priming_samples: encoder.delay_samples(),
            frame_samples: 1024,
            name: format!("Track {}", track + 1),
            language: if track == 0 { *b"eng" } else { *b"und" },
            default: track == 0,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        }));
        packets.extend(out.into_iter().map(|p| (track + 1, p)));
    }
    // Interleave by decoding time, as a mux thread receives them.
    packets.sort_by_key(|(_, packet)| packet.dts.as_nanos().unwrap());

    let sink = SharedSink::default();
    let mut writer = Muxer::new(Duration::from_secs(2))
        .open(Container::FMp4, tracks, Box::new(sink.clone()))
        .unwrap();
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).unwrap();
    }
    let summary = writer.finish().unwrap();
    println!("mux summary: {summary:?}");
    let file = sink.0.lock().unwrap().clone();
    Output {
        file,
        delays,
        frames,
        audio_samples,
    }
}

#[derive(Debug, Clone, Default)]
struct SharedSink(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for SharedSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl openrecord_application::ports::muxing::SyncWrite for SharedSink {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn goertzel(samples: &[f32], frequency: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let coefficient = 2.0 * (TAU * frequency / RATE as f32).cos();
    let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
    for value in samples {
        let s0 = value + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    #[allow(clippy::cast_precision_loss)]
    let scale = samples.len() as f32;
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2).max(0.0).sqrt() / scale
}

/// Check the file: track layout, video samples, and for each audio track
/// its decoded tone, isolation and burst onset on the video's timeline.
fn verify(output: &Output) {
    let movie = fmp4::read(&output.file).unwrap();
    print!("{}", fmp4::describe(&movie));
    assert_eq!(movie.tracks.len(), 7);
    let video = &movie.tracks[0];
    assert_eq!(&video.handler, b"vide");
    assert_eq!(&video.entry, b"av01");
    assert_eq!(video.samples.len(), usize::try_from(output.frames).unwrap());
    assert!(video.samples[0].sync);
    assert_eq!(video.samples[0].decode_time, 0);

    let scan = scan_fragmented_mp4(&output.file).unwrap();
    assert_eq!(scan.readable_len, output.file.len() as u64);

    let audio: Vec<&fmp4::Track> = movie.audio().collect();
    assert_eq!(audio.len(), 6);
    for (index, track) in audio.iter().enumerate() {
        assert_eq!(track.name, format!("Track {}", index + 1));
        assert_eq!(&track.entry, b"mp4a");
        assert_eq!(track.timescale, RATE);
        assert_eq!(track.sample_rate, RATE);
        assert_eq!(track.channels, 1);
        assert_eq!(track.alternate_group, 1);
        assert_eq!(track.flags & 1 == 1, index == 0, "only track 1 is enabled");
        assert_eq!(track.language, if index == 0 { "eng" } else { "und" });
        let priming = i64::from(output.delays[index]);
        assert_eq!(
            track.edit_media_time,
            (priming > 0).then_some(priming),
            "the edit list hides the priming"
        );

        // Decode the whole track; decoded sample n sits at media time
        // first_tfdt + n, presented at media time - priming.
        let mut decoder = MfAacDecoder::new(RATE, 1, &track.codec_config).unwrap();
        let mut pcm = Vec::new();
        for sample in &track.samples {
            decoder.decode(&sample.data, &mut pcm).unwrap();
        }
        decoder.finish(&mut pcm).unwrap();
        let first = i64::try_from(track.samples[0].decode_time).unwrap();
        // Presentation time of decoded sample 0 relative to the video's
        // first frame: 0 when the audio starts with the video.
        let lead = first - priming;
        assert_eq!(lead, 0, "track {} starts with the video", index + 1);
        let skip = usize::try_from(priming).unwrap();
        let presented = &pcm[skip..skip + output.audio_samples];

        // Tone and isolation, away from the burst and the fade-in.
        let window = &presented[1024..BURST_AT];
        let own = goertzel(window, TONES[index]);
        assert!(own > 0.1, "track {} carries its tone ({own})", index + 1);
        for (other, tone) in TONES.iter().enumerate() {
            if other != index {
                let isolation = 20.0 * (own / goertzel(window, *tone).max(1e-9)).log10();
                assert!(
                    isolation >= 30.0,
                    "track {}: tone of track {} only {isolation:.1} dB down",
                    index + 1,
                    other + 1
                );
            }
        }

        // The burst lands where it was put, to the sample.
        let reference = burst(index);
        let score = |shift: i64| -> f32 {
            let start = usize::try_from(i64::try_from(BURST_AT).unwrap() + shift).unwrap();
            presented[start..start + BURST_LEN]
                .iter()
                .zip(&reference)
                .map(|(a, b)| a * b)
                .sum()
        };
        let best = (-64..=64)
            .max_by(|a, b| score(*a).total_cmp(&score(*b)))
            .unwrap();
        println!(
            "track {}: tone {own:.3}, burst offset {best} samples, priming {priming}",
            index + 1
        );
        assert!(
            best.abs() <= 1,
            "track {} burst is {best} samples off",
            index + 1
        );
    }
}

#[test]
fn six_aac_tracks_and_av1_round_trip_through_the_muxer() {
    if !available() {
        return;
    }
    let output = produce(15);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("six_track_av1_aac.mp4");
    std::fs::write(&path, &output.file).unwrap();
    println!("wrote {} ({} bytes)", path.display(), output.file.len());
    verify(&output);
}

#[test]
fn the_committed_fixture_can_be_regenerated() {
    if !available() {
        return;
    }
    // 0.1 s: three frames and 4800 samples per track. Short enough for a
    // fixture of a few kilobytes; the burst at 100 ms does not fit, so
    // only the layout and the start are checked here.
    let output = produce(3);
    let movie = fmp4::read(&output.file).unwrap();
    assert_eq!(movie.audio().count(), 6);
    assert!(
        output.file.len() < 16 * 1024,
        "the fixture stays small: {} bytes",
        output.file.len()
    );
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("six_track_fixture.mp4");
    std::fs::write(&path, &output.file).unwrap();
    println!("wrote {} ({} bytes)", path.display(), output.file.len());
    if std::env::var("OPENRECORD_WRITE_FIXTURES").as_deref() == Ok("1") {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("audio")
            .join("six_track_av1_aac.mp4");
        std::fs::create_dir_all(fixture.parent().unwrap()).unwrap();
        std::fs::write(&fixture, &output.file).unwrap();
        println!("rewrote the fixture {}", fixture.display());
    }
}
