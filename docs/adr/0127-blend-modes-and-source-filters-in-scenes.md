# ADR-0127: Blend modes and source filters in scenes

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7 (GPU compositor: blend, masks, chroma key,
  color correction and filtering) and 5.4 (source inspector, filters);
  ADR-0026 (the scene model and its file), ADR-0017 (the layer
  compositor, its CPU reference and the parity tolerance), ADR-0103
  (layer blend modes), ADR-0030 (the Direct3D 11 preview).
- **Code:** `crates/domain/src/scene/effects.rs`,
  `crates/domain/src/scene/check.rs`, `crates/domain/src/scene/render.rs`
  (`render_list_with_effects`), `crates/storage/src/scenes/schema.rs`
  (file version 2), `crates/application/src/ports/compositor.rs`
  (`BlendMode`, `LayerFilter`), `crates/compositor/src/filters/layer.rs`,
  `crates/compositor/src/cpu_scene.rs`, `crates/compositor/src/d3d11.rs`,
  `crates/compositor/src/d3d11_filters.rs`,
  `crates/compositor/src/preview.rs`; tests in
  `crates/domain/src/scene/effects/tests.rs`,
  `crates/storage/src/scenes/schema/effects_tests.rs`,
  `crates/compositor/tests/d3d11_scene_filters.rs` and
  `crates/compositor/tests/d3d11_preview_blend.rs`.
- **Supersedes / superseded by:** none. Carries out the port proposal of
  ADR-0103.
- **Amended by:** ADR-0144 (filter switches, undoable effect edits and
  the source inspector).

## Context

The compositors already draw four blend modes (ADR-0103) and the filter
passes exist on the CPU and on Direct3D 11 (colour correction, chroma key,
image mask), but nothing tied them to scenes: the domain scene item had
no blend mode and no filter, the port's `BlendMode` had only `Normal`, and
filters were functions on one image. Several constraints shape how they
are carried:

- `RenderLayer`, `RenderList`, the port's `Layer` and `Scene` are built
  with struct literals by the program preview service, which is not open
  to this change; adding a field to any of them breaks it. `Layer` is
  also `Copy`, so it cannot hold a list.
- The render list is flat: a nested scene or a group is not drawn into an
  intermediate canvas, so it cannot be blended or filtered as one.
- A scene file must keep loading after the change, and a file this build
  writes must not lose what the user set.

## Decision

1. **The scene item** carries `blend: BlendMode` (Normal, Additive,
   Multiply, Screen) and `filters: Vec<SourceFilter>`, at most 16, applied
   in order. A filter is a colour correction (brightness −1..1, contrast
   0..4, saturation 0..4, gamma 0.1..10, hue shift −180..180 degrees), a
   chroma key (key colour, similarity, smoothness and spill 0..1) or an
   image mask (an image path checked like an image source's, alpha or
   luma channel, invert). The ranges are the compositor's, checked by the
   collection with every other invariant, so the compositor never refuses
   the parameters of a valid document. Only an item showing a source has a mode other than
   Normal or a filter; a group or a nested scene that has one is refused
   (`SceneError::InvalidEffect(NotASource)`). `set_item_blend` and
   `set_item_filters` return what they replace, for undo. Error messages
   never repeat a mask path.
2. **The render list** is unchanged; `render_list_with_effects` returns it
   with one `LayerEffects { blend, filters }` per layer, in its order,
   taken from the item that placed the layer.
3. **The file** moves to version 2: every item has `"blend"` and
   `"filters"`, both required. The version 1 to 2 migration gives every
   item, group members included, `"normal"` and `[]`; the repository
   already keeps the original as `scenes.json.v1` before the first save,
   and a version 3 file is refused as newer.
