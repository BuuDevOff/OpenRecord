//! The slate of the software path, made with the real encoders: its
//! headers are those of a session opened with the same settings, so the
//! stream's connection plays it. NVENC is never opened here.

use openrecord_application::ports::encoding::{
    AudioEncoder, BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec,
};
use openrecord_application::ports::streaming::AudioTrackInfo;
use openrecord_encoding::media_foundation::software_choice;
use openrecord_encoding::{MediaFoundationBackend, Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

use openrecord_audio_codecs::MfAacEncoder;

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
    let slate = SlatePlan::new(VideoPath::SoftwareAv1, None, video(), &sound)
        .make()
        .expect("a slate");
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
    let plan = SlatePlan::new(
        VideoPath::SoftwareAv1,
        None,
        video(),
        &ProgramSound::default(),
    );
    assert_eq!((plan.audio.sample_rate, plan.audio.channels), (48_000, 2));
    assert!(plan.make().is_ok());
}

/// The same on a computer without NVENC, with Microsoft's software H.264
/// encoder (ADR-0324): its slate describes the stream's own pictures.
#[test]
fn the_media_foundation_slate_has_the_headers_of_the_stream_it_fills_in_for() {
    let backend = MediaFoundationBackend::new();
    let entries = backend.inventory().expect("the encoder MFTs");
    if software_choice(&entries, VideoCodec::H264).is_none() {
        println!("SKIPPED: no Microsoft software H.264 encoder");
        return;
    }
    let path = VideoPath::SystemH264 { hardware: false };
    let video = VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: 320,
        height: 180,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_000,
            buffer_ms: 1_000,
        },
        ..video()
    };
    let slate = SlatePlan::new(path, None, video.clone(), &ProgramSound::default())
        .make()
        .expect("a slate");
    let (id, _) = path.encoder(ProgramRate::Recording);
    let live = block_on(backend.open_video_encoder(&id, video)).expect("the live encoder");
    assert!(live.codec_config().is_some());
    assert_eq!(slate.video().codec_config(), live.codec_config().as_ref());
    assert_eq!(slate.video().packets().len(), 30, "one group of frames");
    assert!(slate.video().packets()[0].is_keyframe);
}
