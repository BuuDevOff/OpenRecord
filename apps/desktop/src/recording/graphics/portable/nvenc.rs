//! NVENC on Linux (ADR-0401): it encodes frames in CPU memory on a CUDA
//! card of its own, whatever composes them.

use std::sync::Arc;

use openrecord_application::ports::encoding::{EncodingPort, VideoCodec};
use openrecord_application::services::bound_encoder::BoundEncoding;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_gpu::GpuError;
use openrecord_nvenc::cuda::CudaDevice;
use openrecord_nvenc::NvencBackend;
use tracing::info;

use super::Device;

/// The card of an NVENC encoder. It holds no memory of the card while
/// nothing encodes.
pub(super) type Card = Arc<CudaDevice>;

/// The NVIDIA card called `name`, or the first one.
pub(super) fn card(name: Option<&str>) -> Result<Card, GpuError> {
    CudaDevice::create(name).map_err(|error| GpuError::NoAdapter(error.to_string()))
}

/// What NVENC offers on `card`, when it encodes H.264.
pub(super) fn h264(card: &Card) -> Result<EncoderControls, PassedOver> {
    let probe = NvencBackend::new(Arc::clone(card))
        .probe()
        .map_err(|error| {
            info!(%error, "NVENC is not offered: it does not encode the recordings");
            PassedOver::NvencNotOffered
        })?;
    openrecord_nvenc::controls(&probe)
        .filter(|controls| {
            controls
                .descriptor
                .supported_video_codecs
                .contains(&VideoCodec::H264)
        })
        .ok_or_else(|| {
            info!("NVENC does not encode H.264 here: it does not encode the recordings");
            PassedOver::NvencNotOffered
        })
}

/// NVENC on `card`. It takes no more frame once `device`, where its
/// pictures are composed, is lost.
pub(super) fn port(card: &Card, device: &Arc<Device>) -> Box<dyn EncodingPort> {
    let device = Arc::clone(device);
    Box::new(BoundEncoding::new(
        NvencBackend::new(Arc::clone(card)),
        Arc::new(move || device.removed_reason().is_err()),
    ))
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use openrecord_application::ports::compositor::FrameConverter as _;
    use openrecord_application::ports::encoding::EncoderError;
    use openrecord_application::services::program_output::ProgramRate;
    use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, Timestamp, VideoFrame};

    use super::super::{nvenc, nvenc_h264_device, AdapterPreference, Compositor, NVIDIA_VENDOR_ID};
    use super::*;
    use crate::recording::plan::VideoPath;

    const NVIDIA: AdapterPreference = AdapterPreference::Vendor(NVIDIA_VENDOR_ID);

    /// Runs with and without an NVIDIA card: both ways to ask agree.
    #[test]
    fn without_nvidias_driver_no_device_is_made_for_nvenc() {
        match (Device::create(NVIDIA), nvenc_h264_device(NVIDIA)) {
            (Ok(_), found) => println!("SKIPPED: an NVIDIA card is here: {:?}", found.err()),
            (Err(error), found) => {
                assert!(error.to_string().contains("NVENC is not available"));
                assert!(matches!(
                    found,
                    Err(PassedOver::NoNvidia | PassedOver::NvencNotOffered)
                ));
            }
        }
        // A device made for something else has no NVENC, and says so.
        let other = Device::create(AdapterPreference::Warp).unwrap();
        let (id, config) = VideoPath::NvencH264.encoder(ProgramRate::Recording);
        assert!(matches!(
            block_on(nvenc(&other).open_video_encoder(&id, config)),
            Err(EncoderError::UnsupportedConfig(_))
        ));
    }

    /// The path of a recording: composed by the app's compositor, encoded
    /// with the app's own settings.
    #[test]
    #[ignore = "needs an NVIDIA card with its Linux driver"]
    fn a_composed_picture_is_encoded_by_nvenc_live() {
        let (device, controls) = nvenc_h264_device(NVIDIA).expect("NVENC");
        println!(
            "{}, composed on {}",
            controls.descriptor.display_name,
            device.adapter().description
        );
        let path = VideoPath::NvencH264;
        let mut compositor = Compositor::new(Arc::clone(&device), path.canvas()).unwrap();
        let (id, config) = path.encoder(ProgramRate::Recording);
        let mut encoder = block_on(nvenc(&device).open_video_encoder(&id, config)).unwrap();
        assert_eq!(encoder.input_storage(), FrameStorage::Cpu);
        assert_eq!(compositor.output_storage(), FrameStorage::Cpu);
        let picture = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 64,
            height: 36,
            stride: 256,
            data: vec![90; 256 * 36].into(),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        };
        let mut packets = Vec::new();
        for index in 0..30 {
            let composed = compositor
                .convert(&picture.with_pts(Timestamp::new(index, 30)))
                .unwrap();
            encoder.feed(&composed).unwrap();
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        assert_eq!(packets.len(), 30);
        assert!(packets[0].is_keyframe);
    }
}
