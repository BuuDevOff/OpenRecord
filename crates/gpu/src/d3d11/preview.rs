//! The program preview's Direct3D 11 passes (ADR-0030).
//!
//! The scene's layers are drawn exactly as [`ComposeEngine`] draws them
//! (the same shaders, constants and blend, through [`LayerPipeline`]), at
//! the size of the preview rather than the program canvas. The float
//! canvas is then quantized into 8-bit BGRA rows and copied into a ring of
//! staging textures, which the CPU maps. Only that small image crosses to
//! the CPU, never a full-size source.
//!
//! - **Sizes.** The preview follows the well on screen, so any size from
//!   1 × 1 to [`MAX_PREVIEW_SIDE`] is accepted, odd or even. The canvas,
//!   the BGRA target and the staging ring are reallocated only when the
//!   size changes.
//! - **Transitions.** [`submit_transition`](PreviewEngine::submit_transition)
//!   draws two scenes into float canvases of their own and mixes them with
//!   the compositor's transition pass (`mix.hlsl`, ADR-0079) into the
//!   canvas the BGRA rows are made from (ADR-0195). The two canvases are
//!   made on the first transition and kept with the other targets.
//! - **Ring.** [`submit`](PreviewEngine::submit) queues a frame into the
//!   next staging texture and returns a ticket; [`read`](PreviewEngine::read)
//!   maps it. A caller that reads the previous frame while the GPU draws
//!   the current one never waits; a caller that needs the frame it just
//!   submitted waits for it, without holding the context guard: the map is
//!   tried with `D3D11_MAP_FLAG_DO_NOT_WAIT`, and the guard is taken only
//!   for each try and for the unmap (ADR-0017 forbids holding it across a
//!   wait). Between two tries the thread sleeps until Windows says that
//!   the GPU has finished the frame (ADR-0358).
//!
//! [`ComposeEngine`]: super::ComposeEngine

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{
    ID3D11PixelShader, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_FORMAT_SUPPORT_BLENDABLE,
    D3D11_FORMAT_SUPPORT_RENDER_TARGET, D3D11_FORMAT_SUPPORT_SHADER_LOAD, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R8G8B8A8_UINT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;

use super::compose::{
    abandon, begin, check_formats, create_target, end, pixel_shader, rect, viewport, GpuPassTimes,
    LayerDraw, LayerPipeline, MixConstants, Pass, PassTimers, PreparedLayer, Target,
    PS_DIRECT_ROWS, PS_MIX, PS_TO_BGRA,
};
use super::context::ContextGuard;
use super::device::D3d11Device;
use super::done::{Done, Patience};
use super::shown::{PreviewSurface, ShownRows};
use super::timing::GpuTimer;
use crate::params::TransitionMix;
use crate::GpuError;

/// Largest preview side.
pub const MAX_PREVIEW_SIDE: u32 = 8_192;

/// Staging textures in the ring by default: the frame being drawn, the one
/// being read, and one spare.
pub const DEFAULT_RING_DEPTH: usize = 3;

/// Most staging textures in a ring.
pub const MAX_RING_DEPTH: usize = 8;

/// How long [`PreviewEngine::read`] waits for a frame before it reports
/// the GPU as stuck.
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// A frame submitted to the GPU, to read with [`PreviewEngine::read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "read the frame with PreviewEngine::read"]
pub struct PreviewTicket {
    sequence: u64,
    slot: usize,
    width: u32,
    height: u32,
}

impl PreviewTicket {
    /// `(width, height)` of the frame.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Frames submitted on the engine before this one, plus one.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Bytes of the frame's BGRA rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    /// Whether the frame has no pixels (never: sizes start at 1 × 1).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Whether [`PreviewEngine::read`] waits for a frame the GPU has not
/// finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadWait {
    /// Wait until it is ready.
    Block,
    /// Return at once when it is not.
    Poll,
}

/// Counters of a [`PreviewEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreviewStats {
    /// Frames submitted.
    pub submitted: u64,
    /// Frames presented to a surface, with no copy for the CPU.
    pub shown: u64,
    /// Frames read.
    pub read: u64,
    /// Frames replaced in the ring before anyone read them.
    pub overwritten: u64,
    /// Times the targets and the ring were (re)allocated for a new size.
    pub allocations: u64,
    /// Reads that found their frame still being drawn.
    pub waited: u64,
    /// Bytes between the rows of the last staging texture read: at least
    /// `width * 4`, often more, as the driver aligns rows.
    pub row_pitch: usize,
    /// How long the last read took to map its frame, waiting for the GPU
    /// included.
    pub last_map: Duration,
    /// How long the last read took to copy the mapped rows out.
    pub last_copy: Duration,
}

