//! CPU sources kept in the graphics card's memory: a frame drawn again (a
//! still image, a text, a capture between two of its frames) is drawn from
//! the texture it was uploaded to, not uploaded again (ADR-0030). The
//! program preview and the program compositor both draw through
//! [`KeptUploads`], on Direct3D 11 as on Vulkan and Metal.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::scene::LayerGeometry;

/// Visible layers: the index of each one's source, and its geometry.
pub(crate) type Layers = [(usize, LayerGeometry)];

/// A texture that CPU frames are uploaded into, one after the other.
pub(crate) trait Slot: Default {
    /// What an upload goes through: the device, or its locked context.
    type On<'a>;

    /// Whether a frame of this size and format goes in the texture as it is.
    fn fits(&self, size: (u32, u32), format: PixelFormat) -> bool;

    /// Replace what the texture holds with `frame`, a CPU frame.
    fn put(&mut self, on: &Self::On<'_>, frame: &VideoFrame) -> Result<(), CompositorError>;
}

/// The textures of the CPU sources of the last frame drawn.
pub(crate) struct KeptUploads<S> {
    uploads: Vec<Upload<S>>,
    uploaded: u64,
    reused: u64,
}

/// Which texture holds each CPU source of a frame: (source index, upload
/// index) pairs.
pub(crate) struct Claimed(Vec<(usize, usize)>);

/// A CPU source's texture, kept while the same frame is drawn again.
struct Upload<S> {
    slot: S,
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

impl<S> Default for KeptUploads<S> {
    fn default() -> Self {
        Self {
            uploads: Vec::new(),
            uploaded: 0,
            reused: 0,
        }
    }
}

impl<S> std::fmt::Debug for KeptUploads<S> {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeptUploads")
            .field("cached", &self.uploads.len())
            .field("uploaded", &self.uploaded)
            .field("reused", &self.reused)
            .finish()
    }
}

impl<S: Slot> KeptUploads<S> {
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
        on: &S::On<'_>,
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
            let fits = |upload: &Upload<S>| upload.slot.fits((key.width, key.height), key.format);
            let free = uploads
                .iter()
                .position(|upload| !upload.claimed && fits(upload))
                .or_else(|| uploads.iter().position(|upload| !upload.claimed));
            let slot = free.unwrap_or_else(|| {
                uploads.push(Upload {
                    slot: S::default(),
                    frame: None,
                    claimed: false,
                });
                uploads.len() - 1
            });
            let kept = &mut uploads[slot];
            kept.frame = None;
            kept.slot.put(on, &sources[source])?;
            kept.frame = Some(key);
            kept.claimed = true;
            slots.push((source, slot));
            self.uploaded += 1;
        }
        Ok(Claimed(slots))
    }

    /// The texture `claimed` for the CPU frame `source`.
    pub(crate) fn of(&self, claimed: &Claimed, source: usize) -> Option<&S> {
        claimed
            .0
            .iter()
            .find(|(index, _)| *index == source)
            .map(|(_, slot)| &self.uploads[*slot].slot)
    }

    /// Let go the textures no source of the last frame claimed, with the
    /// frames they held.
    pub(crate) fn release_unclaimed(&mut self) {
        self.uploads.retain(|upload| upload.claimed);
    }
}
