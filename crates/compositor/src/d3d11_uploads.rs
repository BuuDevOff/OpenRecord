//! CPU sources kept on the Direct3D 11 device: a frame drawn again (a
//! still image, a text, a capture between two of its frames) is drawn from
//! the texture it was uploaded to, not uploaded again (ADR-0030). The
//! program preview and the program compositor both draw through
//! [`KeptUploads`].

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_gpu::d3d11::{ContextGuard, D3d11Device, LayerDraw, PooledTexture, UploadSlot};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::d3d11::{gpu_source, layer_params, upload};
use crate::scene::LayerGeometry;

/// Visible layers: the index of each one's source, and its geometry.
type Layers = [(usize, LayerGeometry)];

/// The textures of the CPU sources of the last frame drawn.
#[derive(Default)]
pub(crate) struct KeptUploads {
    uploads: Vec<Upload>,
    uploaded: u64,
    reused: u64,
}

/// Which texture holds each CPU source of a frame: (source index, upload
/// index) pairs.
pub(crate) struct Claimed(Vec<(usize, usize)>);

/// A CPU source's texture, kept while the same frame is drawn again.
struct Upload {
    slot: UploadSlot,
    /// The frame it holds.
    frame: Option<FrameKey>,
    /// Taken by the frame being drawn.
    claimed: bool,
}

/// What makes a CPU frame the same frame: its bytes (held, so that their
/// address is not reused while the texture is kept; nothing can change
/// them while they are shared) and their layout.
pub(crate) struct FrameKey {
    data: Arc<[u8]>,
    format: PixelFormat,
    width: u32,
    height: u32,
    stride: u32,
}

impl FrameKey {
    pub(crate) fn of(frame: &VideoFrame) -> Option<Self> {
        match frame {
            VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                ..
            } => Some(Self {
                data: Arc::clone(data),
                format: *format,
                width: *width,
                height: *height,
                stride: *stride,
            }),
            VideoFrame::Gpu { .. } => None,
        }
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
            && (self.format, self.width, self.height, self.stride)
                == (other.format, other.width, other.height, other.stride)
    }
}

impl std::fmt::Debug for KeptUploads {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeptUploads")
            .field("cached", &self.uploads.len())
            .field("uploaded", &self.uploaded)
            .field("reused", &self.reused)
            .finish()
    }
}

impl KeptUploads {
    /// CPU frames uploaded so far.
    pub(crate) fn uploaded(&self) -> u64 {
        self.uploaded
    }

    /// CPU frames drawn from a texture uploaded for an earlier frame.
    pub(crate) fn reused(&self) -> u64 {
        self.reused
    }

    /// Textures kept now.
    pub(crate) fn len(&self) -> usize {
        self.uploads.len()
    }

    /// Give every CPU source a layer of `scenes` uses a texture holding it:
    /// the one already holding the same frame, else a texture no other
    /// source of this frame takes (one of the same size and format first,
    /// which the upload reuses), else a new one. Both scenes of a
    /// transition go in one call: a second would give a texture the first
    /// scene draws to another frame.
    pub(crate) fn claim(
        &mut self,
        guard: &ContextGuard<'_>,
        sources: &[VideoFrame],
        scenes: &[&Layers],
    ) -> Result<Claimed, CompositorError> {
        let uploads = &mut self.uploads;
        for upload in uploads.iter_mut() {
            upload.claimed = false;
        }
        let mut wanted: Vec<(usize, FrameKey)> = Vec::new();
        for (source, _) in scenes.iter().copied().flatten() {
            if wanted.iter().any(|(index, _)| index == source) {
                continue;
            }
            if let Some(key) = FrameKey::of(&sources[*source]) {
                wanted.push((*source, key));
            }
        }
        let mut slots = Vec::with_capacity(wanted.len());
        let mut missing = Vec::new();
        // First the frames already on the GPU, so no upload overwrites them.
        for (source, key) in wanted {
            let held = uploads.iter().position(|upload| {
                !upload.claimed && upload.frame.as_ref().is_some_and(|held| held.same(&key))
            });
            if let Some(slot) = held {
                uploads[slot].claimed = true;
                slots.push((source, slot));
                self.reused += 1;
            } else {
                missing.push((source, key));
            }
        }
        for (source, key) in missing {
            let fits = |upload: &Upload| {
                upload.slot.texture().is_some_and(|texture| {
                    texture.size() == (key.width, key.height)
                        && texture.pixel_format() == Some(key.format)
                })
            };
            let free = uploads
                .iter()
                .position(|upload| !upload.claimed && fits(upload))
                .or_else(|| uploads.iter().position(|upload| !upload.claimed));
            let slot = free.unwrap_or_else(|| {
                uploads.push(Upload {
                    slot: UploadSlot::new(),
                    frame: None,
                    claimed: false,
                });
                uploads.len() - 1
            });
            let kept = &mut uploads[slot];
            kept.frame = None;
            upload(&mut kept.slot, guard, &sources[source])?;
            kept.frame = Some(key);
            kept.claimed = true;
            slots.push((source, slot));
            self.uploaded += 1;
        }
        Ok(Claimed(slots))
    }

    /// What the engine draws for the layers `geometries`: each source's
    /// texture (a GPU frame's own, or the one `claimed` for a CPU frame)
    /// and its parameters.
    pub(crate) fn draws<'a>(
        &'a self,
        device: &D3d11Device,
        sources: &'a [VideoFrame],
        claimed: &Claimed,
        geometries: &Layers,
    ) -> Result<Vec<LayerDraw<'a>>, CompositorError> {
        let mut draws = Vec::with_capacity(geometries.len());
        for (source, geometry) in geometries {
            let texture: &PooledTexture = match &sources[*source] {
                VideoFrame::Gpu { .. } => gpu_source(&sources[*source], device)?,
                VideoFrame::Cpu { .. } => claimed
                    .0
                    .iter()
                    .find(|(index, _)| index == source)
                    .and_then(|(_, slot)| self.uploads[*slot].slot.texture())
                    .ok_or_else(|| {
                        CompositorError::Unsupported("a CPU source was not uploaded".into())
                    })?,
            };
            draws.push(LayerDraw {
                source: texture,
                params: layer_params(geometry),
            });
        }
        Ok(draws)
    }

    /// Let go the textures no source of the last frame claimed, with the
    /// frames they held.
    pub(crate) fn release_unclaimed(&mut self) {
        self.uploads.retain(|upload| upload.claimed);
    }
}