/// One staging texture of the ring.
struct Staging {
    texture: ID3D11Texture2D,
    /// Sequence of the frame it holds, until that frame is read.
    holds: Option<u64>,
    /// Set when the GPU has finished the frame.
    done: Done,
}

/// Everything sized to the preview.
struct Targets {
    width: u32,
    height: u32,
    /// Premultiplied R'G'B' in 0..255 and alpha, as the scene pipeline
    /// draws it; made by the first frame that needs it, and let go by the
    /// first that is one layer drawn with no canvas (ADR-0473).
    canvas: Option<Target>,
    /// The BGRA rows (an `R8G8B8A8_UINT` texture written blue first).
    /// Shared with the frames shown from it, which read it if someone
    /// asks for their bytes: every frame is drawn into the same one.
    rows: Arc<Target>,
    /// The outgoing and incoming scenes of a transition, mixed into
    /// `canvas`; made on the first transition at this size.
    transition: Option<[Target; 2]>,
    /// Made by the first frame that is read back: none while every frame
    /// is shown from the card.
    staging: Vec<Staging>,
    next: usize,
}

/// The preview's passes on one device: scene layers at any size, BGRA
/// rows, and a staging ring for the CPU.
pub struct PreviewEngine {
    pipeline: LayerPipeline,
    to_bgra: ID3D11PixelShader,
    direct_rows: ID3D11PixelShader,
    mix: ID3D11PixelShader,
    depth: usize,
    targets: Option<Targets>,
    sequence: u64,
    timers: Option<PassTimers>,
    patience: Patience,
    stats: PreviewStats,
}

