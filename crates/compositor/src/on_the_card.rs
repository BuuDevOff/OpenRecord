//! What the previews need besides their renderer when what they draw stays on
//! the graphics card, captures on Windows (ADR-0355) and the effects of
//! plugins everywhere (ADR-0455): filters that read textures
//! ([`SharedDeviceFilterer`]) and a CPU renderer for the frames the card
//! cannot draw ([`ReadBackPreviewRenderer`]). Both work on the device the
//! process shares ([`Device::shared`]), where the captures and the
//! preview renderer are.

use std::fmt;
#[cfg(windows)]
use std::sync::Arc;
use std::sync::{Mutex, PoisonError};

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, LayerFilter, PreviewTransition, PreviewTransitionRenderer,
    Scene, SceneFilterer,
};
use openrecord_application::ports::program::PreviewRenderer;
#[cfg(windows)]
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device as Device};
#[cfg(not(windows))]
use openrecord_gpu::portable::{AdapterPreference, WgpuDevice as Device};
use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};
use tracing::debug;

#[cfg(windows)]
use crate::d3d11::gpu_source;
use crate::engine_params::gpu_error;
use crate::filters::has_effect;
#[cfg(not(windows))]
use crate::wgpu_effects::on_the_cpu as read;
#[cfg(windows)]
use crate::D3d11Compositor as CardCompositor;
#[cfg(not(windows))]
use crate::WgpuCompositor as CardCompositor;
use crate::{CpuPreviewRenderer, CpuSceneFilterer};

/// The canvas of the compositor the filters run in. It composes nothing.
const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

/// Passes the previews' layers through their filters: on the shared device
/// when a source is one of its textures or a layer has an effect of a plugin
/// (ADR-0455), on the CPU otherwise, as a scene without a capture has it. The CPU's copies are kept from one frame
/// to the next either way (ADR-0198).
pub struct SharedDeviceFilterer {
    preference: AdapterPreference,
    cpu: CpuSceneFilterer,
    /// Made for the first scene that needs it, and again on a new device.
    gpu: Mutex<Option<CardCompositor>>,
}

impl fmt::Debug for SharedDeviceFilterer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedDeviceFilterer")
            .field("preference", &self.preference)
            .finish_non_exhaustive()
    }
}

impl SharedDeviceFilterer {
    /// Filters on the device shared on the adapter `preference` picks.
    #[must_use]
    pub fn new(preference: AdapterPreference) -> Self {
        Self {
            preference,
            cpu: CpuSceneFilterer::new(),
            gpu: Mutex::new(None),
        }
    }
}

impl SharedDeviceFilterer {
    /// Whether the compositor of the card is held, with its textures.
    #[must_use]
    pub fn holds_the_card(&self) -> bool {
        let gpu = self.gpu.lock().unwrap_or_else(PoisonError::into_inner);
        gpu.is_some()
    }
}

