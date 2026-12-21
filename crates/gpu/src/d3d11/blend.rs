//! Blend modes of scene layers (ADR-0103): the fixed-function blend state
//! of each mode on the `R32G32B32A32_FLOAT` scene canvas.
//!
//! The canvas holds premultiplied R'G'B' in 0..255 and an alpha of 1. A
//! layer pixel `s` (premultiplied, times the layer opacity) leaves
//! layer.hlsl as `o` and is blended with the canvas `d`:
//!
//! | Mode     | `o`                      | color                          | alpha                 |
//! |----------|--------------------------|--------------------------------|-----------------------|
//! | Normal   | `s`                      | `o + d · (1 − o.a)`            | `o.a + d.a · (1 − o.a)` |
//! | Additive | `s`                      | `o + d`                        | `o.a + d.a · (1 − o.a)` |
//! | Multiply | `(s.rgb · k, s.a)`       | `o · d + d · (1 − o.a)`        | `o.a + d.a · (1 − o.a)` |
//! | Screen   | `(s.rgb · k, 255)`       | `o · o.a + d · (1 − o.rgb)`    | `d.a`                 |
//!
//! where `k` is [`ALPHA_SCALE`](super::ALPHA_SCALE), the `f32` nearest to
//! 1 / 255, which brings the source color to 0..1 so that it can scale the
//! canvas. Screen carries 255 in the alpha output so that the source
//! factor `SRC_ALPHA` scales the color back to 0..255; float render
//! targets do not clamp blend inputs. The CPU reference
//! (`crates/compositor`, `blend.rs`) computes the same products and sums.

use windows::Win32::Graphics::Direct3D11::{
    ID3D11BlendState, D3D11_BLEND, D3D11_BLEND_DESC, D3D11_BLEND_DEST_COLOR,
    D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_INV_SRC_COLOR, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_ZERO, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_RENDER_TARGET_BLEND_DESC,
};

use super::device::D3d11Device;
use crate::GpuError;

/// How a layer is mixed with the canvas under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayerBlend {
    /// Source over: the layer covers the canvas by its alpha.
    #[default]
    Normal,
    /// The layer's premultiplied color added to the canvas (linear dodge).
    /// Sums above 255 are kept on the float canvas and clamped when it is
    /// quantized.
    Additive,
    /// The canvas multiplied by the layer's color, mixed by its alpha:
    /// white leaves the canvas as it is, black makes it black.
    Multiply,
    /// The inverse of multiplying the inverses: black leaves the canvas as
    /// it is, white makes it white.
    Screen,
}

impl LayerBlend {
    /// Every mode, in the order of their shader numbers.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Additive, Self::Multiply, Self::Screen];

    /// The number layer.hlsl reads in `g_blend`.
    #[must_use]
    pub(super) const fn shader_value(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Additive => 1,
            Self::Multiply => 2,
            Self::Screen => 3,
        }
    }
}

/// The blend state of every [`LayerBlend`], created once per pipeline.
pub(super) struct BlendStates {
    states: [ID3D11BlendState; 4],
}

impl BlendStates {
    /// The states of every mode on `device`.
    pub(super) fn new(device: &D3d11Device) -> Result<Self, GpuError> {
        let premultiplied_alpha = (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA);
        Ok(Self {
            states: [
                create(
                    device,
                    (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA),
                    premultiplied_alpha,
                )?,
                create(
                    device,
                    (D3D11_BLEND_ONE, D3D11_BLEND_ONE),
                    premultiplied_alpha,
                )?,
                create(
                    device,
                    (D3D11_BLEND_DEST_COLOR, D3D11_BLEND_INV_SRC_ALPHA),
                    premultiplied_alpha,
                )?,
                create(
                    device,
                    (D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_INV_SRC_COLOR),
                    (D3D11_BLEND_ZERO, D3D11_BLEND_ONE),
                )?,
            ],
        })
    }

    /// The state of `mode`.
    pub(super) fn get(&self, mode: LayerBlend) -> &ID3D11BlendState {
        &self.states[mode.shader_value() as usize]
    }
}

/// A blend state adding `source · color.0` to `destination · color.1`,
/// and likewise for alpha with `alpha`.
fn create(
    device: &D3d11Device,
    color: (D3D11_BLEND, D3D11_BLEND),
    alpha: (D3D11_BLEND, D3D11_BLEND),
) -> Result<ID3D11BlendState, GpuError> {
    let target = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: color.0,
        DestBlend: color.1,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: alpha.0,
        DestBlendAlpha: alpha.1,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        // The write mask is a byte; ALL is 0x0F.
        RenderTargetWriteMask: u8::try_from(D3D11_COLOR_WRITE_ENABLE_ALL.0).unwrap_or(0x0F),
    };
    let desc = D3D11_BLEND_DESC {
        AlphaToCoverageEnable: false.into(),
        IndependentBlendEnable: false.into(),
        RenderTarget: [target; 8],
    };
    let mut state = None;
    // SAFETY: `desc` is valid and outlives the call; the out-parameter
    // points to a local.
    unsafe {
        device
            .device()
            .CreateBlendState(&raw const desc, Some(&raw mut state))
    }
    .map_err(|e| device.error("CreateBlendState", &e))?;
    state.ok_or_else(|| GpuError::Invalid("CreateBlendState returned no object".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_values_follow_the_order_of_all() {
        for (index, mode) in LayerBlend::ALL.into_iter().enumerate() {
            assert_eq!(mode.shader_value() as usize, index);
        }
        assert_eq!(LayerBlend::default(), LayerBlend::Normal);
    }

    #[test]
    fn the_layer_shader_names_the_same_values() {
        let shader = include_str!("shaders/layer.hlsl");
        for (name, mode) in [
            ("BLEND_MULTIPLY", LayerBlend::Multiply),
            ("BLEND_SCREEN", LayerBlend::Screen),
        ] {
            let line = format!("static const uint {name} = {};", mode.shader_value());
            assert!(shader.contains(&line), "layer.hlsl lacks `{line}`");
        }
    }
}
