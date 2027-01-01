//! Windows: Direct3D 11 and Media Foundation.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_application::ports::encoding::{BackendDescriptor, EncodingPort, VideoCodec};
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
pub(in crate::recording) use openrecord_compositor::D3d11Compositor as Compositor;
pub(in crate::recording) use openrecord_encoding::media_foundation::controls;
pub(in crate::recording) use openrecord_encoding::MediaFoundationBackend as SystemEncoder;
use openrecord_encoding::{MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID};
pub(in crate::recording) use openrecord_gpu::d3d11::{
    enumerate_adapters, AdapterInfo, AdapterPreference, D3d11Device as Device, DeviceId, BACKEND,
    NVIDIA_VENDOR_ID,
};
use openrecord_gpu::d3d11::{PooledTexture, TextureReader};
use openrecord_media_core::VideoFrame;
use openrecord_nvenc::NvencBackend;
use tracing::info;

/// The encoder of a graphics card, reached through the system.
pub(in crate::recording) const HARDWARE_ENCODER_ID: &str = MF_HARDWARE_BACKEND_ID;

/// The encoder of the system that runs on the processor.
pub(in crate::recording) const SOFTWARE_ENCODER_ID: &str = MF_SOFTWARE_BACKEND_ID;

/// Whether a graphics card's own encoder reads the composed textures as
/// they are (ADR-0330).
pub(in crate::recording) const ENCODER_READS_TEXTURES: bool = true;

/// The encoders `backend` lists, a graphics card's first; none when they
/// cannot be listed.
pub(in crate::recording) fn listed(backend: &SystemEncoder) -> Vec<BackendDescriptor> {
    match backend.inventory() {
        Ok(entries) => backend.descriptors(&entries),
        Err(error) => {
            info!(%error, "Media Foundation does not list its encoders");
            Vec::new()
        }
    }
}

/// The device of `adapter` an output composes and encodes on: the one the
/// process shares on that card, which the previews and their captures use
/// too, so that one capture of a display serves both and the card holds one
/// device for them (ADR-0475). WARP, which the tests use, is never shared.
///
/// # Errors
///
/// Why Direct3D 11 makes no device there.
pub(in crate::recording) fn card_device(
    adapter: AdapterPreference,
) -> Result<Arc<Device>, openrecord_gpu::GpuError> {
    match adapter {
        AdapterPreference::Warp => Device::create(adapter),
        _ => Device::shared(adapter),
    }
}

/// NVENC on `device`.
pub(in crate::recording) fn nvenc(device: &Arc<Device>) -> Box<dyn EncodingPort> {
    Box::new(NvencBackend::new(Arc::clone(device)))
}

/// The device of `adapter`, an NVIDIA one, when NVENC encodes H.264 on it, and what
/// NVENC offers there.
///
/// # Errors
///
/// Why NVENC is not used.
pub(in crate::recording) fn nvenc_h264_device(
    adapter: AdapterPreference,
) -> Result<(Arc<Device>, EncoderControls), PassedOver> {
    let device = match card_device(adapter) {
        Ok(device) => device,
        Err(error) => {
            info!(%error, "no NVIDIA device: NVENC does not encode the recordings");
            return Err(PassedOver::NoNvidia);
        }
    };
    let probe = match NvencBackend::new(Arc::clone(&device)).probe() {
        Ok(probe) => probe,
        Err(error) => {
            info!(%error, "NVENC is not offered: it does not encode the recordings");
            return Err(PassedOver::NvencNotOffered);
        }
    };
    let h264 = openrecord_nvenc::descriptor(&probe)
        .is_some_and(|found| found.supported_video_codecs.contains(&VideoCodec::H264));
    if !h264 {
        info!("NVENC does not encode H.264 here: it does not encode the recordings");
    }
    h264.then(|| openrecord_nvenc::controls(&probe).map(|controls| (device, controls)))
        .flatten()
        .ok_or(PassedOver::NvencNotOffered)
}

/// Copies the NV12 textures of a device to the CPU, one after the other.
#[derive(Debug)]
pub(in crate::recording) struct FrameReader {
    device: Arc<Device>,
    reader: TextureReader,
}

impl FrameReader {
    /// A reader of the frames of `device`.
    ///
    /// # Errors
    ///
    /// Why the system gives it nothing to wait with.
    pub(in crate::recording) fn new(device: &Arc<Device>) -> Result<Self, CompositorError> {
        Ok(Self {
            device: Arc::clone(device),
            reader: TextureReader::new(Arc::clone(device)).map_err(|error| unread(&error))?,
        })
    }

    /// `frame`, copied to the CPU with the texture's row pitch as stride. A
    /// CPU frame is returned as it is.
    pub(in crate::recording) fn read(
        &mut self,
        frame: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        let VideoFrame::Gpu {
            format,
            width,
            height,
            handle,
            color_space,
            pts,
        } = frame
        else {
            return Ok(frame.clone());
        };
        let read = PooledTexture::from_handle(handle, &self.device)
            .and_then(|texture| self.reader.read(texture.texture()));
        let (data, stride) = read.map_err(|error| unread(&error))?;
        Ok(VideoFrame::Cpu {
            format: *format,
            width: *width,
            height: *height,
            stride,
            data,
            color_space: *color_space,
            pts: *pts,
        })
    }
}

fn unread(error: &openrecord_gpu::GpuError) -> CompositorError {
    CompositorError::Unsupported(format!("the composed frame cannot be read: {error}"))
}
