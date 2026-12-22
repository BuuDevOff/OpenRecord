//! Tests of playing content at another speed (`TASK.md` 17.7d) with
//! scripted codecs: a picture's luma and a sample's value name the content
//! they came from, so what is shown when, and the capture time of every
//! packet, are checked frame by frame. The real codecs are tested in
//! `tests/tests/instant_delay_cinema.rs`.

use std::collections::VecDeque;
use std::sync::Arc;

use bytes::Bytes;
use openrecord_media_core::{
    AudioFrame, ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame,
};

use super::retimer::{Retimed, Retimer, Retiming, TrackCodecs};
use super::Speed;
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::ports::decoding::{DecodeError, VideoDecoder};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, GopConfig,
    LatencyMode, PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use crate::ports::live_audio::{AudioDecoder, LiveAudioError};
use crate::services::delay_protection::clip::ClipStudio;
use crate::services::delay_timeline::Track;

pub(crate) const RATE: u32 = 48_000;
/// The content's first picture on the stream's clock, in ns.
const ORIGIN_NS: i64 = 5_000_000_000;

pub(crate) fn video_config() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: 2,
        height: 2,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_000,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Fast,
        latency: LatencyMode::LowLatency,
    }
}

pub(crate) fn audio_config() -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels: 1,
        bitrate_kbps: 96,
    }
}

/// The codec configuration record of every scripted encoder.
pub(crate) const RECORD: &[u8] = b"record";

/// A picture is its packet's first byte.
#[derive(Debug, Default)]
pub(crate) struct EchoDecoder {
    /// Pictures it holds back, as a decoder that reorders does.
    pub(crate) holds: usize,
    pub(crate) inside: VecDeque<VideoFrame>,
    pub(crate) fails: bool,
}

impl VideoDecoder for EchoDecoder {
    fn feed(&mut self, packet: &EncodedPacket) -> Result<(), DecodeError> {
        if self.fails {
            return Err(DecodeError::Failed("damaged".to_owned()));
        }
        self.inside.push_back(VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![packet.data[0]; 6]),
            color_space: ColorSpace::BT709_SDR,
            pts: packet.pts,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        while self.inside.len() > self.holds {
            out.extend(self.inside.pop_front());
        }
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        out.extend(self.inside.drain(..));
        Ok(())
    }
}

/// A packet is its picture's first byte, a keyframe every GOP.
#[derive(Debug)]
pub(crate) struct EchoEncoder {
    config: VideoEncoderConfig,
    frames: u32,
    pending: Vec<EncodedPacket>,
}

impl EchoEncoder {
    pub(crate) fn new() -> Self {
        Self {
            config: video_config(),
            frames: 0,
            pending: Vec::new(),
        }
    }
}

impl VideoEncoder for EchoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let VideoFrame::Cpu { data, pts, .. } = frame else {
            return Err(EncoderError::InvalidFrame("not a CPU frame".into()));
        };
        self.pending.push(EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::copy_from_slice(&data[..1]),
            pts: *pts,
            dts: *pts,
            is_keyframe: self.frames.is_multiple_of(30),
        });
        self.frames += 1;
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn request_keyframe(&mut self) {}

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(RECORD))
    }
}

/// Hands pictures on unchanged.
#[derive(Debug)]
pub(crate) struct Pass;

impl FrameConverter for Pass {
    fn canvas(&self) -> CanvasFormat {
        let config = video_config();
        CanvasFormat {
            width: config.width,
            height: config.height,
            pixel_format: config.input_pixel_format,
            color_space: config.color_space,
        }
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

/// A packet's payload is one `f32`, the value of its 1024 samples.
#[derive(Debug, Default)]
pub(crate) struct LevelDecoder;

impl AudioDecoder for LevelDecoder {
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError> {
        let level = f32::from_le_bytes(frame.try_into().unwrap());
        out.extend(std::iter::repeat_n(level, 1_024));
        Ok(())
    }
}

/// A packet is the mean of its samples.
#[derive(Debug)]
pub(crate) struct LevelEncoder {
    config: AudioEncoderConfig,
    pending: Vec<EncodedPacket>,
}

impl LevelEncoder {
    pub(crate) fn new() -> Self {
        Self {
            config: audio_config(),
            pending: Vec::new(),
        }
    }
}

impl AudioEncoder for LevelEncoder {
    #[allow(clippy::cast_precision_loss)]
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        let samples: Vec<f32> = frame
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::copy_from_slice(&mean.to_le_bytes()),
            pts: frame.pts,
            dts: frame.pts,
            is_keyframe: true,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(RECORD))
    }
}

pub(crate) fn frame_ns(frame: i64) -> i64 {
    Timestamp::new(frame, 30).as_nanos().unwrap()
}

pub(crate) fn aac_ns(frame: i64) -> i64 {
    Timestamp::new(frame * 1_024, RATE).as_nanos().unwrap()
}

/// Capture time of content shown at `at_ns` from the origin.
fn captured(at_ns: i64) -> i64 {
    at_ns + 77_000_000_000
}

pub(crate) fn picture(frame: i64, pts: Timestamp) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(vec![u8::try_from(frame).unwrap()]),
        pts,
        dts: pts,
        is_keyframe: frame % 30 == 0,
    }
}

pub(crate) fn sound(level: f32, pts: Timestamp) -> EncodedPacket {
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::copy_from_slice(&level.to_le_bytes()),
        pts,
        dts: pts,
        is_keyframe: true,
    }
}

fn retimer(percent: u16, decoder: EchoDecoder) -> Retimer {
    Retimer::new(
        ClipStudio::new(Box::new(EchoEncoder::new()), Box::new(Pass), None).unwrap(),
        Box::new(decoder),
        vec![TrackCodecs {
            decoder: Box::new(LevelDecoder),
            encoder: Box::new(LevelEncoder::new()),
        }],
        Timestamp::from_nanos(ORIGIN_NS),
        Retiming {
            speed: Speed::from_percent(percent).unwrap(),
            marked: false,
        },
    )
    .unwrap()
}