impl SceneFilterer for SharedDeviceFilterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let effects = filters.iter().any(|chain| has_effect(chain));
        if !effects && !sources.iter().any(on_the_card) {
            // Nothing of this scene needs the card: what an effect or a
            // capture that is gone left there is given back now, since a
            // still scene is not drawn a second time.
            self.rest();
            return self.cpu.filter_scene(scene, filters, sources);
        }
        let card = sources.iter().any(on_the_card);
        let device = match Device::shared(self.preference) {
            Ok(device) => device,
            // Only the effects needed it: the layers are drawn without them.
            Err(error) if !card => {
                debug!(%error, "no graphics card for the effects of plugins");
                return self.cpu.filter_scene(scene, filters, sources);
            }
            Err(error) => return Err(gpu_error(error)),
        };
        let mut gpu = self.gpu.lock().unwrap_or_else(PoisonError::into_inner);
        if gpu
            .as_ref()
            .is_some_and(|made| made.device().id() != device.id())
        {
            *gpu = None;
        }
        match &mut *gpu {
            Some(made) => made,
            empty => empty.insert(CardCompositor::new(device, CANVAS)?),
        }
        .filter_scene(scene, filters, sources)
    }

    fn rest(&self) {
        *self.gpu.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// The CPU renderer, for scenes whose captures are textures of the shared
/// device: each is copied to the CPU first. A capture that cannot be read,
/// as after its device was lost, is left out until it opens again; the rest
/// of the scene is drawn.
#[derive(Debug, Clone, Copy)]
pub struct ReadBackPreviewRenderer {
    preference: AdapterPreference,
}

impl ReadBackPreviewRenderer {
    /// Read textures of the device shared on the adapter `preference`
    /// picks.
    #[must_use]
    pub const fn new(preference: AdapterPreference) -> Self {
        Self { preference }
    }

    /// `sources` on the CPU, one for one; `None` for one that cannot be
    /// read.
    fn on_the_cpu(self, sources: &[VideoFrame]) -> Vec<Option<VideoFrame>> {
        // Only the textures of a device that still lives can be read. This
        // draws every picture while there is none: it must not make one.
        let device = sources
            .iter()
            .any(on_the_card)
            .then(|| Device::shared_now(self.preference))
            .flatten();
        sources
            .iter()
            .map(|source| match (source, &device) {
                (VideoFrame::Cpu { .. }, _) => Some(source.clone()),
                (VideoFrame::Gpu { .. }, Some(device)) => read(device, source)
                    .inspect_err(|error| debug!(%error, "a capture is left out of the preview"))
                    .ok(),
                (VideoFrame::Gpu { .. }, None) => None,
            })
            .collect()
    }
}

impl PreviewRenderer for ReadBackPreviewRenderer {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let (frames, places) = packed(self.on_the_cpu(sources));
        CpuPreviewRenderer::new().render(&readable(scene, &places), &frames, width, height)
    }
}

impl PreviewTransitionRenderer for ReadBackPreviewRenderer {
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let (frames, places) = packed(self.on_the_cpu(sources));
        let from = readable(frame.from, &places);
        let to = readable(frame.to, &places);
        let frame = PreviewTransition {
            from: &from,
            to: &to,
            ..*frame
        };
        CpuPreviewRenderer::new().render_transition(&frame, &frames, width, height)
    }
}

fn on_the_card(frame: &VideoFrame) -> bool {
    matches!(frame, VideoFrame::Gpu { .. })
}

/// The frames there are, and where each source went among them. A source
/// index past the end stays one, for the renderer to refuse.
fn packed(sources: Vec<Option<VideoFrame>>) -> (Vec<VideoFrame>, Vec<Option<usize>>) {
    let mut frames = Vec::with_capacity(sources.len());
    let places = sources
        .into_iter()
        .map(|source| {
            source.map(|frame| {
                frames.push(frame);
                frames.len() - 1
            })
        })
        .collect();
    (frames, places)
}

/// `scene` without the layers whose source could not be read.
fn readable(scene: &Scene, places: &[Option<usize>]) -> Scene {
    Scene {
        background: scene.background,
        layers: scene
            .layers
            .iter()
            .filter_map(|layer| {
                let mut layer = *layer;
                layer.source = match places.get(layer.source) {
                    Some(place) => (*place)?,
                    None => usize::MAX,
                };
                Some(layer)
            })
            .collect(),
    }
}

/// `frame`, a texture of `device`, copied to the CPU.
#[cfg(windows)]
fn read(device: &Device, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
    let texture = gpu_source(frame, device)?;
    let image = read_texture(&device.lock_context(), texture.texture()).map_err(gpu_error)?;
    let (VideoFrame::Gpu {
        format,
        width,
        height,
        color_space,
        pts,
        ..
    }
    | VideoFrame::Cpu {
        format,
        width,
        height,
        color_space,
        pts,
        ..
    }) = *frame;
    Ok(VideoFrame::Cpu {
        format,
        width,
        height,
        stride: image.stride,
        data: Arc::from(image.data.into_boxed_slice()),
        color_space,
        pts,
    })
}
