# ADR-0458: Instances of a source

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0026 (the scene model), ADR-0127 (blend modes and filters),
  ADR-0144 (the source inspector), ADR-0194 (one capture for several views),
  ADR-0419 (the items of each canvas), ADR-0429 (a still scene composed once).
- **Code:** `crates/domain/src/scene/pairs.rs`,
  `crates/application/src/services/scene/instances.rs`,
  `crates/storage/src/scenes/schema/instances.rs`,
  `crates/ui/src/views/production/scenes`,
  `crates/ui/src/views/production/inspector`.
- **Tests:** beside the code, `services/scene/tests/instances.rs`,
  `services/studio/shared_capture/tests.rs`, `program_canvas/still_tests.rs`
  and `program_canvas/stage_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

One camera often serves twice in a scene: whole, and close on a face. Several
items could already show one source, and the source was opened once. Three things
were missing: a way to ask for it, an opacity of the item, and a rule to tell
two such items apart from one canvas to the other. The rule matched items by
what they show. With two items of one camera on PC and one on Mobile, both PC
items were said to be on Mobile, and "Keep on PC only" on either took the camera
off Mobile.

## Decision

1. **An instance is an item.** There is no new kind of object. An item has its
   place, crop, filters, mask, blend mode and now its opacity. The source has the
   settings: the device, the text, the file.
2. **Placing again** adds an item for a source the collection has. The **Add**
   menus list those sources under **Already in this collection**. The menu of an
   item that shows a source says **Duplicate as an instance**.
3. **Opacity**, 0 to 1, belongs to the item. A layer is drawn at the opacity of
   its item times that of its color corrections, through the `opacity` a layer
   already had. No compositor changes. A group or a nested scene stays opaque: the
   render list is flat, so there is no picture of the whole to fade, and fading
   each member would show one through the other.
4. **An opacity set on the Mobile canvas is of that canvas**, as a place is. A
   Mobile canvas that followed gets its list by it. Blend modes and filters go on
   as before: while Mobile follows, they show on both.
5. **An item made for the other canvas keeps a link** to the one it was made for
   (`stands_for`). The rule pairs items one to one, among those that show the same
   source or scene: by the link first, then by the same name in draw order, then
   in draw order. "On both", "Put on", "Keep on" and a rename all use it.
   A copy, a paste or a source placed again has no link. The copy of a whole
   scene and an import keep the links between their own items.
6. **A pair counts for one place.** The number of places of a source is, for each
   scene, the larger of its counts on the two canvases. It is shown from two on.
7. **Scene file version 21** has `opacity` and `stands_for` on each item. Older
   files get 1 and `null`. Nothing they draw changes.

## Options considered

- **Match by order alone.** Put the second of two instances on Mobile, and the
  new item goes with the first one: the wrong row says "PC and Mobile", and the
  same command adds another.
- **One rule for each source, not for each item.** Simple, but two instances could
  not be on different canvases.

## Consequences

- Removing an instance leaves the others. The source goes with the last one, as
  before, and the question says how many places are left.
- The identifiers of a Mobile list just made are read from the links. They were
  guessed from the order of the numbers.
- Items without a link that nothing tells apart pair in draw order. They come
  from older files, or were placed apart on each canvas. An item whose own on the
  other canvas was removed does the same: it then pairs with another instance
  that has none, as both canvases do show the source.
- One capture is open for all the instances of a display or window, on both
  canvases (tested). A video file is still decoded once for each canvas
  (ADR-0332), whatever the number of instances.
- Two instances filtered by the same plugins share the filtered picture
  (ADR-0451). A plugin has no settings for each item yet.
- An older build sets a version 21 scene file aside.
