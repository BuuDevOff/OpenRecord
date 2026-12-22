# ADR-0163: What the program preview draws: effects, text and the Program's stinger

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7 (blend and filtering in the previews), 5.7a
  (the program preview reading the tracks) and 5.7b (the stinger);
  ADR-0028 (the program preview), ADR-0030 (its Direct3D 11 renderer),
  ADR-0078 (studio mode), ADR-0127 (blend modes and source filters in
  scenes), ADR-0139 (text sources), ADR-0141 (stinger transitions).
- **Code:** `crates/application/src/services/program_preview.rs`,
  `program_preview/effects.rs`, `program_preview/masks.rs`,
  `program_preview/program.rs`,
  `crates/application/src/ports/compositor.rs` (`SceneFilterer`,
  `StingerOverlay`, `StingerMoment`),
  `crates/compositor/src/preview_effects.rs` (`CpuSceneFilterer`, the
  `StingerOverlay` of `Stinger`); tests in `program_preview/effects.rs`,
  `program_preview/tests/{effects,text,program}.rs`,
  `crates/compositor/tests/preview_effects.rs` and
  `crates/compositor/tests/d3d11_preview_effects.rs`.
- **Supersedes / superseded by:** none. Carries out what ADR-0127, ADR-0139
  and ADR-0141 left to the program preview.
- **Amended by:** ADR-0195 (decision 5: with a transition renderer, a
  fade or a wipe is drawn mixed instead of as a cut); ADR-0198 (the
  filters' cost measured and cut, and `CpuSceneFilterer` keeps its
  copies between frames).

## Context

The program preview drew every layer as plain source over: it called
`render_list`, not `render_list_with_effects`, so a scene item's blend mode
and filters never reached it; it built its inputs without a text
rasterizer, so text read "Text is not drawn yet."; and it drew the active
scene only, never a canvas's Program or a transition. Three constraints
shape how it can draw them:

- The preview renderer port (`PreviewRenderer::render`) is frozen and takes
  a scene only. A defaulted method beside it would be dropped silently by
  the timed, throttled and recovering wrappers that sit between the
  service and the renderer.
- `openrecord-application` does not depend on the compositor crate, where
  the filters and the stinger's timing live.
- The app builds the preview with `PreviewPorts` and `PreviewConfig` struct
  literals in `main.rs`, which this change may not touch.

## Decision

1. **Blend modes.** The preview lays the scene out with
   `render_list_with_effects`. Each render layer is placed on its own, so a
   port layer takes the mode and chain of the render layer it was made
   from in the same step it is pushed; a layer skipped (no frame yet,
   skewed, clipped) never shifts another's effects. The renderers already
   draw a layer's mode (ADR-0127).
2. **Filters.** A new port, `SceneFilterer::filter_scene`, turns a scene,
   one chain per layer and the sources into a scene pointed at filtered
   copies and the sources with those copies after them, exactly what
   `filters::filter_scene` does. The preview calls it before the frozen
   `render`, so every renderer and wrapper draws the result unchanged. A
   scene with no chain is not passed to it. A filterer that fails leaves
   the scene drawn unfiltered with the problem "The filters could not be
   drawn."; a preview without a filterer draws unfiltered.
   `CpuSceneFilterer` is the adapter. The preview's sources are CPU frames,
   so filtering on the CPU serves the Direct3D 11 renderer too.
3. **Image masks.** The preview loads each mask image a shown scene's
   filters name, once, on a helper thread, with the still image loader
   image sources use, and wakes when it is ready; the loaded images are
   appended to the sources before filtering and each mask names its own.
   Until an image is ready, and when it cannot be read, the layer is drawn
   unmasked, as ADR-0127 does for a missing mask file. Images no longer
   named are forgotten; an unreadable one is tried again only once its
   filter has left the scene. A preview without a filterer loads none.
   Paths are never logged.
4. **Text.** `with_text` hands the rasterizer to the preview's inputs
   (ADR-0139).
5. **The Program and its stinger.** `with_program(studio, canvas, clock)`
   makes the preview show the Program of `canvas` through a
   `ProgramTrack`, timed on the clock the outputs use, instead of the
   active scene; `set_stinger` gives it the stinger of that canvas. A
   second port, `StingerOverlay::moment`, says which stinger frame shows
   over which scene at a media time; `Stinger` implements it with its
   exact integer timing, so the preview never derives it again. The
   preview draws the scene of that moment and the frame as one more layer
   over the whole canvas, after filtering, as the outputs do. While a
   stinger plays every tick draws, and the frame after it ends is drawn
   again without it. A fade or a wipe mixes two canvases, which a
   one-scene renderer cannot: the preview shows the incoming Program at
   once, as a cut, as it does for a stinger with no frames given.
6. **Set up by builders.** `with_text`, `with_filters` and `with_program`
   take the preview by value and stop it first; nothing is added to
   `PreviewPorts` or `PreviewConfig`.

## Consequences

- With the builders called by the app, the stage shows blend modes,
  colour correction, chroma key and text as recordings draw them, and a
  Program view can show a stinger.
- Filtering costs one CPU pass per filtered layer for every frame drawn,
  at the source's size, not the preview's: a filtered live display of
  2560 x 1440 is filtered whole on every frame. Not measured.
- The preview holds a colour source as a 2 x 2 frame, so a mask on a
  colour item is applied at that resolution: only its coarsest shape
  shows, and the item's crop is not applied to the masked copy. Images
  and captures are masked at their own size.
- A Program view follows the `StudioService` it is given; the app keeps
  one per studio bar today, so until one service is shared the app has
  nothing to hand it.

## Verification

- `cargo test -p openrecord-application --lib program_preview`: the join
  of effects with a skipped layer before the filtered one; no chain for a
  plain scene or one with only a mask; modes and chains reaching a fake
  renderer and filterer through the service; a failing filterer; a mask
  image loaded once and named by its mask, and an unreadable one leaving
  the layer unmasked; text
  drawn once and again when edited; a stinger over the outgoing then the
  incoming Program, the overlay over the whole canvas, the frame after it
  drawn without it; a fade and a stinger without frames as cuts; the
  Program, not the active scene, in studio mode.
- `cargo test -p openrecord-compositor --test preview_effects`: the real
  service with `CpuPreviewRenderer` and `CpuSceneFilterer` draws a
  Multiply layer at 200 x 128 / 255, a chroma key taking a layer out and
  an image mask loaded from its path hiding the left half of a layer;
  with a real `Stinger`, white over the left half with the outgoing
  colour on the right before the cut point, the incoming one after it,
  and the incoming one alone once played.
- `cargo test -p openrecord-compositor --test d3d11_preview_effects`
  (WARP only; tolerance stated before measuring: |Δ| ≤ 1 on every
  sample, as `d3d11_preview_parity` for uniform and enlarged layers): the
  same service on `D3d11PreviewRenderer` against `CpuPreviewRenderer`,
  with a Screen layer under a colour correction, a chroma-keyed layer,
  and a stretched half-transparent stinger frame over the outgoing
  Program. Measured 2026-12-22: max |Δ| 0 for both.
- Not verified: a hardware GPU, the cost of filtering live captures,
  anything on screen.