/// Play `frames` pictures and the sound under them, each sound's level
/// its time in seconds, and give back what was made.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn play(retimer: &mut Retimer, frames: i64) -> Vec<Retimed> {
    let mut made = Vec::new();
    let mut aac = 0;
    for frame in 0..frames {
        let pts = Timestamp::from_nanos(ORIGIN_NS + frame_ns(frame));
        retimer
            .video(&picture(frame, pts), captured(frame_ns(frame)))
            .unwrap();
        while aac_ns(aac) < frame_ns(frame + 1) {
            let at = aac_ns(aac);
            let packet = sound(
                (at as f64 / 1e9) as f32,
                Timestamp::from_nanos(ORIGIN_NS + at),
            );
            retimer.audio(0, &packet, captured(at)).unwrap();
            aac += 1;
        }
        made.extend(retimer.made());
    }
    retimer.finish().unwrap();
    made.extend(retimer.made());
    made
}

fn pictures(made: &[Retimed]) -> Vec<&Retimed> {
    made.iter()
        .filter(|made| made.track == Track::Video)
        .collect()
}

#[test]
fn pictures_are_left_out_or_shown_again_at_a_steady_frame_rate() {
    for (percent, count) in [(200, 60), (100, 120), (50, 240), (150, 80), (105, 115)] {
        for holds in [0, 3] {
            let mut retimer = retimer(
                percent,
                EchoDecoder {
                    holds,
                    ..EchoDecoder::default()
                },
            );
            let made = play(&mut retimer, 120);
            let pictures = pictures(&made);
            assert_eq!(pictures.len(), count, "{percent} % of 120 pictures");
            for (index, made) in (0_i64..).zip(&pictures) {
                assert_eq!(made.packet.pts, Timestamp::new(index, 30));
                assert_eq!(made.at_ns, frame_ns(index));
                // The picture shown is the content's at that time.
                let wanted = index * i64::from(percent) / 100;
                let shown = i64::from(made.packet.data[0]);
                assert!(
                    (shown - wanted).abs() <= 1,
                    "{percent} %: picture {index} shows {shown}, not {wanted}"
                );
                assert_eq!(made.capture_ns, captured(frame_ns(shown)));
            }
            assert_eq!(retimer.length_ns(), frame_ns(i64::try_from(count).unwrap()));
        }
    }
}

#[test]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn the_sound_follows_the_picture_and_names_its_newest_capture() {
    for percent in [50, 125, 200] {
        let mut retimer = retimer(percent, EchoDecoder::default());
        let made = play(&mut retimer, 120);
        let sounds: Vec<_> = made
            .iter()
            .filter(|made| made.track == Track::Audio(0))
            .collect();
        let length = 4.0 * 100.0 / f64::from(percent);
        let covered = sounds.len() as f64 * 1_024.0 / 48_000.0;
        assert!((covered - length).abs() < 0.1, "{covered} s of {length}");
        for (index, made) in (0_i64..).zip(&sounds) {
            assert_eq!(made.packet.pts, Timestamp::new(index * 1_024, RATE));
            let level = f32::from_le_bytes(made.packet.data[..].try_into().unwrap());
            let content = (index as f64 + 0.5) * 1_024.0 / 48_000.0 * f64::from(percent) / 100.0;
            if content >= 3.8 {
                // The end is padded to a whole AAC frame.
                continue;
            }
            assert!(
                (f64::from(level) - content).abs() < 0.06,
                "{percent} %: {level} s heard at {content} s"
            );
            // Never older than what is heard, and by less than what a
            // window reads ahead.
            let heard = captured((f64::from(level) * 1e9) as i64);
            assert!(made.capture_ns >= heard - 40_000_000);
            assert!(
                made.capture_ns <= heard + 200_000_000,
                "{}",
                made.capture_ns - heard
            );
        }
    }
}

#[test]
fn sound_from_before_the_first_picture_is_left_out_and_late_sound_waits() {
    for (first, heard) in [(-3_i64, 0.0_f32), (5, 5.0)] {
        let mut retimer = retimer(100, EchoDecoder::default());
        let pts = Timestamp::from_nanos(ORIGIN_NS);
        retimer.video(&picture(0, pts), 0).unwrap();
        for index in first..60 {
            #[allow(clippy::cast_precision_loss)]
            let level = index as f32;
            let at = Timestamp::from_nanos(ORIGIN_NS + aac_ns(index));
            retimer.audio(0, &sound(level, at), 0).unwrap();
        }
        retimer.finish().unwrap();
        let made: Vec<_> = retimer.made().collect();
        let level = |frame: usize| {
            let packet = made
                .iter()
                .filter(|made| made.track == Track::Audio(0))
                .nth(frame)
                .unwrap();
            f32::from_le_bytes(packet.packet.data[..].try_into().unwrap())
        };
        assert!((level(0) - if first < 0 { 0.0 } else { heard - 5.0 }).abs() < 0.1);
        assert!((level(5) - 5.0).abs() < 0.1, "{}", level(5));
        assert!((level(20) - 20.0).abs() < 0.1, "{}", level(20));
    }
}

#[test]
fn a_decoder_that_fails_says_so() {
    let mut retimer = retimer(
        100,
        EchoDecoder {
            fails: true,
            ..EchoDecoder::default()
        },
    );
    let error = retimer
        .video(&picture(0, Timestamp::from_nanos(ORIGIN_NS)), 0)
        .unwrap_err();
    assert!(error.to_string().contains("damaged"));
}
