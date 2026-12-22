# ADR-0103: Layer blend modes in the compositor

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7 (GPU compositor: transforms, crop, scale,
  rotation, opacity, blend); ADR-0017 (the layer compositor, its CPU
  reference and the parity tolerance); ADR-0030 (the Direct3D 11 preview,
  which draws layers with the same pipeline).
- **Code:** `crates/compositor/src/blend.rs` (`LayerBlend`, the CPU
  reference of each mode), `crates/compositor/src/cpu_scene.rs`
  (`CpuSceneCompositor::compose_blended`),
  `crates/compositor/src/d3d11.rs` (`D3d11Compositor::compose_blended`),
  `crates/gpu/src/d3d11/blend.rs` (the blend state of each mode),
  `crates/gpu/src/d3d11/shaders/layer.hlsl`,
  `crates/compositor/tests/d3d11_blend.rs`.
- **Supersedes / superseded by:** none.

## Context

The layer compositor already draws transform, crop, scale, free and
quarter-turn rotation and opacity on the CPU reference and on Direct3D
11, with one blend: Normal (source over). Overlays, light leaks and
shadow layers need the usual additional modes: Additive, Multiply and
Screen. The scene canvas is an `R32G32B32A32_FLOAT` target holding
premultiplied R'G'B' in 0..255 and an alpha of 1, and the GPU result must
stay within the ADR-0017 tolerance of the CPU reference.

The port's `BlendMode` (`crates/application/src/ports/compositor.rs`)
has only `Normal`, and that file is not open to this change.

## Decision

1. **The modes.** With `s` a layer pixel (premultiplied, times the layer
   opacity), `cs = s.rgb / s.a` its straight color and `d` the canvas
   under it, in 0..255:
   - Normal: `s + d · (1 − s.a)`.
   - Additive (linear dodge): `s + d`.
   - Multiply: `s.a · (cs · d / 255) + (1 − s.a) · d`.
   - Screen: `s.a · (cs + d − cs · d / 255) + (1 − s.a) · d`, that is
     `s + d · (1 − s / 255)`.

   The canvas alpha stays 1 in every mode. Sums above 255 (Additive) stay
   on the float canvas, so a later Multiply or Screen layer reads them,
   and are clamped once, when the canvas is quantized to 8 bits; the CPU
   reference does the same.
2. **On the GPU, fixed-function blending.** The layer shader does not
   read the canvas. It returns `s` for Normal and Additive, `(s.rgb · k,
   s.a)` for Multiply and `(s.rgb · k, 255)` for Screen, where `k` is the
   `f32` nearest to 1 / 255 (the existing `ALPHA_SCALE`). The blend
   states are:

   | Mode     | color (src, dest)         | alpha (src, dest)    |
   |----------|---------------------------|----------------------|
   | Normal   | `ONE, INV_SRC_ALPHA`      | `ONE, INV_SRC_ALPHA` |
   | Additive | `ONE, ONE`                | `ONE, INV_SRC_ALPHA` |
   | Multiply | `DEST_COLOR, INV_SRC_ALPHA` | `ONE, INV_SRC_ALPHA` |
   | Screen   | `SRC_ALPHA, INV_SRC_COLOR` | `ZERO, ONE`         |

   Screen carries 255 in its alpha output so that the `SRC_ALPHA` source
   factor brings the color back to 0..255: float render targets do not
   clamp blend inputs. This keeps one draw per layer, no canvas copy and
   no read of the render target. The pipeline switches the blend state
   only when the mode changes from one layer to the next.
3. **The CPU reference** (`blend.rs`) computes the same products and
   sums in the same order in `f32`, so the parity tolerance of ADR-0017
   (design D9) applies unchanged.
4. **How a caller gives the modes.** Until the port's `BlendMode` has the
   other modes, `CpuSceneCompositor::compose_blended` and
   `D3d11Compositor::compose_blended` take one `LayerBlend` per layer of
   the scene, by index, or none (each layer keeps its own mode). A count
   that is neither is refused. `compose` and transitions are unchanged.
   The layer's geometry (`LayerGeometry::blend`) carries the mode to both
   compositors and to the preview's draw parameters, which draw Normal
   until the preview is given modes.

## Proposal to the owner (port change, not made)

Add `Additive`, `Multiply` and `Screen` to
`ports::compositor::BlendMode`, then let `LayerBlend::from(BlendMode)` map
them and remove the `compose_blended` override. Adding variants breaks
exhaustive matches only in `crates/compositor/src/blend.rs`; the program
preview's layer builder constructs `BlendMode::Normal` only.

## Consequences

- Both compositors draw the four modes; on WARP the GPU result is within
  the ADR-0017 tolerance at 256×144, 1280×720 and 360×640, with crop,
  a free angle, the three quarter turns, upscaling, downscaling, opacity
  and an off-canvas layer in the same scene (`d3d11_blend`).
- Not verified: hardware adapters (the tests run on WARP only), the
  preview renderer with modes other than Normal, and the domain scene
  model, which has no blend field yet and no UI to choose a mode.
- Additive results above 255 are kept until quantization; a mode that
  clamps after each layer would need a canvas copy and is not done.

## Alternatives considered

- **Shader blending with a copy of the canvas** (read `d` as a texture):
  any formula, at the cost of a copy per layer or ping-pong targets.
  Fixed-function states cover these four modes exactly.
- **Dual-source blending for Screen** (`INV_SRC1_COLOR`): equivalent, but
  a second shader output for one mode; the alpha-carries-255 form needs
  none.
- **Clamping Additive per layer:** not possible with fixed-function
  blending on a float target without a copy; clamping once matches what
  a float compositing pipeline does.
