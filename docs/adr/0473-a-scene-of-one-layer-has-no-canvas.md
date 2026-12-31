# ADR-0473: A scene of one layer has no canvas

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0030 (the preview), ADR-0079 (transitions), ADR-0103
  (blend modes), ADR-0441 (what the driver keeps of gone textures).
- **Code:** `ComposeEngine::compose` and `LayerPipeline::bind_direct` in
  `crates/gpu/src/d3d11/compose.rs`; `PreviewEngine::submit` in
  `crates/gpu/src/d3d11/preview.rs`; `shade` and `canvas_rgb` in
  `crates/gpu/src/d3d11/shaders/layer.hlsl`.
- **Tests:** `one_layer_alone_gives_the_bytes_of_the_canvas`,
  `the_preview_of_one_layer_gives_the_rows_of_the_canvas`,
  `a_shrunk_or_mixed_layer_keeps_its_canvas` in
  `crates/compositor/tests/d3d11_one_layer_direct.rs`.

## Context

A scene is drawn on a canvas of 32-bit floats, four per pixel, then
converted: to NV12 for an output, to BGRA rows for a preview. At 1920×1080
the canvas is 31.6 MiB of video memory, held for as long as the output
runs. The most common recording is one display that fills the picture: one
layer, drawn once on the canvas and read back once from it.

## Decision

1. A scene whose layers come down to one Normal layer is converted with no
   canvas. The conversion computes, at each pixel it reads, what the canvas
   would hold: the layer shader's own code for the layer, then the sum of
   the blender, `layer + background × (1 − alpha)`, then the same rounding.
   The bytes are the same.
2. An output does so only for a layer that is not shrunk: the conversion
   reads four pixels of the canvas for one of chroma, and a shrunk layer
   reads many texels for each. A preview does so at any scale: a pixel of its
   rows asks for the layer once, as the canvas did.
3. The canvas is made by the first scene that needs it and let go by the
   first that does not, as the canvases of a transition are. A transition, a
   second layer, or a layer that is added, multiplied or screened draws on
   the canvas as before.

## Consequences

- Recording one 1920×1080 display at 1080p: 31.6 MiB less video memory
  asked for; measured figures are in
  `docs/benchmarks/obs-2026-12-31/README.md`.
- A scene that goes from one layer to two makes its canvas at that frame,
  and one that goes back lets it go: a texture made or freed at a change of
  scene, not at every frame. At 1920×1080 on a GeForce RTX 3090 Ti the frame
  that makes it took 0.11 to 0.51 ms to send, against 0.09 to 0.15 ms with
  the canvas kept (`measure_the_frame_that_makes_the_canvas_again`).
- In ten recordings before and ten after, the encode engine of the card
  read 18.3 % then 19.5 %, with files of the same length, frames and rate.
  The cause was not found.
- The time of the composite pass of such a scene is measured as zero, and
  its cost counted in the conversion.
- A display larger than the picture is shrunk: its recording keeps the
  canvas.

## Alternatives considered

- **A canvas of 16-bit values.** Half the memory for every scene, but about
  0.3 % of the values of unevenly scaled layers change by one step. Refused:
  the picture must not change.
- **The 8-bit path of a fitted source.** It has no blend, no rotation and no
  crop of its own, and rounds a scaled picture differently.
