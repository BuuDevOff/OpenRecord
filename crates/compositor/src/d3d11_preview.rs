//! The program preview on the shared Direct3D 11 device (ADR-0030).
//!
//! The scene is drawn by the GPU at the preview's size, with the layer
//! pipeline of the recording's compositor, and only that small image is
//! read back, through a ring of staging textures
//! (`openrecord_gpu::d3d11::PreviewEngine`). Sources are `"d3d11"` GPU
//! frames of the same device, drawn where they are, or CPU frames, uploaded
//! once and kept on the GPU while the same frame is drawn again: an image
//! or a colour is uploaded once, a display each time it changes.
//!
//! A layer drawn so small that one preview pixel would average more than
//! `MAX_TEXELS_PER_PIXEL` source texels (a display in a well a few pixels
//! wide) is sampled bilinear instead, where the CPU renderer would have
//! drawn it: the preview never refuses a size the CPU renderer takes.
//!
//! A fade or a wipe (ADR-0195) draws both scenes into float canvases and
//! mixes them with the compositor's transition pass (`mix.hlsl`, ADR-0079)
//! before the BGRA rows are made, from the weights the CPU computes
//! ([`MixParams`]). A frame whose weight is 0 or 1 everywhere draws one
//! scene only.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer, Scene,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_gpu::d3d11::{
    ContextGuard, D3d11Device, GpuPassTimes, LayerDraw, LayerFilter, LayerParams, PooledTexture,
    PreviewEngine, PreviewStats, PreviewTicket, ReadWait, TransitionMix, UploadSlot,
    DEFAULT_RING_DEPTH, MAX_PREVIEW_SIDE, MAX_TEXELS_PER_PIXEL,
};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::cpu_scene::RgbaImage;
use crate::d3d11::{check_source_format, gpu_error, gpu_source, layer_params};
use crate::preview::preview_mix;
use crate::scene::{layer_geometry, LayerGeometry};
use crate::transition::MixParams;

/// Timestamp-query sets in flight when GPU timing is on.
const TIMING_DEPTH: usize = 16;

/// [`PreviewRenderer`] on a Direct3D 11 device.
///
/// - [`render`](PreviewRenderer::render) draws, reads back and returns the
///   frame it was asked for, waiting for the GPU without holding the
///   device's context.
/// - [`submit`](Self::submit) and [`read`](Self::read) split the two, so a
///   caller can show frame N − 1 while the GPU draws frame N.
///
/// The output matches [`CpuSceneCompositor::compose_rgb`] within the
/// tolerance of ADR-0017, as the recording's compositor does.
///
/// [`CpuSceneCompositor::compose_rgb`]: crate::CpuSceneCompositor::compose_rgb
pub struct D3d11PreviewRenderer {
    device: Arc<D3d11Device>,
    state: Mutex<State>,
}

/// Counters of a [`D3d11PreviewRenderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3d11PreviewStats {
    /// The engine's: frames submitted and read, allocations.
    pub engine: PreviewStats,
    /// CPU frames uploaded to the GPU.
    pub uploaded: u64,
    /// CPU frames drawn from a texture uploaded for an earlier frame.
    pub reused: u64,
    /// Uploaded textures kept now.
    pub cached: usize,
}

struct State {
    engine: PreviewEngine,
    uploads: Vec<Upload>,
    uploaded: u64,
    reused: u64,
}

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
struct FrameKey {
    data: Arc<[u8]>,
    format: PixelFormat,
    width: u32,
    height: u32,
    stride: u32,
}

impl FrameKey {
    fn of(frame: &VideoFrame) -> Option<Self> {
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

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
            && (self.format, self.width, self.height, self.stride)
                == (other.format, other.width, other.height, other.stride)
    }
}

