//! Textures of a Vulkan or Metal device as the pictures of frames, and back
//! in CPU memory for what only reads there.

use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_media_core::GpuTextureHandle;

use super::device::WgpuDevice;
use super::upload::SourceTexture;
use crate::GpuError;

/// `GpuTextureHandle::backend` of the textures of this module.
pub const BACKEND: &str = "wgpu";

/// How long reading a texture may take before the card is said to be stuck.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Rows of a texture in CPU memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    /// BGRA8 or RGBA8 pixels, as the texture has them.
    pub data: Vec<u8>,
    /// Bytes from one row to the next.
    pub stride: u32,
}

impl SourceTexture {
    /// Publish `texture` as a `"wgpu"` handle: nothing writes it as long as
    /// the handle lives.
    #[must_use]
    pub fn handle(texture: Arc<Self>) -> GpuTextureHandle {
        GpuTextureHandle::new(BACKEND, texture)
    }

    /// The texture behind `handle`, when it is one of `device`.
    ///
    /// # Errors
    ///
    /// [`GpuError::WrongDevice`] otherwise.
    pub fn from_handle<'a>(
        handle: &'a GpuTextureHandle,
        device: &WgpuDevice,
    ) -> Result<&'a Self, GpuError> {
        let texture = handle
            .downcast_ref::<Self>()
            .filter(|_| handle.backend == BACKEND)
            .ok_or_else(|| {
                GpuError::WrongDevice(format!("a {} texture, expected {BACKEND}", handle.backend))
            })?;
        if texture.device_id() != device.id() {
            return Err(GpuError::WrongDevice(format!(
                "a texture of {}, expected {}",
                texture.device_id(),
                device.id()
            )));
        }
        Ok(texture)
    }

    /// Its pixels in CPU memory. Waits for the card.
    ///
    /// # Errors
    ///
    /// A texture passes do not draw into, one of another device, or the
    /// device's.
    pub fn read(&self, device: &WgpuDevice) -> Result<Rows, GpuError> {
        const CALL: &str = "reading a texture back";
        if self.device_id() != device.id() {
            return Err(GpuError::WrongDevice(format!(
                "a texture of {}, expected {}",
                self.device_id(),
                device.id()
            )));
        }
        let (width, height) = self.size();
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let started = Instant::now();
        let failed = |message: String| {
            device.lost_during(CALL).err().unwrap_or(GpuError::Backend {
                call: CALL,
                message,
            })
        };
        let (done, mapped) = sync_channel(1);
        let (staging, submitted) = device.checked(CALL, || {
            let staging = device.device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("texture read back"),
                size: u64::from(stride) * u64::from(height),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(CALL) });
            encoder.copy_texture_to_buffer(
                self.texture().as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: None,
                    },
                },
                self.texture().size(),
            );
            let submitted = device.queue().submit([encoder.finish()]);
            staging.map_async(wgpu::MapMode::Read, .., move |result| {
                // The receiver is gone only when the wait was given up.
                let _ = done.send(result);
            });
            (staging, submitted)
        })?;
        let submitted = submitted.ok_or_else(|| failed("the card took no work".into()))?;
        device
            .device()
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submitted),
                timeout: Some(READ_TIMEOUT),
            })
            .map_err(|error| failed(error.to_string()))?;
        mapped
            .recv_timeout(READ_TIMEOUT)
            .map_err(|_| failed("the card did not finish the copy".into()))?
            .map_err(|error| failed(error.to_string()))?;
        let data = staging
            .get_mapped_range(..)
            .map_err(|error| failed(error.to_string()))?
            .to_vec();
        device
            .transfer_counters()
            .record_readback(data.len() as u64, started.elapsed());
        Ok(Rows { data, stride })
    }
}
