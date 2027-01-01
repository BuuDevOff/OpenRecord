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
//! (`MixParams`). A frame whose weight is 0 or 1 everywhere draws one
//! scene only.

use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer, Scene,
};
use openrecord_application::ports::program::{
    KeptRows, PreviewRenderer, PreviewRows, Rendered, ShownSurface,
};
use openrecord_gpu::d3d11::{
    D3d11Device, GpuPassTimes, PreviewEngine, PreviewStats, PreviewSurface, PreviewTicket,
    ReadWait, ShownRows, UploadSlot, DEFAULT_RING_DEPTH, MAX_PREVIEW_SIDE,
};
use openrecord_media_core::VideoFrame;
use tracing::{info, warn};

use crate::engine_params::{gpu_error, visible_layers};
use crate::kept_uploads::KeptUploads;
use crate::preview::preview_mix;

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
    uploads: KeptUploads<UploadSlot>,
    /// Where the frames kept on the card are presented (ADR-0474); made by
    /// the first of them, with what the views know it by: made once, and
    /// shared by every frame.
    surface: Option<(ShownSurface, PreviewSurface)>,
    /// No surface is shown: the adapter draws in software, or making or
    /// presenting one failed. The frames are read back from then on.
    no_surface: bool,
}

/// The rows of a frame presented to a surface: read from the card by the
/// first who asks for them, and kept. The card keeps one picture, the
/// latest: asked at once, as a screenshot does, they are the frame's own;
/// asked after later frames, they are those of the latest.
struct OnTheCard {
    rows: ShownRows,
    surface: ShownSurface,
    read: OnceLock<Vec<u8>>,
}

impl KeptRows for OnTheCard {
    fn rows(&self) -> &[u8] {
        self.read.get_or_init(|| {
            // Rare by design: a screenshot, a view that shows no surface.
            // One of each frame would be the read-back the surface spares,
            // and slower; the count says so in the log.
            let reads = LATE_READS.fetch_add(1, Ordering::Relaxed) + 1;
            if reads.is_power_of_two() {
                info!(reads, "a preview frame shown from the card was read back");
            }
            self.rows.read().unwrap_or_else(|error| {
                // The card is gone with the picture: black, at its size.
                warn!(%error, "a preview frame could not be read from the card");
                let (width, height) = self.rows.size();
                vec![0; width as usize * height as usize * 4]
            })
        })
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn surface(&self) -> Option<ShownSurface> {
        Some(self.surface.clone())
    }
}

/// The number of the next surface made.
static SURFACES: AtomicU64 = AtomicU64::new(1);
/// Frames shown from the card whose rows were read back afterwards.
static LATE_READS: AtomicU64 = AtomicU64::new(0);

/// Frames shown from the card, in every preview, whose rows someone asked
/// for afterwards: each was read back then.
#[must_use]
pub fn late_reads() -> u64 {
    LATE_READS.load(Ordering::Relaxed)
}

/// Frames the previews drew and did not show since the process started:
/// the system could not take them at once, and a present is never waited
/// for. None in ordinary use.
#[must_use]
pub fn presents_not_taken() -> u64 {
    openrecord_gpu::d3d11::presents_not_taken()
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
        // A software adapter (WARP, the Basic Render Driver of a virtual
        // machine or of a remote session) has no card to show a picture
        // from, and a present on one was seen never to return where
        // nothing composes the desktop: its frames are read back.
        let no_surface = device.adapter().software;
        Ok(Self {
            device,
            state: Mutex::new(State {
                engine,
                uploads: KeptUploads::default(),
                surface: None,
                no_surface,
            }),
        })
    }

