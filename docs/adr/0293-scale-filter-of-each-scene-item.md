# ADR-0293: Scale filter of each scene item

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (source inspector, transform handles, keyboard
  shortcuts); ADR-0017 (GPU layer compositor and its tolerance);
  ADR-0026 (scene model and its file); ADR-0028 and ADR-0030 (previews);
  ADR-0127 (blend modes and filters of items); ADR-0272 (transform
  editor), whose point 6 left this out.
- **Supersedes / superseded by:** none

## Context

The compositors chose how a source is sampled by themselves: an area
average for an upright layer drawn at its source's size or smaller,
bilinear otherwise. That suits most sources and no user could change it:
pixel art enlarged was always blurred, a turned and strongly reduced
source always aliased, and a small video enlarged could not be made
sharper. ADR-0272 left the choice out of the transform editor rather than
show a control that would do nothing.

## Decision

1. **Five filters**, `ScaleFilter` in the scene model:
   - **Automatic**, the default: what the compositors did before, unchanged.
   - **Nearest**: the source pixel under the centre of the canvas pixel.
   - **Bilinear**: the four nearest pixels.
   - **Bicubic**: a Catmull-Rom curve through the sixteen nearest pixels,
     in premultiplied colour. The curve passes beyond the pixels it goes
     through, so its result is brought back to alpha in 0 to 1 and
     channels in 0 to alpha.
   - **Area**: the average of what the canvas pixel covers, at any size.
     The pixel is taken as a square of the layer, turned and leaning with
     it, so for such a layer the covered shape is not exactly the canvas
     pixel's.

   Nothing else is offered: Lanczos, which OBS has, is not written in
   either compositor. A filter asked for is used at every size and angle.
   Nearest, bilinear and bicubic read a fixed number of pixels, so a
   strong reduction aliases with them; Automatic and Area do not.
2. **On an item showing a source only**, as its blend mode and filters. A
   group and a nested scene have no picture of their own to sample (the
   render list is flat), so they stay Automatic and their members have
   their own choice; the collection refuses anything else.
3. **One intent**, `SceneService::set_item_scale_filter`, for one item or
   several: all change or none, as one undo step ("Change scale filter").
   A lock holds the transform only, so a locked item keeps the choice
   editable, as its blend mode.
4. **Saved with the item** as `scale_filter` in version 14 of the scene
   file. The step from version 13 gives every item `automatic`, which is
   how those builds drew it, so older files load as they looked. An older
   build says a version 14 file is from a newer one, as for every version.
5. **One path to the pixels.** `RenderLayer` carries the item's filter,
   `Layer` of the compositor port gets it where the program canvas and the
   previews already make their layers from the render list, and the shared
   `layer_geometry` turns it into the sampler. The CPU reference
   (`sampling.rs`) and `layer.hlsl` compute it operation for operation.
   The Direct3D 11 preview uses the same shader.
   The CPU preview, the fallback without a GPU, draws the filter asked
   for, but keeps its four-texel approximation for an area average over
   more than a texel and a half.
6. **A preview samples at its own size.** It draws each source once, from
   its own pixels to the preview's, as before; a preview smaller than the
   canvas therefore shows the filter at that scale, not a reduced picture
   of the program.
7. **An average too large, or of nothing.** One GPU thread averages at
   most `MAX_TEXELS_PER_PIXEL` source pixels; past it a layer is drawn
   bilinear, Automatic or Area alike, by the rule the compositors have
   for Automatic. In an enlargement so strong that a pixel covers less
   than an `f32` tells apart, the average has no weight: the nearest
   pixel is taken, so no hole is left.
8. **Where it is chosen.** The transform editor has the five as a row, for
   one item or for all the selected ones that show a source (none is
   marked when they differ), hidden and not yet drawn ones too, which the
   transform of several leaves out: the row says how many it changes.
   When none of several is drawn, the editor has nothing to show and the
   menu of each item is left. The item's menu has one **Scale filter**
   entry under Transform, which shows the one in use and moves to the next,
   as a slideshow's settings do: five entries more pushed Group and Move
   out of the menu's height. Both are in English and French.

## Consequences

- Scenes made before look the same: Automatic is the same code.
- The layer shader has two more samplers behind a branch on a constant;
  no pass, texture or sampler state is added, and nothing runs at
  startup.
- Reset in the transform editor and the item menu leaves the filter: it is
  not part of the transform.
- The transform editor grows by one row; its panel may be 60 pixels
  higher than before, and still scrolls in a shorter window.

## Verification

- `openrecord-domain`: each layer of the render list carries its own
  item's filter; groups and nested scenes keep Automatic, in edits and in
  a collection being loaded.
- `openrecord-application`: several items as one undo step, a refusal that
  changes nothing, a copy that keeps the filter; the program preview gives
  a choice made while it runs to its renderer, layer by layer.
- `openrecord-storage`: every filter round-trips; a version 13 file loads
  with every item Automatic, and the version 13 file of the upgrade
  fixtures keeps every value; an unknown filter, and one on a group, are
  refused.
- `openrecord-compositor`: on the CPU, texels kept at 1:1 by all five,
  exact nearest copies, no read past the crop, the curve's range, area
  averages at the four quarter turns; on WARP (`d3d11_scale_filter`), the
  program and the preview against the CPU reference for the five filters
  on reduced, enlarged, cropped, translucent, turned, mirrored and leaning
  layers, within one code on every sample.
- `openrecord-ui`: through Production, the presses of the editor for one,
  several and locked items, their undo, no row for a group; the item
  menu's entry through the five and back, in English and French.
- `openrecord-desktop`: the app's program canvas on WARP, composing an
  image file: a filter chosen, changed and undone while it runs is what
  its frames show.
- Not verified: a hardware GPU, a look on screen, and the time the bicubic
  filter takes on a large layer.
