# ADR-0446: A blurred background behind a source

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0103 (the scene compositor), ADR-0127 (filters of a layer),
  ADR-0198 (kept filtered copies), ADR-0293 (the scale filter of an item),
  ADR-0419 (the items of the Mobile canvas).
- **Code:** `blurred_background` of `SceneItem`, `Walker::source` in
  `crates/domain/src/scene/render.rs`, `backdrop` in
  `crates/application/src/services/scene_sources/layers.rs`,
  `crates/compositor/src/filters/backdrop.rs`,
  `crates/gpu/src/d3d11/shaders/filter_backdrop.hlsl`.
- **Tests:** `a_blurred_background_matches_the_cpu_reference_exactly`,
  `a_blurred_background_just_covers_the_canvas_in_the_items_proportions`,
  `a_blurred_background_comes_just_before_its_item_unless_nothing_of_it_shows`,
  `the_background_round_trips_and_a_version_18_file_has_none`.

## Context

A wide game on the Mobile canvas leaves black above and below it, and a tall video
on the PC canvas leaves black at its sides. Hiding that took a second copy of the
source, enlarged by hand, and there was no blur.

## Decision

1. Each item that shows a source has a **Blurred background**, off at first, in its
   menu. Items are per canvas, so a source can have it on Mobile only. A group or a
   nested scene has none: its items have their own.
2. The background is the item's own picture, after its crop and filters, enlarged
   in its proportions until it covers the canvas (or the nested scene it is in),
   centred, blurred, and drawn just under the item. It is mirrored as the item is,
   and turned by the nearest quarter turn.
3. It is one more layer of the render list, so recordings, streams, clips, the
   virtual camera, transitions and previews all draw it. The list leaves it out when
   the item already covers the canvas.
4. The blur is a filter of that layer that makes a picture of 96 pixels on its
   longer side: the mean of 64 texels for each pixel, then a Gaussian of 2 pixels
   along the rows and the columns. Bilinear sampling enlarges it. All in integers:
   the graphics card and the processor give the same bytes.
5. Scene files go to version 19, with `blurred_background` on every item. Older
   files get `false`.

## Consequences

- Without the option, nothing is computed or allocated. With it, two small textures
  for each size of picture, three small passes for each new picture, and one more
  layer over the canvas. A still picture is blurred once.
- The strength of the blur is fixed, about 2 % of the enlarged picture.
- A build before this one refuses a scene file of version 19 and leaves it as it is.
- With wgpu, sources are filtered on the processor, this one included.