impl fmt::Debug for D3d11PreviewRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("D3d11PreviewRenderer")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl D3d11PreviewRenderer {
    /// A renderer on `device` with a ring of [`DEFAULT_RING_DEPTH`] frames.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, CompositorError> {
        Self::with_ring_depth(device, DEFAULT_RING_DEPTH)
    }

    /// A renderer on `device` whose ring holds `depth` frames.
    pub fn with_ring_depth(
        device: Arc<D3d11Device>,
        depth: usize,
    ) -> Result<Self, CompositorError> {
        let engine = PreviewEngine::new(Arc::clone(&device), depth).map_err(gpu_error)?;
        Ok(Self {
            device,
            state: Mutex::new(State {
                engine,
                uploads: Vec::new(),
                uploaded: 0,
                reused: 0,
            }),
        })
    }

    /// The device the renderer draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.device
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> D3d11PreviewStats {
        let state = self.state();
        D3d11PreviewStats {
            engine: state.engine.stats(),
            uploaded: state.uploaded,
            reused: state.reused,
            cached: state.uploads.len(),
        }
    }

    /// Time drawing the layers (`composite`) and making and copying the
    /// BGRA rows (`convert`) of every following frame on the GPU.
    pub fn enable_gpu_timing(&self) -> Result<(), CompositorError> {
        self.state()
            .engine
            .enable_timing(TIMING_DEPTH)
            .map_err(gpu_error)
    }

    /// GPU times of frames that finished. With `wait`, blocks until every
    /// submitted frame has finished: for measurements only.
    pub fn gpu_times(&self, wait: bool) -> Result<GpuPassTimes, CompositorError> {
        let mut state = self.state();
        let guard = self.device.lock_context();
        if wait {
            state.engine.wait_timing(&guard)
        } else {
            state.engine.poll_timing(&guard)
        }
        .map_err(gpu_error)
    }

    /// Draw `scene`, whose layers name `sources` by index, on a `width` ×
    /// `height` preview and queue its read back; the GPU works on it after
    /// this returns. Sources are `"d3d11"` GPU frames of this device or CPU
    /// frames, in BGRA8 or RGBA8.
    pub fn submit(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<PreviewTicket, CompositorError> {
        check_size(width, height)?;
        let geometries = visible_layers(scene, sources, (width, height))?;
        let mut state = self.state();
        let State {
            engine,
            uploads,
            uploaded,
            reused,
        } = &mut *state;
        let guard = self.device.lock_context();
        let slots = claim_uploads(uploads, &guard, sources, &geometries, (uploaded, reused))?;
        let ticket = {
            let draws = layer_draws(&self.device, sources, uploads, &slots, &geometries)?;
            engine
                .submit(&guard, width, height, scene.background, &draws)
                .map_err(gpu_error)?
        };
        drop(guard);
        // Textures no source of this frame used are let go, with the
        // frames they held.
        uploads.retain(|upload| upload.claimed);
        Ok(ticket)
    }

    /// Draw the transition `frame` between two scenes whose layers name
    /// `sources` by index on a `width` × `height` preview and queue its
    /// read back, as [`submit`](Self::submit) does for one scene: both
    /// scenes drawn, then mixed on the GPU by the weights the CPU
    /// reference uses (ADR-0195).
    pub fn submit_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<PreviewTicket, CompositorError> {
        let mix = match preview_mix(frame)? {
            MixParams::Uniform(weight) if weight <= 0.0 => {
                return self.submit(frame.from, sources, width, height)
            }
            MixParams::Uniform(weight) if weight >= 1.0 => {
                return self.submit(frame.to, sources, width, height)
            }
            MixParams::Uniform(weight) => TransitionMix::Uniform(weight),
            MixParams::Wipe {
                axis,
                reversed,
                extent,
                front,
                inverse_band,
            } => TransitionMix::Wipe {
                axis: u32::from(axis == 1),
                reversed,
                extent,
                front,
                inverse_band,
            },
        };
        check_size(width, height)?;
        let outgoing = visible_layers(frame.from, sources, (width, height))?;
        let incoming = visible_layers(frame.to, sources, (width, height))?;
        let both: Vec<(usize, LayerGeometry)> = outgoing.iter().chain(&incoming).copied().collect();
        let mut state = self.state();
        let State {
            engine,
            uploads,
            uploaded,
            reused,
        } = &mut *state;
        let guard = self.device.lock_context();
        // One claim for both scenes: a second would give a texture the
        // first scene draws to another frame.
        let slots = claim_uploads(uploads, &guard, sources, &both, (uploaded, reused))?;
        let ticket = {
            let from = layer_draws(&self.device, sources, uploads, &slots, &outgoing)?;
            let to = layer_draws(&self.device, sources, uploads, &slots, &incoming)?;
            engine
                .submit_transition(
                    &guard,
                    (width, height),
                    (frame.from.background, &from),
                    (frame.to.background, &to),
                    mix,
                )
                .map_err(gpu_error)?
        };
        drop(guard);
        uploads.retain(|upload| upload.claimed);
        Ok(ticket)
    }

    /// Copy the BGRA rows of `ticket` into `out` (`width * 4` bytes a row,
    /// top to bottom). With [`ReadWait::Poll`], returns `false` at once,
    /// leaving `out` alone, when the GPU has not finished the frame.
    ///
    /// Fails when the frame was replaced before it was read: the ring
    /// wrapped, or a frame of another size was submitted.
    pub fn read(
        &self,
        ticket: PreviewTicket,
        out: &mut Vec<u8>,
        wait: ReadWait,
    ) -> Result<bool, CompositorError> {
        self.state()
            .engine
            .read(ticket, out, wait)
            .map_err(gpu_error)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while drawing leaves nothing half-updated that matters:
        // the next frame reclaims the uploads and starts a new ring slot.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PreviewRenderer for D3d11PreviewRenderer {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let ticket = self.submit(scene, sources, width, height)?;
        let mut rows = Vec::with_capacity(ticket.len());
        self.read(ticket, &mut rows, ReadWait::Block)?;
        Ok(rows)
    }
}