    /// The device the renderer draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.device
    }

    /// Whether the engine holds a canvas: not while a scene of one layer
    /// is drawn (ADR-0473).
    #[must_use]
    pub fn holds_canvas(&self) -> bool {
        self.state().engine.holds_canvas()
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> D3d11PreviewStats {
        let state = self.state();
        D3d11PreviewStats {
            engine: state.engine.stats(),
            uploaded: state.uploads.uploaded(),
            reused: state.uploads.reused(),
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
        let geometries = visible_layers(scene, &[], sources, (width, height))?;
        let mut state = self.state();
        let State {
            engine, uploads, ..
        } = &mut *state;
        let guard = self.device.lock_context();
        let slots = uploads.claim(&guard, sources, &[&geometries])?;
        let ticket = {
            let draws = uploads.draws(&self.device, sources, &slots, &geometries)?;
            engine
                .submit(&guard, width, height, scene.background, &draws)
                .map_err(gpu_error)?
        };
        drop(guard);
        // Textures no source of this frame used are let go, with the
        // frames they held.
        uploads.release_unclaimed();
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
        let mix = preview_mix(frame)?;
        match mix.uniform() {
            Some(weight) if weight <= 0.0 => {
                return self.submit(frame.from, sources, width, height)
            }
            Some(weight) if weight >= 1.0 => return self.submit(frame.to, sources, width, height),
            _ => {}
        }
        check_size(width, height)?;
        let outgoing = visible_layers(frame.from, &[], sources, (width, height))?;
        let incoming = visible_layers(frame.to, &[], sources, (width, height))?;
        let mut state = self.state();
        let State {
            engine, uploads, ..
        } = &mut *state;
        let guard = self.device.lock_context();
        // One claim for both scenes: a second would give a texture the
        // first scene draws to another frame.
        let slots = uploads.claim(&guard, sources, &[&outgoing, &incoming])?;
        let ticket = {
            let from = uploads.draws(&self.device, sources, &slots, &outgoing)?;
            let to = uploads.draws(&self.device, sources, &slots, &incoming)?;
            engine
                .submit_transition(
                    &guard,
                    (width, height),
                    (frame.from.background, &from),
                    (frame.to.background, &to),
                    mix.into(),
                )
                .map_err(gpu_error)?
        };
        drop(guard);
        uploads.release_unclaimed();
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

impl D3d11PreviewRenderer {
    /// Make the surface the frames are shown on, unless it is made.
    fn surface_made(&self) -> Result<(), CompositorError> {
        let mut state = self.state();
        if state.surface.is_none() {
            state.surface = Some(self.new_surface()?);
        }
        Ok(())
    }

    /// A surface, and what the views know it by.
    fn new_surface(&self) -> Result<(ShownSurface, PreviewSurface), CompositorError> {
        let surface = PreviewSurface::new(Arc::clone(&self.device)).map_err(gpu_error)?;
        let content = surface.content();
        let known = ShownSurface {
            id: SURFACES.fetch_add(1, Ordering::Relaxed),
            content: Arc::new(move || Box::new(content.unknown()) as Box<dyn Any>),
        };
        Ok((known, surface))
    }

    /// Draw `scene` as [`submit`](Self::submit) does and present it to the
    /// renderer's surface, made now if there is none: nothing is read
    /// back. The frame returned names that surface, and reads its rows
    /// from the card if someone asks for them.
    pub fn show(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<PreviewRows, CompositorError> {
        check_size(width, height)?;
        let geometries = visible_layers(scene, &[], sources, (width, height))?;
        let mut state = self.state();
        let State {
            engine,
            uploads,
            surface,
            ..
        } = &mut *state;
        let (known, surface) = match surface {
            Some(made) => made,
            empty => empty.insert(self.new_surface()?),
        };
        let guard = self.device.lock_context();
        let slots = uploads.claim(&guard, sources, &[&geometries])?;
        let rows = {
            let draws = uploads.draws(&self.device, sources, &slots, &geometries)?;
            engine
                .submit_shown(&guard, (width, height), scene.background, &draws, surface)
                .map_err(gpu_error)?
        };
        drop(guard);
        uploads.release_unclaimed();
        Ok(PreviewRows::kept(Arc::new(OnTheCard {
            rows,
            surface: known.clone(),
            read: OnceLock::new(),
        })))
    }
}

impl D3d11PreviewRenderer {
    /// What the frame before the last one shown put on the surface, as
    /// rows; `None` before the first. Waits for the GPU: for the tests
    /// that compare the surface with the rows read back.
    pub fn surface_before_last(&self) -> Option<Result<Vec<u8>, CompositorError>> {
        let state = self.state();
        let (_, surface) = state.surface.as_ref()?;
        Some(surface.before_last().map_err(gpu_error))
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

    fn render_kept(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Rendered, CompositorError> {
        if self.state().no_surface {
            return self
                .render(scene, sources, width, height)
                .map(Rendered::Rows);
        }
        let error = match self
            .surface_made()
            .and_then(|()| self.show(scene, sources, width, height))
        {
            Ok(rows) => return Ok(Rendered::Kept(rows)),
            // A card that is gone is the caller's to recover from.
            Err(error) if self.device.removed_reason().is_err() => return Err(error),
            Err(error) => error,
        };
        // A frame that cannot be drawn at all fails here too, and says
        // nothing of the surface. One that is drawn was refused by the
        // surface alone: the card still draws, and the frames are read
        // back from now on, as where there is no surface.
        let rows = self.render(scene, sources, width, height)?;
        warn!(%error, "no surface for the preview: its frames are read back");
        let mut state = self.state();
        state.no_surface = true;
        state.surface = None;
        drop(state);
        Ok(Rendered::Rows(rows))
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
