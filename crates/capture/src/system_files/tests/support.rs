//! Files for the tests, written by this project's encoders and muxers
//! into a temporary folder, and by ffmpeg where it is on `PATH`.

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder};
use openrecord_audio_codecs::opus::OpusEncoder;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::Muxer;

pub(crate) const SIZE: (u32, u32) = (64, 48);
/// Two seconds, a key picture every half.
pub(crate) const PICTURES: u32 = 60;
pub(crate) const RATE: u32 = 48_000;
/// Where the sound of the fixtures starts and ends being heard, in frames.
pub(crate) const BEEP: std::ops::Range<usize> = 48_000..52_800;

/// A temporary folder removed when dropped.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new(name: &str) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("openrecord-files-{name}-{}-{made}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(crate) fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The fixture `name` of the workspace, under `tests/fixtures`.
pub(crate) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// Run ffmpeg with `args` into `out`; `false`, said, without it or
/// without a codec asked for.
pub(crate) fn ffmpeg(args: &[&str], out: &Path) -> bool {
    let run = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status();
    let made = run.is_ok_and(|status| status.success());
    if !made {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "ffmpeg did not make {args:?}"
        );
        println!("SKIPPED {args:?}: ffmpeg does not make it here");
    }
    made
}

/// The luma of picture `number` of the AV1 fixture.
pub(crate) fn luma(number: u32) -> u8 {
    u8::try_from(40 + number * 3).unwrap()
}

/// What a grey of limited-range `luma` is in BGRA.
pub(crate) fn grey(luma: u8) -> u8 {
    ((f64::from(luma) - 16.0) * 255.0 / 219.0).round() as u8
}

/// The pictures of the fixtures in AV1, and their `av1C` record.
pub(crate) fn av1() -> &'static (Vec<EncodedPacket>, Bytes) {
    static AV1: OnceLock<(Vec<EncodedPacket>, Bytes)> = OnceLock::new();
    AV1.get_or_init(|| {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 20 },
            gop: GopConfig {
                keyframe_interval_frames: 15,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        };
        let backend = BackendId::new(RAV1E_BACKEND_ID);
        let mut encoder = block_on(Rav1eBackend.open_video_encoder(&backend, config)).unwrap();
        let mut packets = Vec::new();
        for number in 0..PICTURES {
            let pixels = (SIZE.0 * SIZE.1) as usize;
            let mut data = vec![luma(number); pixels];
            data.resize(pixels * 3 / 2, 128);
            let frame = VideoFrame::Cpu {
                format: PixelFormat::I420,
                width: SIZE.0,
                height: SIZE.1,
                stride: SIZE.0,
                data: Arc::from(data),
                color_space: ColorSpace::BT709_SDR,
                pts: Timestamp::new(i64::from(number), 30),
            };
            while let Err(error) = encoder.feed(&frame) {
                assert!(matches!(error, EncoderError::EncoderBusy), "{error}");
                encoder.drain(&mut packets).unwrap();
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        (packets, encoder.codec_config().expect("an av1C record"))
    })
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: SIZE.0,
        height: SIZE.1,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(av1().1.clone()),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// An encoded sound track.
pub(crate) struct Sound {
    pub(crate) track: AudioTrackConfig,
    pub(crate) packets: Vec<EncodedPacket>,
}

/// Two seconds of stereo in `codec`: silence with a beep, half as loud on
/// the right.
pub(crate) fn sound(codec: AudioCodec) -> Sound {
    let config = AudioEncoderConfig {
        codec,
        sample_rate: RATE,
        channels: 2,
        bitrate_kbps: 160,
    };
    let mut encoder: Box<dyn AudioEncoder> = match codec {
        AudioCodec::Opus => Box::new(OpusEncoder::open(config).unwrap()),
        _ => Box::new(FlacEncoder::open(config, FlacDepth::S16).unwrap()),
    };
    let samples: Vec<f32> = (0..RATE as usize * 2)
        .flat_map(|at| {
            let on = f64::from(u8::from(BEEP.contains(&at)));
            let wave = on * 0.8 * (TAU * 1_000.0 * at as f64 / f64::from(RATE)).sin();
            [wave as f32, (wave / 2.0) as f32]
        })
        .collect();
    let mut packets = Vec::new();
    for (number, block) in (0_i64..).zip(samples.chunks(960)) {
        let bytes: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::from_channel_count(2).unwrap(),
            sample_rate: RATE,
            samples_per_channel: 480,
            data: Arc::from(bytes),
            pts: Timestamp::new(number * 480, RATE),
        };
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    let track = AudioTrackConfig {
        codec,
        sample_rate: RATE,
        channels: 2,
        timescale: RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: if codec == AudioCodec::Opus {
            960
        } else {
            4_096
        },
        name: "Voice".into(),
        language: *b"eng",
        default: true,
        avg_bitrate: 160_000,
        max_bitrate: 160_000,
    };
    Sound { track, packets }
}

/// The pictures and `sound` in `container`.
pub(crate) fn write(container: Container, sound: Option<&Sound>) -> Vec<u8> {
    let folder = Folder::new("write");
    let path = folder.0.join("file");
    let mut packets: Vec<(usize, &EncodedPacket)> = av1().0.iter().map(|p| (0, p)).collect();
    let mut tracks = vec![video_track()];
    if let Some(sound) = sound {
        packets.extend(sound.packets.iter().map(|packet| (1, packet)));
        tracks.push(TrackConfig::Audio(sound.track.clone()));
    }
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let sink = Box::new(std::fs::File::create(&path).unwrap());
    let mut writer = Muxer::default().open(container, tracks, sink).unwrap();
    for (track, packet) in packets {
        writer.write_packet(track, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    std::fs::read(&path).unwrap()
}

/// The pixel in the middle of `frame`, as BGRA.
pub(crate) fn middle(frame: &VideoFrame) -> [u8; 4] {
    let VideoFrame::Cpu {
        data,
        width,
        height,
        stride,
        format,
        ..
    } = frame
    else {
        panic!("a picture in memory");
    };
    assert_eq!(*format, PixelFormat::Bgra8);
    let at = (height / 2 * stride + width / 2 * 4) as usize;
    data[at..at + 4].try_into().unwrap()
}
