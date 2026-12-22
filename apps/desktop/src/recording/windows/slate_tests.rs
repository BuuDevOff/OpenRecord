//! The slate of the software path, made with the real encoders: its
//! headers are those of a session opened with the same settings, so the
//! stream's connection plays it. NVENC is never opened here.

use openrecord_application::ports::encoding::{
    AudioEncoder, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
};
use openrecord_application::ports::streaming::AudioTrackInfo;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

use super::*;

fn video() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: 160,
        height: 90,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 40 },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

#[test]
fn the_software_path_s_slate_has_the_headers_of_the_stream_it_fills_in_for() {
    let mut live_audio = MfAacEncoder::open(AudioEncoderConfig {
        sample_rate: 44_100,
        ..SILENCE
    })
    .expect("the live AAC encoder");
    let info = AudioTrackInfo {
        codec: AudioCodec::Aac,
        sample_rate: 44_100,
        channels: 2,
        bitrate_kbps: 160,
        decoder_config: Vec::new().into(),
    };
    let sound = ProgramSound {
        stream: vec![info],
        ..ProgramSound::default()
    };
    let slate = SlatePlan::new(video(), &sound).make(None).expect("a slate");
    let live =
        block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), video()))
            .expect("the live video encoder");
    assert_eq!(slate.video().codec_config(), live.codec_config().as_ref());
    assert_eq!(
        slate.audio().codec_config(),
        live_audio.codec_config().as_ref()
    );
    assert_eq!(slate.video().packets().len(), 30, "one group of frames");
    assert!(slate.video().packets()[0].is_keyframe);
    let mut rest = Vec::new();
    live_audio.flush(&mut rest).expect("flushed");
}

#[test]
fn a_stream_without_sound_has_a_slate_too() {
    let plan = SlatePlan::new(video(), &ProgramSound::default());
    assert_eq!((plan.audio.sample_rate, plan.audio.channels), (48_000, 2));
    assert!(plan.make(None).is_ok());
}