4. **The port** gains, additively, the three other `BlendMode` variants
   (mapped from the scene's mode) and `LayerFilter`: colour correction and
   chroma key with the scene's parameter types, and an image mask whose
   image is one of the sources given to the compositor, by index.
   `LayerFilter::from_scene` maps a scene filter and drops an image mask
   that has no image among the sources, so a missing mask file draws the
   layer unmasked. Filters reach the compositors beside a scene, one chain
   per layer or none, as `compose_blended` already takes modes.
5. **The compositors** (`compose_filtered`, `filter_scene`) give every
   layer with a chain a filtered copy of its source, appended to the
   sources, and point the layer at it. Original sources keep their
   indices, so masks name them; two layers sharing a source may carry
   different chains, and layers with the same source and chain share one
   copy. The rewritten scene is then drawn by the existing code, so blend
   modes, transforms and transitions apply to filtered sources unchanged;
   a transition filters both of its scenes, the second on the first's
   output. On Direct3D 11 a GPU source is filtered on the device by the
   existing passes, its mask a GPU frame of the device or a CPU frame that
   is uploaded; a CPU source is filtered by the CPU reference, so its mask
   must be a CPU frame.
6. **The previews** take the mode from the layer. The CPU preview now
   mixes with the scene compositors' formulas on its 8-bit canvas, which
   clamps past white after each layer where the GPU preview's float
   canvas clamps once. Neither preview draws filters: the preview
   renderer port takes a scene only, and that port is frozen.

## Options considered

### Fields on `RenderLayer` and `Layer`

- Pros: one value per layer, nothing parallel to keep in step.
- Cons: breaks struct literals in code this change may not touch; `Layer`
  is `Copy` and cannot hold a `Vec`.

### Effects for groups and nested scenes

- Pros: what a user may expect from other tools.
- Cons: needs an intermediate canvas per group or nested scene, which the
  flat render list and both compositors avoid. Refusing them keeps every
  stored effect drawable; an isolated group can be added later without
  changing the file of a source item.

### Mask image as a source of the collection

- Pros: masks would reuse source capture and decoding.
- Cons: a reference to keep valid when sources are removed or imported. A
  path, checked like an image source's, has no such invariant.

### Filtering inside the layer shader

- Pros: no filtered copy.
- Cons: one shader variant per chain, and the CPU reference would have to
  follow. A copy per filtered layer reuses passes that already match the
  CPU byte for byte on WARP.

### Amended 2026-12-22: an item's opacity

The compositors always took an opacity per layer, and nothing in a scene
could set it. A colour correction now has one, 0 to 1, where OBS users
look for it. It is not part of the colour pass: the layer is drawn at the
product of the opacities of its colour corrections
(`LayerEffects::opacity`), whatever their place in the chain. The scene
file goes to version 12, and version 11 corrections read as 1.

## Consequences

- Verified: domain round trips through the render list, refusals and
  ranges (`scene::effects::tests`); version 1 files load with Normal and
  no filter, version 2 round-trips bit for bit, malformed effects are
  refused (`schema::effects_tests`); the CPU compositor draws exactly what
  the round 1 filter functions return (`filters::layer::tests`); on WARP
  the Direct3D 11 compositor matches the CPU reference byte for byte at
  256×144, 1280×720 and 360×640 with CPU sources, GPU sources and GPU
  sources with a CPU mask, and in a fade between two filtered scenes
  (`d3d11_scene_filters`); the two previews agree within 1 per channel in
  every mode (`d3d11_preview_blend`); a scene item's effects reach the
  CPU compositor through `render_list_with_effects`, `BlendMode::from`
  and `LayerFilter::from_scene` (`scene_effects_pipeline`).
- How the program preview must join them: it skips render layers it
  cannot draw (no frame yet, skewed, clipped), so the chain of a port
  layer is the mapped effects of the render layer it was made from, pushed
  in the same step as the layer, never the effects at the same index.
- Not verified: hardware adapters (WARP only); the program preview
  service does not call `render_list_with_effects` or `compose_filtered`
  yet (its code belongs to another branch), so the app draws neither
  modes nor filters from a scene; there is no undoable edit in the scene
  service and no inspector to set them; mask images are not loaded from
  their path by any adapter yet.
- A filtered copy costs one pass and one texture per filtered layer and
  frame. The Direct3D 11 filters keep one output pool per pixel format and
  size (at most 16 pools), each with at most 64 textures alive
  (`MAX_FILTER_OUTPUTS`): a frame with more filtered GPU layers than that
  on sources of one format and size fails with an exhausted pool. The
  WARP test draws 24 such layers; the first pool, 8 textures per format
  whatever the size, failed at the ninth.
- Files written by this build are refused by builds that read only
  version 1.
