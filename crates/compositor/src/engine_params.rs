//! What the engines on a graphics card draw, from the geometry and the
//! numbers of the CPU reference: the same for Direct3D 11 as for Vulkan and
//! Metal, so that all of them start from identical values.

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, Scene};
use openrecord_gpu::params::{
    ClipLines, FitPlacement, LayerBlend as GpuBlend, LayerFilter, LayerParams, TransitionMix,
    YuvMatrix, MAX_CLIP_LINES, MAX_TEXELS_PER_PIXEL,
};
use openrecord_gpu::GpuError;
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::blend::{check_blends, LayerBlend};
use crate::cpu::{place, Coefficients};
use crate::cpu_scene::ALPHA_SCALE;
use crate::scene::{layer_geometry, Filter, LayerClip, LayerGeometry};
use crate::transition::MixParams;

const _: () = assert!(ALPHA_SCALE.to_bits() == openrecord_gpu::params::ALPHA_SCALE.to_bits());

/// Sources are BGRA8 or RGBA8, on the CPU or the GPU.
pub(crate) fn check_source_format(frame: &VideoFrame) -> Result<(), CompositorError> {
    match frame.format() {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => Ok(()),
        other => Err(CompositorError::Unsupported(format!(
            "the GPU compositor reads BGRA or RGBA, not {other:?}"
        ))),
    }
}

/// The layers of `scene` that cover a pixel of a canvas of `canvas` pixels,
/// each with the index of its source. `blends` replaces their blend modes,
/// one per layer of the scene, or is empty.
pub(crate) fn visible_layers(
    scene: &Scene,
    blends: &[LayerBlend],
    sources: &[VideoFrame],
    canvas: (u32, u32),
) -> Result<Vec<(usize, LayerGeometry)>, CompositorError> {
    check_blends(blends, scene.layers.len())?;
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
        let mut geometry = layer_geometry(index, layer, source.size(), canvas)?;
        if let Some(mode) = blends.get(index) {
            geometry.blend = *mode;
        }
        if !geometry.is_empty() {
            visible.push((layer.source, geometry));
        }
    }
    Ok(visible)
}

/// Where a source of `width` × `height` pixels, both above zero, fits on
/// `canvas`.
pub(crate) fn fit_placement((width, height): (u32, u32), canvas: &CanvasFormat) -> FitPlacement {
    let to_u32 = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    let fit = place(
        width as usize,
        height as usize,
        canvas.width as usize,
        canvas.height as usize,
    );
    FitPlacement {
        x: to_u32(fit.x),
        y: to_u32(fit.y),
        width: to_u32(fit.width),
        height: to_u32(fit.height),
    }
}

impl From<Coefficients> for YuvMatrix {
    fn from(coefficients: Coefficients) -> Self {
        Self {
            luma: coefficients.y,
            cb: coefficients.cb,
            cr: coefficients.cr,
            luma_offset: coefficients.luma_offset,
        }
    }
}

impl From<MixParams> for TransitionMix {
    fn from(params: MixParams) -> Self {
        match params {
            MixParams::Uniform(weight) => Self::Uniform(weight),
            MixParams::Wipe {
                axis,
                reversed,
                extent,
                front,
                inverse_band,
            } => Self::Wipe {
                axis: u32::from(axis == 1),
                reversed,
                extent,
                front,
                inverse_band,
            },
        }
    }
}

/// How the engine draws a layer of geometry `g`. A layer shrunk so far
/// that the area filter would pass the engine's limit is sampled bilinear:
/// the engine refuses the whole frame otherwise, not that layer alone.
pub(crate) fn layer_params(g: &LayerGeometry) -> LayerParams {
    LayerParams {
        center: g.center,
        rotation: g.rotation,
        half_size: g.half_size,
        size: g.size,
        to_source: g.to_source,
        crop_origin: g.crop_origin,
        crop: g.crop,
        opacity: g.opacity,
        filter: match g.filter {
            Filter::Area if !too_small_for_area(g.to_source) => LayerFilter::Area,
            Filter::Area | Filter::Bilinear => LayerFilter::Bilinear,
            Filter::Nearest => LayerFilter::Nearest,
            Filter::Bicubic => LayerFilter::Bicubic,
        },
        bounds: g.bounds,
        blend: match g.blend {
            LayerBlend::Normal => GpuBlend::Normal,
            LayerBlend::Additive => GpuBlend::Additive,
            LayerBlend::Multiply => GpuBlend::Multiply,
            LayerBlend::Screen => GpuBlend::Screen,
        },
        skew: g.skew,
        clip: clip_lines(g),
    }
}

/// The lines `g` is cut along, as the engine takes them.
fn clip_lines(g: &LayerGeometry) -> ClipLines {
    let mut lines = ClipLines::default();
    for (line, edge) in lines.lines.iter_mut().zip(g.clip.edges()) {
        *line = [edge.normal[0], edge.normal[1], edge.offset];
        lines.count += 1;
    }
    lines
}

// Every edge the port takes has its line.
const _: () = {
    assert!(LayerClip::MAX_EDGES <= MAX_CLIP_LINES);
};

/// Whether the area filter would average more source texels for each pixel
/// of the layer than one GPU thread may, `to_source` texels lying under a
/// pixel along each axis.
fn too_small_for_area(to_source: [f32; 2]) -> bool {
    let taps = |per_pixel: f32| f64::from(per_pixel.abs()).ceil() + 1.0;
    taps(to_source[0]) * taps(to_source[1]) > MAX_TEXELS_PER_PIXEL
}

/// GPU errors as compositor errors: a texture of another device or backend
/// is an invalid frame; everything else, device loss included ("GPU device
/// removed …"), is reported as unsupported, which ends the recording.
pub(crate) fn gpu_error(error: GpuError) -> CompositorError {
    match error {
        GpuError::WrongDevice(message) => CompositorError::InvalidFrame(message),
        other => CompositorError::Unsupported(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_loss_and_foreign_textures_map_to_compositor_errors() {
        let lost = gpu_error(GpuError::DeviceRemoved {
            call: "Draw",
            hresult: openrecord_gpu::DXGI_ERROR_DEVICE_REMOVED,
        });
        assert!(
            matches!(&lost, CompositorError::Unsupported(message) if message.contains("GPU device removed")),
            "{lost:?}"
        );
        assert!(matches!(
            gpu_error(GpuError::WrongDevice("other device".into())),
            CompositorError::InvalidFrame(_)
        ));
        assert!(matches!(
            gpu_error(GpuError::PoolExhausted {
                in_use: 16,
                max: 16
            }),
            CompositorError::Unsupported(_)
        ));
    }
}
