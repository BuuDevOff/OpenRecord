//! Decoding on the graphics card, for the Library's player (ADR-0357).
//!
//! Media Foundation's source reader decodes on the Direct3D 11 device it
//! is given and makes the pictures smaller there: only the pixels that are
//! shown come back to the processor. The device is the one the previews
//! share (ADR-0355), so no other is made while the window shows one.

use std::sync::Arc;

use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use tracing::debug;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIDeviceManager, IMFSourceReader, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFMediaType_Video, MFVideoFormat_RGB32, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
};

use super::stream_index;

/// The device a source reader decodes on.
pub(super) struct Card {
    manager: IMFDXGIDeviceManager,
    /// Shared for as long as the reader uses it.
    device: Arc<D3d11Device>,
}

impl Drop for Card {
    /// The reader is gone: the driver gives back what decoding took, which
    /// it would keep for as long as something else holds the device.
    fn drop(&mut self) {
        self.device.trim();
    }
}

impl Card {
    /// The default adapter's shared device; `None` where there is none.
    /// Media Foundation has started.
    pub(super) fn shared() -> Option<Self> {
        let device = D3d11Device::shared(AdapterPreference::Default)
            .inspect_err(|error| debug!(%error, "no graphics card decodes this video"))
            .ok()?;
        let (mut token, mut manager) = (0_u32, None);
        // SAFETY: two locals that outlive the call.
        unsafe { MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager) }.ok()?;
        let manager = manager?;
        // SAFETY: a live Direct3D 11 device with multithread protection on,
        // as the manager asks, and the token it came with.
        unsafe { manager.ResetDevice(device.device(), token) }.ok()?;
        Some(Self { manager, device })
    }

    /// Have the reader made with `attributes` decode here.
    pub(super) fn ask(&self, attributes: &IMFAttributes) -> windows::core::Result<()> {
        // SAFETY: attributes of a live store, which keeps its own reference
        // to the manager.
        unsafe {
            attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &self.manager)?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
        }
    }
}

/// Ask `reader`, opened on a card, for pictures of `size`; `false` when it
/// does not give them.
pub(super) fn fit_output(reader: &IMFSourceReader, size: (u32, u32)) -> bool {
    // SAFETY: a media type this thread owns, its attributes, and a live
    // reader.
    let set = unsafe {
        MFCreateMediaType().and_then(|wanted| {
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            let packed = (u64::from(size.0) << 32) | u64::from(size.1);
            wanted.SetUINT64(&MF_MT_FRAME_SIZE, packed)?;
            reader.SetCurrentMediaType(stream_index(), None, &wanted)
        })
    };
    if let Err(error) = &set {
        debug!(code = %error.code(), "the graphics card does not fit this video");
    }
    set.is_ok()
}
