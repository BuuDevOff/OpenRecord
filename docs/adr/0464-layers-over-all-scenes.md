# ADR-0464: Layers over all scenes

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0026 (the scene model), ADR-0260 (fades and wipes on the
  outputs), ADR-0273 (the Program's own copy in studio mode), ADR-0276 (a pipeline
  for each canvas), ADR-0321 (a stream with an encode of its own), ADR-0364 (the
  game in the clips), ADR-0419 (the items of each canvas), ADR-0429 (a still scene
  composed once), ADR-0463 (the Motion transition).
- **Code:** `crates/domain/src/scene/layers.rs`,
  `crates/application/src/services/scene/layers.rs`,
  `crates/application/src/services/scene_sources/over.rs`,
  `over.rs` of `program_canvas` and `program_preview`,
  `crates/application/src/services/multi_canvas/pipelines.rs`,
  `crates/storage/src/scenes/schema/layers.rs`,
  `crates/ui/src/views/production/scenes/over_panel.rs`,
  `crates/ui/src/views/production/layer_shortcuts.rs`.
- **Tests:** beside the code, and `crates/compositor/tests/layers_over_a_mix.rs`.
- **Supersedes / superseded by:** none.

## Context

A logo, a webcam or alerts that stay when the scene changes had to be placed in
every scene. They then faded with each transition, and hiding one meant hiding it
everywhere. There was no way to record without them while streaming with them.

## Decision

1. **A layer shows a scene.** The collection has a list of layers, back to front.
   Each names a scene, which holds whatever a scene can: groups, filters, a layout
   for the Mobile canvas. A scene is a layer once at most, so a layer needs no
   identifier. There are 16 at most. A layer is not drawn over its own scene.
2. **Each has** a switch, a transition (cut, fade, or slide through one of four
   edges) used both ways, a duration, the scenes it leaves out, the canvases (PC,
   Mobile) and the outputs (recording, stream) that show it.
3. **Every view follows the switches by itself**, on its own clock. A layer
   switched again half way turns back from there. What a view finds when it starts
   is at rest. A layer that comes waits for the pictures of its sources, half a
   second at most.
4. **Out of a transition, layers are the last ones of the scene.** The still scene
   of ADR-0429 needs nothing more: still layers over a still scene are not composed
   again.
5. **In a fade or a wipe, layers go over both scenes**, filtered once. The four
   blend modes are affine functions of what is under the layer, so the mix of the
   two pictures is the layer over their mix. No compositor changes. A layer that is
   over one of the scenes only comes or goes with it. A Motion transition draws one
   scene: a layer over both stands still, and one over a single scene fades as the
   motion goes.
6. **A stinger passes under the layers that are over both scenes.** A layer over
   one of them cuts with that scene, under the stinger.
7. **Studio mode.** The Program keeps its copy of the layers, with their order,
   settings and scenes, until a transition. The switch alone goes on air at once:
   it is a command, not an edit.
8. **A recording that differs gets a pipeline of its own.** When a layer of the
   canvas is in one output only, Record composes and encodes beside the program.
   The stream stays on the program, so Instant Delay goes on working. When no layer
   differs, nothing is added. This is read when a recording starts.
9. **Clips, previews and the virtual camera show what the stream shows.** The
   full-screen game of a clip takes the place of the whole picture, layers included.
   The preview of a single scene shows that scene alone.
10. **Shortcuts** switch the first nine layers of the list, by their place, in the
    window and in the background. They have no keys until the user gives some.
11. **The block of the layers is at the end of the Scenes panel** once there is one.
    Before, it takes no room: the menu of a scene and the one of the panel make the
    first layer.
12. **Scene file version 24** has `layers`. Older files get none.

## Options considered

- **Items placed directly in a layer.** Every command, menu and inspector names an
  item by its scene. All of them would have needed a second path.
- **Draw the layers over the mixed canvas**, in each compositor. The picture is the
  same, for a change in three compositors and three previews.
- **Give the stream the second pipeline.** Instant Delay runs on the program alone,
  so it would have stopped working with such a layer.

## Consequences

- While recording and streaming together, or keeping clips, a layer in one output
  only costs a second composition and a second encode. The settings of the layer say
  so.
- Changing the outputs of a layer during a recording applies to the next one. A
  recording that started on the program shows what the stream shows until it ends.
- During a fade, items that overlap inside a layer show through each other: the
  render list is flat, as ADR-0458 says for groups.
- Out of studio mode, arranging the scene of a layer puts that scene on air, as
  picking any scene does. Studio mode avoids it.
- The sound of a video in a layer is heard while the layer is on, in every output.
  The audio routing says where it goes.
- An item animation set to play when its scene starts does not play when a layer is
  switched on. It plays when it is asked for.
- A frame without layers asks for no memory. With layers, each frame lays their
  scenes out as it does the scene on air, which fills new lists.
- During a fade, a wipe or a stinger, a plugin effect of a layer whose filters fail
  may not be listed as not drawn in the inspector. One that hides its source stays
  hidden.
- Imported layers leave out the scenes that were there before.
- An older build sets a version 24 scene file aside.
