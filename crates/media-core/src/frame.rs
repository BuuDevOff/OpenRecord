//! Frame types that cross trait boundaries.

use std::sync::Arc;

use crate::{ChannelLayout, ColorSpace, PixelFormat, SampleFormat, Timestamp};

/// Shared, read-only reference to a GPU texture owned by an adapter.
///
/// The actual texture (`ID3D11Texture2D`, `VkImage`, `MTLTexture`,
/// `IOSurface`, DMA-BUF) is described by a type of the crate that shares
/// it between adapters (`openrecord-gpu` for Direct3D 11, ADR-0017);
/// media-core deliberately keeps its representation opaque.
///
/// Contract (ADR-0017):
///
/// - Once a frame is published, its texture is **read-only**. Any number
///   of clones of the handle may read it, from any thread, following the
///   backend's own synchronization rules.
/// - The producer's pool reuses the texture only after the **last clone**
///   is dropped. Repeating a frame ([`VideoFrame::with_pts`]) clones the
///   handle, so a repeated texture stays valid.
/// - Consumers check [`backend`](Self::backend) (and the backend's device
///   identity) before using the resource, and refuse frames they cannot
///   read instead of guessing.
#[derive(Debug, Clone)]
pub struct GpuTextureHandle {
    /// Opaque backend identifier (e.g. `"d3d11"`, `"vulkan"`,
    /// `"metal.iosurface"`).
    pub backend: &'static str,
    /// The backend-specific resource, kept alive by the `Arc`. Read it
    /// with [`downcast_ref`](Self::downcast_ref).
    pub resource: Arc<dyn std::any::Any + Send + Sync>,
}

impl GpuTextureHandle {
    /// A handle on `resource`, a texture of `backend`.
    #[must_use]
    pub fn new<T: std::any::Any + Send + Sync>(backend: &'static str, resource: Arc<T>) -> Self {
        Self { backend, resource }
    }

    /// The resource as a `T`, or `None` when it is of another type.
    #[must_use]
    pub fn downcast_ref<T: std::any::Any>(&self) -> Option<&T> {
        self.resource.downcast_ref::<T>()
    }
}

/// Where the pixels of a [`VideoFrame`] live. Stages that pass frames to
/// each other compare it to refuse a pipeline whose stages cannot read
/// each other's frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameStorage {
    /// In CPU memory ([`VideoFrame::Cpu`]).
    Cpu,
    /// On the GPU ([`VideoFrame::Gpu`]), as textures of `backend`
    /// ([`GpuTextureHandle::backend`]).
    Gpu {
        /// Backend identifier, such as `"d3d11"`.
        backend: &'static str,
    },
}

/// A single video frame, either on the CPU or referenced on the GPU.
///
/// Open Record keeps frames zero-copy when a GPU path is available. For
/// CPU frames, the payload is wrapped in an [`Arc`] so the same buffer
/// can be shared between the encoder thread and the preview thread
/// without duplication.
#[derive(Debug, Clone)]
pub enum VideoFrame {
    /// CPU-resident frame.
    Cpu {
        /// Pixel format.
        format: PixelFormat,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Row stride in bytes (plane 0).
        stride: u32,
        /// Pixel data, shared ownership.
        data: Arc<[u8]>,
        /// Color space description.
        color_space: ColorSpace,
        /// Presentation timestamp.
        pts: Timestamp,
    },
    /// GPU-resident frame.
    Gpu {
        /// Pixel format.
        format: PixelFormat,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Opaque texture handle.
        handle: GpuTextureHandle,
        /// Color space description.
        color_space: ColorSpace,
        /// Presentation timestamp.
        pts: Timestamp,
    },
}

impl VideoFrame {
    /// Presentation timestamp of the frame, regardless of its storage.
    #[must_use]
    pub fn pts(&self) -> Timestamp {
        match self {
            Self::Cpu { pts, .. } | Self::Gpu { pts, .. } => *pts,
        }
    }

    /// The same picture presented at `pts`. Pixel data is shared, not
    /// copied, so repeating a frame is cheap.
    #[must_use]
    pub fn with_pts(&self, pts: Timestamp) -> Self {
        let mut frame = self.clone();
        match &mut frame {
            Self::Cpu { pts: at, .. } | Self::Gpu { pts: at, .. } => *at = pts,
        }
        frame
    }

    /// Pixel format of the frame, regardless of its storage.
    #[must_use]
    pub fn format(&self) -> PixelFormat {
        match self {
            Self::Cpu { format, .. } | Self::Gpu { format, .. } => *format,
        }
    }

