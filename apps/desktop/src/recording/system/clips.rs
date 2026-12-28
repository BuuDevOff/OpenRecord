//! How a clip is encoded as the program encodes (TASK.md 17.6c, 17.7b;
//! ADR-0301): the emergency slate and the fillers of Instant Delay.
//!
//! A second session of the encoder the program's path opens: on the
//! program's device, fed by a compositor of its own that uploads the clip's
//! pictures, when that encoder reads textures; fed by a CPU converter
//! otherwise (ADR-0330). Nothing opens until a delayed stream asks for a
//! clip, and everything closes with it.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::encoding::{EncodingPort, VideoEncoderConfig};
use openrecord_application::services::delay_protection::clip::{ClipVideoFactory, ClipVideoParts};
use openrecord_compositor::CpuConverter;

use super::super::plan::VideoPath;
use crate::recording::graphics::{Compositor, Device};

/// The canvas `encoder` takes.
pub(super) fn canvas_of(encoder: &VideoEncoderConfig) -> CanvasFormat {
    CanvasFormat {
        width: encoder.width,
        height: encoder.height,
        pixel_format: encoder.input_pixel_format,
        color_space: encoder.color_space,
    }
}

/// What draws pictures for the encoder of `path`: on `device` for one that
/// reads textures, in CPU memory otherwise.
pub(super) fn converter(
    path: VideoPath,
    device: Option<&Arc<Device>>,
    canvas: CanvasFormat,
) -> Result<Box<dyn FrameConverter>, CompositorError> {
    Ok(match device {
        Some(device) if path.reads_textures() => {
            Box::new(Compositor::new(Arc::clone(device), canvas)?)
        }
        _ => Box::new(CpuConverter::new(canvas)?),
    })
}

/// The parts that encode clips for a program encoding with `encoder`, the
/// encoder of `path`, on `device`.
pub(super) fn clip_video(
    path: VideoPath,
    device: Option<Arc<Device>>,
    encoder: &VideoEncoderConfig,
) -> ClipVideoFactory {
    let canvas = canvas_of(encoder);
    Arc::new(move || {
        let encoding: Arc<dyn EncodingPort> = Arc::from(path.encoding(device.as_ref()));
        Ok(ClipVideoParts {
            encoding,
            converter: converter(path, device.as_ref(), canvas).map_err(|e| e.to_string())?,
        })
    })
}

#[cfg(test)]
mod tests {
    use crate::recording::graphics::{AdapterPreference, BACKEND, ENCODER_READS_TEXTURES};
    use openrecord_application::ports::encoding::{
        BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    };
    use openrecord_application::services::delay_protection::clip::{
        encode_clip, ClipEncoders, ClipMedia,
    };
    use openrecord_encoding::RAV1E_BACKEND_ID;
    use openrecord_media_core::{
        ColorSpace, FrameRate, FrameStorage, PixelFormat, Timestamp, VideoFrame,
    };

    use super::*;

    fn encoder(codec: VideoCodec, format: PixelFormat) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec,
            input_pixel_format: format,
            width: 192,
            height: 108,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: 1_000,
                buffer_ms: 2_000,
            },
            gop: GopConfig {
                keyframe_interval_frames: 10,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        }
    }

    /// A grey picture smaller than the canvas.
    fn picture() -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 32,
            height: 18,
            stride: 128,
            data: Arc::from(vec![120_u8; 128 * 18]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        }
    }

    struct Grey;

    impl ClipMedia for Grey {
        fn picture(&mut self, _index: u32) -> Result<Option<VideoFrame>, String> {
            Ok(Some(picture()))
        }
    }

    /// The software path, with its real encoder.
    #[test]
    fn the_software_path_encodes_a_clip_of_the_length_asked() {
        let config = encoder(VideoCodec::Av1, PixelFormat::I420);
        let encoders = ClipEncoders::new(
            clip_video(VideoPath::SoftwareAv1, None, &config),
            BackendId::new(RAV1E_BACKEND_ID),
            config,
            None,
        );
        let studio = encoders.open().expect("a second session opens");
        let clip = encode_clip(studio, &mut Grey, 10).expect("rav1e encodes the clip");
        let video = clip.video();
        assert_eq!(video.packets().len(), 10);
        assert!(video.packets()[0].is_keyframe);
        assert!(video.codec_config().is_some());
    }

    /// The GPU path up to the encoder, on WARP: NVENC itself is not
    /// opened by a test.
    #[test]
    fn the_gpu_path_uploads_a_picture_as_the_encoder_takes_it() {
        let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
        let config = encoder(VideoCodec::H264, PixelFormat::Nv12);
        let path = VideoPath::NvencH264;
        let mut converter = converter(path, Some(&device), canvas_of(&config)).unwrap();
        assert_eq!(converter.canvas(), canvas_of(&config));
        assert_eq!(
            converter.output_storage(),
            if ENCODER_READS_TEXTURES {
                FrameStorage::Gpu { backend: BACKEND }
            } else {
                FrameStorage::Cpu
            }
        );
        let drawn = converter.convert(&picture()).unwrap();
        assert_eq!(
            (drawn.size(), drawn.format()),
            ((192, 108), PixelFormat::Nv12)
        );
        assert_eq!(drawn.storage(), converter.output_storage());
    }
}
