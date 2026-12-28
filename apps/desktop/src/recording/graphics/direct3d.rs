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
use openrecord_gpu::d3d11::{read_texture, PooledTexture};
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
    let device = match Device::create(adapter) {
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

/// `frame`, an NV12 texture of `device`, copied to the CPU with the
/// texture's row pitch as stride. A CPU frame is returned as it is.
pub(in crate::recording) fn read_back(
    device: &Device,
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
    let failed = |error: openrecord_gpu::GpuError| {
        CompositorError::Unsupported(format!("the composed frame cannot be read: {error}"))
    };
    let texture = PooledTexture::from_handle(handle, device).map_err(failed)?;
    let image = {
        let guard = device.lock_context();
        read_texture(&guard, texture.texture()).map_err(failed)?
    };
    Ok(VideoFrame::Cpu {
        format: *format,
        width: *width,
        height: *height,
        stride: image.stride,
        data: Arc::from(image.data.into_boxed_slice()),
        color_space: *color_space,
        pts: *pts,
    })
}