    /// Color space of the frame, regardless of its storage.
    #[must_use]
    pub fn color_space(&self) -> ColorSpace {
        match self {
            Self::Cpu { color_space, .. } | Self::Gpu { color_space, .. } => *color_space,
        }
    }

    /// `(width, height)` in pixels, regardless of storage.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Cpu { width, height, .. } | Self::Gpu { width, height, .. } => (*width, *height),
        }
    }

    /// Where the frame's pixels live.
    #[must_use]
    pub fn storage(&self) -> FrameStorage {
        match self {
            Self::Cpu { .. } => FrameStorage::Cpu,
            Self::Gpu { handle, .. } => FrameStorage::Gpu {
                backend: handle.backend,
            },
        }
    }
}

/// A single audio frame holding one encoding period worth of samples.
#[derive(Debug, Clone)]
pub struct AudioFrame {
    /// Sample format.
    pub format: SampleFormat,
    /// Channel layout.
    pub layout: ChannelLayout,
    /// Sample rate in Hertz.
    pub sample_rate: u32,
    /// Number of samples per channel contained in `data`.
    pub samples_per_channel: u32,
    /// Interleaved or planar sample payload, shared ownership.
    pub data: Arc<[u8]>,
    /// Presentation timestamp.
    pub pts: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_frame_accessors_work_for_both_storage_variants() {
        let cpu = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            stride: 1920,
            data: Arc::from(vec![0u8; 16].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        };
        assert_eq!(cpu.size(), (1920, 1080));
        assert_eq!(cpu.format(), PixelFormat::Nv12);
        assert_eq!(cpu.pts(), Timestamp::new(0, 60));

        let gpu = VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width: 3840,
            height: 2160,
            handle: GpuTextureHandle {
                backend: "test",
                resource: Arc::new(()),
            },
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(7, 60),
        };
        assert_eq!(gpu.size(), (3840, 2160));
        assert_eq!(gpu.format(), PixelFormat::Bgra8);
        let repeated = gpu.with_pts(Timestamp::new(8, 60));
        assert_eq!(repeated.pts(), Timestamp::new(8, 60));
        assert_eq!(gpu.pts(), Timestamp::new(7, 60));
        assert_eq!(gpu.pts(), Timestamp::new(7, 60));
    }

    #[derive(Debug, PartialEq)]
    struct FakeTexture(u32);

    fn gpu_frame(handle: GpuTextureHandle) -> VideoFrame {
        VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width: 16,
            height: 16,
            handle,
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 60),
        }
    }

    #[test]
    fn storage_tells_cpu_and_gpu_frames_and_their_backend_apart() {
        let cpu = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 60),
        };
        assert_eq!(cpu.storage(), FrameStorage::Cpu);

        let d3d11 = gpu_frame(GpuTextureHandle::new("d3d11", Arc::new(FakeTexture(1))));
        let vulkan = gpu_frame(GpuTextureHandle::new("vulkan", Arc::new(FakeTexture(1))));
        assert_eq!(d3d11.storage(), FrameStorage::Gpu { backend: "d3d11" });
        assert_ne!(d3d11.storage(), vulkan.storage());
        assert_ne!(d3d11.storage(), FrameStorage::Cpu);
    }

    #[test]
    fn handles_downcast_only_to_their_own_resource_type() {
        let handle = GpuTextureHandle::new("d3d11", Arc::new(FakeTexture(42)));
        assert_eq!(handle.downcast_ref::<FakeTexture>(), Some(&FakeTexture(42)));
        assert_eq!(handle.downcast_ref::<u32>(), None);
    }

    #[test]
    fn repeats_share_the_texture_until_the_last_clone_drops() {
        let texture = Arc::new(FakeTexture(7));
        let frame = gpu_frame(GpuTextureHandle::new("d3d11", Arc::clone(&texture)));
        let repeat = frame.with_pts(Timestamp::new(1, 60));
        assert_eq!(Arc::strong_count(&texture), 3);

        let (VideoFrame::Gpu { handle: a, .. }, VideoFrame::Gpu { handle: b, .. }) =
            (&frame, &repeat)
        else {
            unreachable!()
        };
        let a = a.downcast_ref::<FakeTexture>().unwrap();
        let b = b.downcast_ref::<FakeTexture>().unwrap();
        assert!(std::ptr::eq(a, b), "a repeat must not copy the texture");

        drop(frame);
        assert_eq!(Arc::strong_count(&texture), 2);
        drop(repeat);
        assert_eq!(Arc::strong_count(&texture), 1);
    }
}
