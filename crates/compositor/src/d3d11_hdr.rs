//! P010 conversions on the shared Direct3D 11 device (ADR-0105): the GPU
//! passes of [`crate::hdr`], fed with the constants of the same
//! [`HdrConversion`] the CPU reference computes with.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_gpu::d3d11::{D3d11Device, HdrCurve, P010Engine, P010Params, PooledTexture};
use openrecord_media_core::ColorSpace;

use crate::engine_params::gpu_error;
use crate::hdr::{hlg_system_gamma, Curve, HdrConversion, HdrOptions};

/// P010 to and from 8-bit BGRA or RGBA on the Direct3D 11 device.
#[derive(Debug)]
pub struct D3d11HdrConverter {
    engine: P010Engine,
    options: HdrOptions,
}

impl D3d11HdrConverter {
    /// The conversions on `device` with `options`, compiling their shaders
    /// if needed. Fails when the device cannot sample or render P010.
    pub fn new(device: Arc<D3d11Device>, options: HdrOptions) -> Result<Self, CompositorError> {
        Ok(Self {
            engine: P010Engine::new(device).map_err(gpu_error)?,
            options,
        })
    }

    /// The device the conversions run on.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        self.engine.device()
    }

    /// Decode `source`, a P010 texture holding `space`, into `output`, a
    /// BGRA8 or RGBA8 UNORM render target of its size, as
    /// [`crate::hdr::p010_to_rgb8`] does on the CPU.
    pub fn decode(
        &self,
        source: &PooledTexture,
        space: ColorSpace,
        output: &PooledTexture,
    ) -> Result<(), CompositorError> {
        let conversion = HdrConversion::decode(space, self.options)?;
        let device = self.engine.device();
        let guard = device.lock_context();
        self.engine
            .decode(
                &guard,
                &p010_params(&conversion),
                source.texture(),
                output.texture(),
            )
            .map_err(gpu_error)
    }

    /// Encode `source`, a BGRA8 or RGBA8 UNORM texture holding `input`
    /// (sRGB or BT.709 transfer), into `output`, a P010 render target of
    /// its size, in `target`, as [`crate::hdr::rgb8_to_p010`] does on the
    /// CPU.
    pub fn encode(
        &self,
        source: &PooledTexture,
        input: ColorSpace,
        output: &PooledTexture,
        target: ColorSpace,
    ) -> Result<(), CompositorError> {
        let conversion = HdrConversion::encode(input, target, self.options)?;
        let device = self.engine.device();
        let guard = device.lock_context();
        self.engine
            .encode(
                &guard,
                &p010_params(&conversion),
                source.texture(),
                output.texture(),
            )
            .map_err(gpu_error)
    }
}

/// The GPU constants of `conversion`.
#[allow(clippy::cast_possible_truncation)] // f64 to f32 is the GPU's precision
#[must_use]
pub fn p010_params(conversion: &HdrConversion) -> P010Params {
    let f = |value: f64| value as f32;
    let curve = |curve: Curve| match curve {
        Curve::Bt1886 => HdrCurve::Bt1886,
        Curve::Srgb => HdrCurve::Srgb,
        Curve::Pq => HdrCurve::Pq,
        Curve::Hlg => HdrCurve::Hlg,
    };
    let q = conversion.quantizer;
    let tone = conversion.tone_map;
    P010Params {
        luma: [f(q.luma_offset), f(q.luma_scale)],
        chroma: [f(q.chroma_offset), f(q.chroma_scale)],
        kr_kb: [f(conversion.matrix.kr), f(conversion.matrix.kb)],
        passthrough: conversion.passthrough,
        p010_curve: curve(conversion.p010_curve),
        rgb_curve: curve(conversion.rgb_curve),
        tone_map: (!tone.is_identity())
            .then(|| [f(tone.knee()), f(tone.max_lum()), f(tone.source_peak_pq())]),
        source_peak_nits: f(tone.source_peak_nits()),
        sdr_white_nits: f(conversion.sdr_white_nits),
        hlg_peak_nits: f(conversion.hlg_peak_nits),
        hlg_gamma: f(hlg_system_gamma(conversion.hlg_peak_nits)),
        hlg_luma: conversion.hlg_luma.map(f),
        gamut: conversion.gamut.map(|row| row.map(f)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_carry_the_resolved_conversion() {
        let options = HdrOptions::default();
        let decode = HdrConversion::decode(ColorSpace::BT2020_HDR10, options).unwrap();
        let params = p010_params(&decode);
        assert_eq!(params.luma, [64.0, 876.0]);
        assert_eq!(params.chroma, [512.0, 896.0]);
        assert_eq!(params.p010_curve, HdrCurve::Pq);
        assert!(!params.passthrough);
        let [knee, max_lum, peak_pq] = params.tone_map.expect("1000 nits onto 203");
        assert!(knee < max_lum && max_lum < 1.0);
        assert!((peak_pq - 0.751_827).abs() < 1e-6);
        assert!((params.hlg_gamma - 1.2).abs() < 1e-6);
        assert!((params.gamut[0][0] - 1.6605).abs() < 1e-4);

        let sdr = HdrConversion::decode(ColorSpace::BT709_SDR, options).unwrap();
        let params = p010_params(&sdr);
        assert!(params.passthrough && params.tone_map.is_none());
    }
}