impl PreviewTransitionRenderer for D3d11PreviewRenderer {
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let ticket = self.submit_transition(frame, sources, width, height)?;
        let mut rows = Vec::with_capacity(ticket.len());
        self.read(ticket, &mut rows, ReadWait::Block)?;
        Ok(rows)
    }
}

/// [`CompositorError::Unsupported`] unless `width` × `height` is a preview
/// size.
fn check_size(width: u32, height: u32) -> Result<(), CompositorError> {
    if width == 0 || height == 0 || width > MAX_PREVIEW_SIDE || height > MAX_PREVIEW_SIDE {
        return Err(CompositorError::Unsupported(format!(
            "a {width}x{height} preview; sides must be 1 to {MAX_PREVIEW_SIDE}"
        )));
    }
    Ok(())
}

/// What the engine draws for the layers `geometries`: each source's
/// texture (a GPU frame's own, or the upload `slots` gave a CPU frame)
/// and its parameters.
fn layer_draws<'a>(
    device: &D3d11Device,
    sources: &'a [VideoFrame],
    uploads: &'a [Upload],
    slots: &[(usize, usize)],
    geometries: &[(usize, LayerGeometry)],
) -> Result<Vec<LayerDraw<'a>>, CompositorError> {
    let mut draws = Vec::with_capacity(geometries.len());
    for (source, geometry) in geometries {
        let texture: &PooledTexture = match &sources[*source] {
            VideoFrame::Gpu { .. } => gpu_source(&sources[*source], device)?,
            VideoFrame::Cpu { .. } => slots
                .iter()
                .find(|(index, _)| index == source)
                .and_then(|(_, slot)| uploads[*slot].slot.texture())
                .ok_or_else(|| {
                    CompositorError::Unsupported("a CPU source was not uploaded".into())
                })?,
        };
        let mut params = layer_params(geometry);
        if too_small_for_area(&params) {
            params.filter = LayerFilter::Bilinear;
        }
        draws.push(LayerDraw {
            source: texture,
            params,
        });
    }
    Ok(draws)
}

/// Whether the area filter would average more source texels for each pixel
/// of the layer than one GPU thread may.
fn too_small_for_area(params: &LayerParams) -> bool {
    let taps = |per_pixel: f32| f64::from(per_pixel.abs()).ceil() + 1.0;
    matches!(params.filter, LayerFilter::Area)
        && taps(params.to_source[0]) * taps(params.to_source[1]) > MAX_TEXELS_PER_PIXEL
}

/// The layers of `scene` that cover a pixel of the canvas, with the index
/// of their source.
fn visible_layers(
    scene: &Scene,
    sources: &[VideoFrame],
    canvas: (u32, u32),
) -> Result<Vec<(usize, LayerGeometry)>, CompositorError> {
    let mut visible = Vec::with_capacity(scene.layers.len());
    for (index, layer) in scene.layers.iter().enumerate() {
        let source = sources.get(layer.source).ok_or_else(|| {
            CompositorError::Unsupported(format!(
                "layer {index}: source {} of {}",
                layer.source,
                sources.len()
            ))
        })?;
        check_source_format(source)?;
        let geometry = layer_geometry(index, layer, source.size(), canvas)?;
        if !geometry.is_empty() {
            visible.push((layer.source, geometry));
        }
    }
    Ok(visible)
}

/// Give every CPU source a visible layer uses a texture holding it: the one
/// already holding the same frame, else a texture no other source of this
/// frame takes (one of the same size and format first, which the upload
/// reuses), else a new one. Returns `(source index, upload index)` pairs.
fn claim_uploads(
    uploads: &mut Vec<Upload>,
    guard: &ContextGuard<'_>,
    sources: &[VideoFrame],
    visible: &[(usize, LayerGeometry)],
    (uploaded, reused): (&mut u64, &mut u64),
) -> Result<Vec<(usize, usize)>, CompositorError> {
    for upload in uploads.iter_mut() {
        upload.claimed = false;
    }
    let mut wanted: Vec<(usize, FrameKey)> = Vec::new();
    for (source, _) in visible {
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
            *reused += 1;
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
        let upload = &mut uploads[slot];
        upload.frame = None;
        let image = RgbaImage::of(&sources[source])?;
        upload
            .slot
            .upload(
                guard,
                image.width,
                image.height,
                image.format,
                image.data,
                image.stride,
            )
            .map_err(gpu_error)?;
        upload.frame = Some(key);
        upload.claimed = true;
        slots.push((source, slot));
        *uploaded += 1;
    }
    Ok(slots)
}