impl fmt::Debug for PreviewEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewEngine")
            .field("device", &self.pipeline.device.id())
            .field("depth", &self.depth)
            .field("size", &self.size())
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl PreviewEngine {
    /// An engine on `device` whose ring holds `depth` frames (1 to
    /// [`MAX_RING_DEPTH`]). Nothing is sized until the first frame.
    ///
    /// Fails with [`GpuError::Invalid`] when the device cannot render the
    /// float canvas or the BGRA rows, or when the shaders do not compile.
    pub fn new(device: Arc<D3d11Device>, depth: usize) -> Result<Self, GpuError> {
        if !(1..=MAX_RING_DEPTH).contains(&depth) {
            return Err(GpuError::Invalid(format!(
                "a preview ring holds 1 to {MAX_RING_DEPTH} frames, not {depth}"
            )));
        }
        check_formats(
            &device,
            &[
                (
                    DXGI_FORMAT_R32G32B32A32_FLOAT,
                    "R32G32B32A32_FLOAT",
                    &[
                        D3D11_FORMAT_SUPPORT_RENDER_TARGET,
                        D3D11_FORMAT_SUPPORT_BLENDABLE,
                        D3D11_FORMAT_SUPPORT_SHADER_LOAD,
                    ],
                ),
                (
                    DXGI_FORMAT_R8G8B8A8_UINT,
                    "R8G8B8A8_UINT",
                    &[D3D11_FORMAT_SUPPORT_RENDER_TARGET],
                ),
            ],
        )?;
        let to_bgra = pixel_shader(&device, PS_TO_BGRA)?;
        let direct_rows = pixel_shader(&device, PS_DIRECT_ROWS)?;
        let mix = pixel_shader(&device, PS_MIX)?;
        let pipeline = LayerPipeline::new(device)?;
        Ok(Self {
            pipeline,
            to_bgra,
            direct_rows,
            mix,
            depth,
            targets: None,
            sequence: 0,
            timers: None,
            patience: Patience::default(),
            stats: PreviewStats::default(),
        })
    }

    /// The device the engine draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.pipeline.device
    }

    /// `(width, height)` of the last frame, if any.
    #[must_use]
    pub fn size(&self) -> Option<(u32, u32)> {
        self.targets
            .as_ref()
            .map(|targets| (targets.width, targets.height))
    }

    /// Frames the ring holds.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> PreviewStats {
        self.stats
    }

    /// Time every following frame with timestamp queries: drawing the
    /// layers (`composite`) and making and copying the BGRA rows
    /// (`convert`). `depth` frames may be in flight before frames go
    /// untimed.
    pub fn enable_timing(&mut self, depth: usize) -> Result<(), GpuError> {
        self.timers = Some(PassTimers {
            composite: GpuTimer::new(&self.pipeline.device, depth)?,
            convert: GpuTimer::new(&self.pipeline.device, depth)?,
        });
        Ok(())
    }

    /// Times of frames whose GPU work finished, without waiting.
    pub fn poll_timing(&mut self, guard: &ContextGuard<'_>) -> Result<GpuPassTimes, GpuError> {
        self.pipeline.check_guard(guard)?;
        let Some(timers) = &mut self.timers else {
            return Ok(GpuPassTimes::default());
        };
        Ok(GpuPassTimes {
            composite: timers.composite.poll(guard)?,
            convert: timers.convert.poll(guard)?,
        })
    }

    /// Times of every frame submitted so far, waiting for the GPU. Blocks
    /// while holding `guard`: for measurements only.
    pub fn wait_timing(&mut self, guard: &ContextGuard<'_>) -> Result<GpuPassTimes, GpuError> {
        self.pipeline.check_guard(guard)?;
        let Some(timers) = &mut self.timers else {
            return Ok(GpuPassTimes::default());
        };
        Ok(GpuPassTimes {
            composite: timers.composite.wait_all(guard)?,
            convert: timers.convert.wait_all(guard)?,
        })
    }

    /// Draw `layers` back to front over `background` (R'G'B') on a
    /// `width` × `height` preview, make its BGRA rows and queue their copy
    /// into the next staging texture. The commands are flushed to the GPU
    /// before returning; nothing waits for them.
    ///
    /// A frame still unread in that staging texture is dropped (counted in
    /// [`PreviewStats::overwritten`]).
    pub fn submit(
        &mut self,
        guard: &ContextGuard<'_>,
        width: u32,
        height: u32,
        background: [u8; 3],
        layers: &[LayerDraw<'_>],
    ) -> Result<PreviewTicket, GpuError> {
        self.pipeline.check_guard(guard)?;
        check_size(width, height)?;
        let prepared = self.pipeline.prepare(layers, (width, height))?;
        self.ensure_targets(width, height)?;
        // One Normal layer is asked for once per pixel of the rows, as the
        // canvas would ask: it needs no canvas, at any scale.
        if let [only] = prepared.as_slice() {
            if only.is_normal() {
                self.hold_canvas(false)?;
                return self.draw_frame(
                    guard,
                    Composite::Layer {
                        background,
                        layer: only,
                    },
                    None,
                );
            }
        }
        self.hold_canvas(true)?;
        self.draw_frame(
            guard,
            Composite::Scene {
                background,
                layers: &prepared,
            },
            None,
        )
    }

    /// Draw a frame as [`submit`](Self::submit) does and present it to
    /// `surface` instead of queueing a copy for the CPU. The rows stay on
    /// the card, in the value returned, for whoever wants their bytes.
    pub fn submit_shown(
        &mut self,
        guard: &ContextGuard<'_>,
        (width, height): (u32, u32),
        background: [u8; 3],
        layers: &[LayerDraw<'_>],
        surface: &mut PreviewSurface,
    ) -> Result<ShownRows, GpuError> {
        self.pipeline.check_guard(guard)?;
        check_size(width, height)?;
        let prepared = self.pipeline.prepare(layers, (width, height))?;
        self.ensure_targets(width, height)?;
        let composite = match prepared.as_slice() {
            [only] if only.is_normal() => {
                self.hold_canvas(false)?;
                Composite::Layer {
                    background,
                    layer: only,
                }
            }
            _ => {
                self.hold_canvas(true)?;
                Composite::Scene {
                    background,
                    layers: &prepared,
                }
            }
        };
        let _shown = self.draw_frame(guard, composite, Some(surface))?;
        let Some(targets) = self.targets.as_ref() else {
            unreachable!("sized above");
        };
        Ok(ShownRows::new(
            Arc::clone(&self.pipeline.device),
            Arc::clone(&targets.rows),
            (width, height),
        ))
    }

    /// Make the staging ring of the current targets, unless it is made.
    fn ensure_staging(&mut self) -> Result<(), GpuError> {
        let Some(targets) = self.targets.as_mut() else {
            return Ok(());
        };
        if !targets.staging.is_empty() {
            return Ok(());
        }
        let device = &self.pipeline.device;
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: targets.width,
            Height: targets.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UINT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            MiscFlags: 0,
        };
        targets.staging = (0..self.depth)
            .map(|_| {
                Ok(Staging {
                    texture: device.create_texture_from_desc(&staging_desc)?,
                    holds: None,
                    done: Done::new()?,
                })
            })
            .collect::<Result<Vec<_>, GpuError>>()?;
        targets.next = 0;
        Ok(())
    }

    /// Draw `from` and `to`, each a background (R'G'B') and its layers
    /// back to front, on a `width` × `height` preview, mix them with `mix`
    /// as the compositor mixes a transition (ADR-0079), make the BGRA rows
    /// of the result and queue their copy, as [`submit`](Self::submit)
    /// does.
    pub fn submit_transition(
        &mut self,
        guard: &ContextGuard<'_>,
        (width, height): (u32, u32),
        from: ([u8; 3], &[LayerDraw<'_>]),
        to: ([u8; 3], &[LayerDraw<'_>]),
        mix: TransitionMix,
    ) -> Result<PreviewTicket, GpuError> {
        self.pipeline.check_guard(guard)?;
        check_size(width, height)?;
        let outgoing = self.pipeline.prepare(from.1, (width, height))?;
        let incoming = self.pipeline.prepare(to.1, (width, height))?;
        self.ensure_targets(width, height)?;
        self.hold_canvas(true)?;
        let Some(targets) = self.targets.as_mut() else {
            unreachable!("sized above");
        };
        if targets.transition.is_none() {
            let device = &self.pipeline.device;
            let float = || create_target(device, width, height, DXGI_FORMAT_R32G32B32A32_FLOAT);
            targets.transition = Some([float()?, float()?]);
        }
        self.draw_frame(
            guard,
            Composite::Transition {
                from: (from.0, &outgoing),
                to: (to.0, &incoming),
                mix: MixConstants::from(mix),
            },
            None,
        )
    }

    /// Draw `composite` into the canvas of the current targets, make its
    /// BGRA rows and queue their copy into the next staging texture.
    ///
    /// With a surface to `show` it on, the rows are presented to it
    /// instead, and the ticket returned names no frame that can be read.
    fn draw_frame(
        &mut self,
        guard: &ContextGuard<'_>,
        composite: Composite<'_>,
        mut show: Option<&mut PreviewSurface>,
    ) -> Result<PreviewTicket, GpuError> {
        if show.is_none() {
            // A frame read back needs the ring, which a preview that only
            // shows its frames never makes.
            self.ensure_staging()?;
        }
        let Some(targets) = self.targets.as_mut() else {
            unreachable!("sized by the callers");
        };
        let (width, height) = (targets.width, targets.height);
        let slot = targets.next;
        let sequence = self.sequence + 1;

        let context = guard.context();
        let pipeline = &self.pipeline;
        let to_bgra = &self.to_bgra;
        let direct_rows = &self.direct_rows;
        let mix_shader = &self.mix;
        let canvas = targets.canvas.as_ref();
        let held = || canvas.ok_or_else(|| GpuError::Invalid("the preview has no canvas".into()));
        let mut timers = self.timers.take();
        let mut open = None;
        let result = (|| {
            open = begin(&mut timers, guard, Pass::Composite)?;
            match composite {
                Composite::Layer { .. } => {}
                Composite::Scene { background, layers } => {
                    pipeline.draw(guard, &held()?.rtv, (width, height), background, layers)?;
                }
                Composite::Transition { from, to, mix } => {
                    let Some([outgoing, incoming]) = &targets.transition else {
                        unreachable!("made by submit_transition");
                    };
                    pipeline.draw(guard, &outgoing.rtv, (width, height), from.0, from.1)?;
                    pipeline.draw(guard, &incoming.rtv, (width, height), to.0, to.1)?;
                    pipeline.write_constants(guard, &mix)?;
                    // SAFETY: neither scene canvas is bound as a target any
                    // more (`draw` unbinds it); the canvas, the views and
                    // the shader belong to the guard's device; the views
                    // are unbound again before the canvas is read. The
                    // guard gives this thread the context.
                    unsafe {
                        context.OMSetBlendState(None, None, u32::MAX);
                        context.OMSetRenderTargets(Some(&[Some(held()?.rtv.clone())]), None);
                        context.RSSetViewports(Some(&[viewport(width, height)]));
                        context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
                        context.PSSetShaderResources(
                            0,
                            Some(&[Some(outgoing.srv.clone()), Some(incoming.srv.clone())]),
                        );
                        context.PSSetShader(mix_shader, None);
                        context.Draw(3, 0);
                        context.OMSetRenderTargets(None, None);
                        context.PSSetShaderResources(0, Some(&[None, None]));
                    }
                }
            }
            end(&mut timers, guard, open.take())?;
            open = begin(&mut timers, guard, Pass::Convert)?;
            let source = match composite {
                Composite::Layer { background, layer } => {
                    pipeline.bind_direct(guard, layer, None, background)?;
                    None
                }
                Composite::Scene { .. } | Composite::Transition { .. } => Some(held()?.srv.clone()),
            };
            // SAFETY: the canvas is no longer a render target (`draw` and
            // the mix unbind it); the BGRA target, the staging texture, the
            // view and the shader belong to the guard's device; the staging
            // texture has the size and format of the BGRA target, as
            // CopyResource requires, and is not mapped (reads unmap before
            // returning). The guard gives this thread the context.
            unsafe {
                context.OMSetRenderTargets(Some(&[Some(targets.rows.rtv.clone())]), None);
                context.RSSetViewports(Some(&[viewport(width, height)]));
                context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
                if let Some(canvas) = source {
                    context.PSSetShader(to_bgra, None);
                    context.PSSetShaderResources(0, Some(&[Some(canvas)]));
                } else {
                    context.PSSetShader(direct_rows, None);
                }
                context.Draw(3, 0);
                context.OMSetRenderTargets(None, None);
                context.PSSetShaderResources(0, Some(&[None]));
            }
            match show.as_deref_mut() {
                Some(surface) => surface.show(guard, &targets.rows, width, height)?,
                // SAFETY: the staging texture has the size and format of
                // the rows, as CopyResource requires, and is not mapped
                // (reads unmap before returning); both belong to the
                // guard's device, whose context the guard gives.
                None => unsafe {
                    context.CopyResource(&targets.staging[slot].texture, &targets.rows.texture);
                },
            }
            end(&mut timers, guard, open.take())?;
            Ok(())
        })();
        abandon(&mut timers, guard, open);
        self.timers = timers;
        LayerPipeline::unbind(guard);
        result?;
        if show.is_some() {
            self.sequence = sequence;
            self.stats.submitted += 1;
            self.stats.shown += 1;
            return Ok(PreviewTicket {
                sequence,
                slot: usize::MAX,
                width,
                height,
            });
        }
        Ok(self.queued(guard, slot, sequence))
    }

    /// The ticket of the frame just copied to place `slot` of the ring,
    /// whose copy the GPU is asked to say the end of.
    fn queued(&mut self, guard: &ContextGuard<'_>, slot: usize, sequence: u64) -> PreviewTicket {
        let Some(targets) = self.targets.as_mut() else {
            unreachable!("sized by the callers");
        };
        let done = &targets.staging[slot].done;
        // One that came late for the frame before says nothing of this one.
        done.wait(Duration::ZERO);
        guard.flush_then_set(done);

        self.sequence = sequence;
        let staging = &mut targets.staging[slot];
        if staging.holds.replace(sequence).is_some() {
            self.stats.overwritten += 1;
        }
        targets.next = (slot + 1) % targets.staging.len();
        self.stats.submitted += 1;
        PreviewTicket {
            sequence,
            slot,
            width: targets.width,
            height: targets.height,
        }
    }

    /// Copy the BGRA rows of `ticket` into `out` (replacing its content,
    /// `width * 4` bytes a row, top to bottom). Returns `false`, with
    /// `out` untouched, when `wait` is [`ReadWait::Poll`] and the GPU has
    /// not finished the frame.
    ///
    /// Takes the device's context guard for each try: the calling thread
    /// must not hold it. Fails when the frame was replaced (the ring
    /// wrapped or the size changed) or the GPU does not finish it within
    /// two seconds.
    pub fn read(
        &mut self,
        ticket: PreviewTicket,
        out: &mut Vec<u8>,
        wait: ReadWait,
    ) -> Result<bool, GpuError> {
        let device = Arc::clone(&self.pipeline.device);
        let Some(targets) = self.targets.as_mut() else {
            return Err(GpuError::Invalid("no preview frame was submitted".into()));
        };
        let current = (targets.width, targets.height) == ticket.size()
            && targets
                .staging
                .get(ticket.slot)
                .is_some_and(|staging| staging.holds == Some(ticket.sequence));
        if !current {
            return Err(GpuError::Invalid(format!(
                "preview frame {} was replaced before it was read",
                ticket.sequence
            )));
        }
        let Staging { texture, done, .. } = &targets.staging[ticket.slot];
        let started = Instant::now();
        let mut waited = false;
        let mapped = loop {
            if let Some(mapped) = Mapped::try_map(&device, texture)? {
                break mapped;
            }
            if wait == ReadWait::Poll {
                return Ok(false);
            }
            waited = true;
            let elapsed = started.elapsed();
            if elapsed > READ_TIMEOUT {
                device.removed_reason()?;
                return Err(GpuError::Invalid(format!(
                    "the GPU did not finish a preview frame within {READ_TIMEOUT:?}"
                )));
            }
            self.patience.still_drawing();
            self.patience.sleep(done);
        };
        self.patience.mapped();
        let mapped_at = Instant::now();
        let copied = mapped.copy_rows(ticket.width, ticket.height, out);
        self.stats.row_pitch = mapped.row_pitch;
        self.stats.last_map = mapped_at - started;
        self.stats.last_copy = mapped_at.elapsed();
        drop(mapped);
        copied?;
        // The ring's readback is the preview's one CPU transfer (ADR-0030),
        // counted on the device, apart from a pipeline's, with the time it
        // took (ADR-0128, ADR-0475).
        device
            .transfer_counters()
            .record_shown_readback(out.len() as u64, started.elapsed());
        targets.staging[ticket.slot].holds = None;
        self.stats.read += 1;
        self.stats.waited += u64::from(waited);
        Ok(true)
    }

    /// Make the canvas of the current targets, or let it go, with the
    /// scenes of a transition: one layer alone needs neither.
    fn hold_canvas(&mut self, held: bool) -> Result<(), GpuError> {
        let Some(targets) = self.targets.as_mut() else {
            return Ok(());
        };
        if !held {
            targets.canvas = None;
            targets.transition = None;
        } else if targets.canvas.is_none() {
            targets.canvas = Some(create_target(
                &self.pipeline.device,
                targets.width,
                targets.height,
                DXGI_FORMAT_R32G32B32A32_FLOAT,
            )?);
        }
        Ok(())
    }

    /// Whether a canvas is held: not while one layer alone is drawn.
    #[must_use]
    pub fn holds_canvas(&self) -> bool {
        self.targets
            .as_ref()
            .is_some_and(|targets| targets.canvas.is_some())
    }

    /// Size the BGRA target and the ring to `width` × `height`, unless
    /// they already are.
    fn ensure_targets(&mut self, width: u32, height: u32) -> Result<(), GpuError> {
        if self.size() == Some((width, height)) {
            return Ok(());
        }
        // Release the old size first: a large preview's canvas is big.
        self.targets = None;
        let device = &self.pipeline.device;
        let rows = Arc::new(create_target(
            device,
            width,
            height,
            DXGI_FORMAT_R8G8B8A8_UINT,
        )?);
        self.targets = Some(Targets {
            width,
            height,
            canvas: None,
            rows,
            transition: None,
            staging: Vec::new(),
            next: 0,
        });
        self.stats.allocations += 1;
        Ok(())
    }
}

/// What the composite pass of a frame draws into the canvas.
#[derive(Clone, Copy)]
enum Composite<'a> {
    /// One Normal layer over a background, drawn with no canvas.
    Layer {
        background: [u8; 3],
        layer: &'a PreparedLayer,
    },
    /// One scene: a background and its layers.
    Scene {
        background: [u8; 3],
        layers: &'a [PreparedLayer],
    },
    /// Two scenes, each a background and its layers, mixed.
    Transition {
        from: ([u8; 3], &'a [PreparedLayer]),
        to: ([u8; 3], &'a [PreparedLayer]),
        mix: MixConstants,
    },
}

/// [`GpuError::Invalid`] unless `width` × `height` is a preview size.
fn check_size(width: u32, height: u32) -> Result<(), GpuError> {
    if width == 0 || height == 0 || width > MAX_PREVIEW_SIDE || height > MAX_PREVIEW_SIDE {
        return Err(GpuError::Invalid(format!(
            "a {width}x{height} preview; sides must be 1 to {MAX_PREVIEW_SIDE}"
        )));
    }
    Ok(())
}

/// A staging texture mapped for reading; unmapped on drop, under a fresh
/// context guard. Holding it does not hold the guard: the rows are copied
/// while other threads use the context.
pub(super) struct Mapped<'a> {
    device: &'a D3d11Device,
    texture: &'a ID3D11Texture2D,
    pub(super) data: *const u8,
    pub(super) row_pitch: usize,
}

impl<'a> Mapped<'a> {
    /// Map `texture` if the GPU has finished writing it; `None` while it
    /// has not.
    pub(super) fn try_map(
        device: &'a D3d11Device,
        texture: &'a ID3D11Texture2D,
    ) -> Result<Option<Self>, GpuError> {
        let guard = device.lock_context();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: `texture` is a CPU-readable staging texture of `device`,
        // not mapped (every successful map is unmapped by `Mapped`'s drop
        // before the next one); DO_NOT_WAIT is allowed with MAP_READ; the
        // out-parameter points to a local. The guard gives this thread the
        // context.
        let result = unsafe {
            guard.context().Map(
                texture,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0.cast_unsigned(),
                Some(&raw mut mapped),
            )
        };
        match result {
            Ok(()) => Ok(Some(Self {
                device,
                texture,
                data: mapped.pData.cast::<u8>().cast_const(),
                row_pitch: mapped.RowPitch as usize,
            })),
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => Ok(None),
            Err(error) => Err(device.error("Map(preview staging)", &error)),
        }
    }

    /// Append the `width × height` BGRA rows to a cleared `out`.
    fn copy_rows(&self, width: u32, height: u32, out: &mut Vec<u8>) -> Result<(), GpuError> {
        let row = width as usize * 4;
        if self.data.is_null() || self.row_pitch < row {
            return Err(GpuError::Invalid(format!(
                "a mapped preview row holds {} bytes, fewer than {row}",
                self.row_pitch
            )));
        }
        out.clear();
        out.reserve_exact(row * height as usize);
        for y in 0..height as usize {
            // SAFETY: a mapped staging texture of `height` rows exposes
            // `row_pitch` bytes for each at `data`, valid until the Unmap
            // in `drop`, and `row` is at most `row_pitch` (checked above).
            // Nothing else writes the texture while it is mapped.
            let source =
                unsafe { std::slice::from_raw_parts(self.data.add(y * self.row_pitch), row) };
            out.extend_from_slice(source);
        }
        Ok(())
    }
}

impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        let guard = self.device.lock_context();
        // SAFETY: balances the successful Map of `try_map`, on the same
        // texture; the guard gives this thread the context.
        unsafe { guard.context().Unmap(self.texture, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets_measure_their_rows() {
        let ticket = PreviewTicket {
            sequence: 1,
            slot: 0,
            width: 3,
            height: 2,
        };
        assert_eq!(ticket.size(), (3, 2));
        assert_eq!(ticket.len(), 24);
        assert!(!ticket.is_empty());
    }
}
