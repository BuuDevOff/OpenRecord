# ADR-0284: Mirrored items drawn as mirrored layers

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7 (GPU compositor: transforms); ADR-0017
  (GPU and CPU parity), ADR-0026 (the scene model), ADR-0028 (from the
  render list to the compositor's layers), ADR-0030 (the program preview
  on Direct3D 11).
- **Code:** `crates/application/src/ports/compositor.rs` (`Layer::mirrored`),
  `crates/application/src/services/scene_sources/layers.rs`,
  `crates/compositor/src/scene.rs` (`layer_geometry`),
  `crates/compositor/src/cpu_scene.rs`, `crates/compositor/src/preview.rs`,
  `crates/gpu/src/d3d11/shaders/layer.hlsl`; tests in `layers.rs`,
  `cpu_scene.rs`, `crates/compositor/tests/d3d11_mirror.rs` and
  `crates/compositor/tests/d3d11_clip_skew.rs` (WARP).
- **Supersedes / superseded by:** none.

## Context

The scene model lets the user flip an item: a negative scale mirrors the
content inside its own box (`crates/domain/src/scene/transform.rs`). The
render list hands each item to the compositor as an affine map, and the
compositor's layer is a rectangle, a rotation about its center and a
crop. ADR-0028 drew a map only when it was a rotation times a positive
scale on each axis; a map that mirrored one axis was skipped with "Skewed
or mirrored items are not drawn yet." So an item flipped left to right,
the usual way to show a webcam as a mirror, vanished from the preview,
Record, Go Live and the virtual camera. A map mirrored on both axes was
already drawn, as a half turn.

## Decision

- **One flag on the layer.** `Layer` gains `mirrored: bool`: the cropped
  source is drawn mirrored left to right inside the rectangle, before the
  rotation. A mirror top to bottom is the same flag with a half turn, so
  one flag draws every mirrored similarity. `Layer::new` leaves it off;
  every existing layer is drawn as before.
- **From the map.** A map whose linear part has a negative determinant
  mirrors one axis. Its first column negated gives a map that keeps
  orientation; that map's rotation and scales make the layer, with
  `mirrored` set. A skew, or a map that squashes the content flat, is
  still skipped ("Skewed items are not drawn yet.").
- **In the samplers, not in new shaders.** Every renderer (the CPU and
  Direct3D 11 scene compositors, the CPU and Direct3D 11 previews) reads
  the source at `crop_origin + local * to_source` from the one layer
  geometry. A mirrored layer starts at the crop's right edge with a
  negative horizontal `to_source`. The bilinear samplers need nothing
  else. The area filter orders the two edges of a pixel's footprint
  before clamping them to the crop, on the CPU and in `layer.hlsl`; for a
  layer that is not mirrored the result is the same as before, bit for
  bit. The filter is chosen from the unsigned scale, so a mirrored layer
  scaled down is averaged as a plain one is.

## Consequences

- Flipped items are drawn everywhere a scene is composed, with no new
  shader, constant or pass.
- `Layer` has one more public field: a struct literal elsewhere must name
  it; every one in the workspace uses `..Layer::new(..)`.
- Tests: the map and the drawn layer agree on every corner of the content
  for a left-right flip, a top-bottom flip and a flip with a scale and a
  quarter turn; the CPU compositor reads a mirrored crop right to left
  and averages a mirrored layer scaled down as the mirror of the plain
  one; on WARP, the Direct3D 11 compositor matches the CPU within one
  code through both samplers and a mirrored layer is the plain layer read
  right to left.
- Not verified: the hardware GPU (the GPU rule of these rounds keeps the
  tests on WARP), and a look at a flipped item in the running app.
- Skewed items and items cut by a nested scene's edges were still skipped;
  the amendment below draws them.

## Amendment, 2026-12-22: leaning and cut items

Two kinds of item still vanished. An item turned inside a group stretched
one way leans, and an item crossing the edge of a nested scene that is
smaller than the canvas is cut by it.

- **`Layer::skew`.** Any map that does not flatten the content is a mirror
  or none, a scale on each axis, a lean and a rotation: the first column of
  the map gives the rotation and the width, the second, seen from there,
  the height and the lean. One number is added to the layer, and one line
  to the shader and its CPU counterpart. A leaning layer is sampled
  bilinear, as a turned one is.
- **`Layer::clip`.** The nested scenes a layer is in become lines on the
  canvas: a pixel is drawn when its center is on the kept side of each.
  That takes any nesting, turned or mirrored scenes included, with no
  intermediate texture. Only the edges that really cross the item are
  passed on, so most layers have none and cost nothing more; an item
  wholly outside is left out. A layer takes eight lines, the four sides of
  two scenes turned differently; an item cut by more is still reported as
  not drawn.
- The CPU compositor, the CPU preview and `layer.hlsl` decide what a layer
  covers from the same `f32` numbers in the same order. On WARP the two
  sides match within one code, edges included
  (`crates/compositor/tests/d3d11_clip_skew.rs`).
- Edges are hard, as every layer's are: no pixel is drawn in part.
