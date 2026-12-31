# ADR-0463: The Motion transition and the animation of an item

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0026 (the scene model), ADR-0141 (stingers), ADR-0195 and
  ADR-0260 (fades and wipes), ADR-0273 (studio mode), ADR-0291 (the transition
  settings), ADR-0429 (a still scene composed once), ADR-0458 (instances of a
  source).
- **Code:** `crates/domain/src/scene/motion.rs` and its folder,
  `crates/domain/src/studio/motion.rs`, `crates/domain/src/studio/pairs.rs`,
  `crates/application/src/services/studio/motion.rs`,
  `crates/application/src/services/studio/pairs.rs`,
  `crates/storage/src/studio_state/motion.rs`,
  `crates/ui/src/views/production/studio/transition_panel`;
  for the animation, `crates/domain/src/scene/timeline.rs`,
  `crates/application/src/services/scene/playback.rs`,
  `crates/storage/src/scenes/schema/timeline.rs`,
  `crates/ui/src/views/production/inspector/animation.rs`.
- **Tests:** beside the code, `program_canvas/mix_tests.rs`,
  `program_preview/tests/program.rs` and `transition_panel_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A Program change was a cut, a fade, a wipe or a stinger. Each replaces one whole
picture by another. A camera that is large in one scene and small in the next
disappears here and appears there. The user wants it to go from one place to the
other, wants another transition between two given scenes, and changes their mind
while a transition plays. They also want an item to move on its own when its
scene starts, or when they ask.

## Decision

1. **A fifth kind, Motion.** It draws one scene, not two: the sources both scenes
   show, between their two places, and the others coming or going. Nothing is
   mixed, so every compositor draws it, and no texture is added.
2. **The poses are computed in the domain**, without clock or graphics card.
   `between(from, to, motion, time)` takes two scenes laid out and gives a third
   that is drawn like any other. At 0 and 1 it gives the two scenes, exactly.
3. **Pairs of sources** follow the rule of ADR-0458: the same item, then the same
   name, then the draw order, among the layers of one source.
4. **A place is read from the final map of the layer**: center, size, angle, lean,
   mirror. Those are mixed, never the maps. Anchors, bounds, groups and nested
   scenes need no case of their own. A mirror on one side only turns the picture
   over like a card. The crop is mixed, then rounded to whole pixels of the
   source, and the map makes up for the rounding, so that the picture in it does
   not shake. The edges of nested scenes move too.
5. **Other filters or another blend mode**: the source is drawn twice at the same
   place. The new version comes over the old one, which leaves in the second half.
6. **Order**: that of the old scene for the first half of the time, that of the
   new one after. What comes or goes stays over its neighbor.
7. **Sources of one scene only** fade, slide past a side, or scale. What one item
   of the scene holds moves as one. A blurred background always fades.
8. **A change starts from what the view shows.** Each view keeps the layers of its
   last frame. A motion starts from them, so one that is interrupted or turned
   back goes on from there, without its delay. A fade, a wipe or a stinger that
   interrupts a motion leaves from there too, held still.
9. **The settings are part of the transition**: length, delay, speed (even, slow
   start, slow end, both, or a cubic Bezier curve in thousandths), way to turn,
   way in and way out. Whole numbers keep it copied and compared as before. Four
   presets fill them.
10. **A pair of scenes may have its own transition**, one way, on one canvas or
    both, of any kind but a stinger. It is used in studio mode and out of it. The
    pairs are kept by collection, as scene identifiers are.
11. **`studio.json` version 3** has the motion of a transition and the pairs.
    Versions 1 and 2 are read.
12. **An item may have an animation**: up to 64 keys on a line of time of 100 ms
    to 10 minutes, each with a position, an angle, a size and an opacity, one
    speed, and whether it repeats. It ends at the item's own place, always.
    What is edited on the stage is that place, so the stage and the outputs agree
    once it has ended.
13. **A key is told from the item's own place**: so many pixels away, turned by so
    much, at such a share of its size and opacity. Moving the item, its group or
    its canvas takes the animation with it.
14. **It plays when its scene starts to show, or on demand** from the inspector.
    The services keep only when each scene and each request started. Every view
    computes the place from that, so views opened later agree. The items are
    moved in the walk that makes the render list, so a group moves with its
    members and a motion between two scenes takes both into account.
15. **The scene file has a new version**, with the `timeline` of each item. Older
    files get `null`.

## Options considered

- **Mixing the maps.** Shorter, but a source that turns by half would be flat half
  way.
- **Keeping the scenes and the time of each interrupted motion**, and computing
  them all again. It grows with each change of mind, and an edit of an old scene
  would show.
- **Keys at places of the canvas.** Moving the item would then leave its
  animation behind, and the Mobile canvas would need other keys.
- **Staying at the last key.** The stage would show the item where its handles
  are not.
- **A copy of the old order until the end**, or a fade between both orders. The
  first makes the change at the end, when all is still. The second needs a
  picture of each source apart.

## Consequences

- Two layers that overlap and change order do so in one frame, half way.
- A fade, a wipe or a stinger that is interrupted by a motion ends at once, as
  before: the motion starts from the scene it was going to. Its picture is a mix
  of two canvases, which no list of layers describes.
- A motion that is interrupted keeps its place, not its speed.
- The clip of a rotating nested scene and its layers are mixed apart. Between two
  angles they may differ by a little. At both ends they are exact.
- The still cache of ADR-0429 needs no case: each frame of a motion is another
  scene, and a delay is a still one.
- Views that start during a motion show the new scene at rest, as for the other
  kinds.
- The scene the app starts with does not play: it was there before.
- The handles of the stage stay at the item's own place while it plays.
- A request plays on every view that shows the item, the Program included.
- A group or a nested scene has no opacity of its own (ADR-0458), so its keys have
  none either.
- An animation has no shortcut and no curve of the user's yet.
- An older build does not read a version 3 file. It keeps a copy of it and
  starts with its own defaults. It sets a newer scene file aside.
