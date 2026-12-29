# ADR-0419: The Mobile canvas has its own items

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.9; ADR-0026 (scene model, undo, scene file),
  ADR-0029 (arranging on the canvas), ADR-0078 (studio mode), ADR-0130 (canvas
  set), ADR-0276 (a pipeline per canvas), ADR-0291 (the Mobile canvas of the
  stage), ADR-0304 (the sound of videos), ADR-0305 (the chat widget's place on
  a tall canvas).
- **Code:** `crates/domain/src/scene`,
  `crates/application/src/services/scene/canvases.rs`,
  `crates/storage/src/scenes/schema/mobile_items.rs`,
  `crates/application/src/services/{source_status,audio_routing/scene_files}.rs`,
  `apps/desktop/src/scene_audio.rs`. The interface does not arrange with it
  yet.
- **Supersedes / superseded by:** once built, amends ADR-0026 (a scene has one
  list of items), ADR-0029 (only the PC canvas is arranged), ADR-0304 (only
  the PC Program is heard) and ADR-0305 (a chat widget's own place wins over
  its transform on every tall canvas).

## Context

A scene has one list of items, placed on 1920 x 1080. The Mobile canvas draws
the same coordinates on 1080 x 1920, so it shows the left part of the PC
picture, and nothing can be moved there. The owner wants the Mobile canvas
arranged by hand like the PC one (move, resize, crop, rotate, keyboard), each
source precisely. A source may be on both canvases or on one of them. Each
canvas has its own place, order, visibility and lock for what it shows. The
source itself, its settings, its name and its capture, is shared.

## Decision

- **A second list.** `Scene` gets `mobile_items: Option<Vec<SceneItem>>`.
  `None` means that the Mobile canvas follows the PC list and draws exactly as
  before. `Some`, even empty, is the Mobile canvas's own list, placed on
  1080 x 1920. Item identifiers are unique across both lists, so an identifier
  says which canvas it is on. Sources stay in the collection and are placed by
  either list.
- **The shape chooses the list.** A canvas taller than wide draws the Mobile
  list, any other the PC list: the same test as the one that chooses the stage
  a scene is laid out on, since the coordinates belong to that stage. A nested
  scene is drawn from its own list for that shape.
- **The first Mobile edit makes the list.** It copies the PC list with new
  identifiers and applies the edit to the copy, in one undo entry that puts
  `None` back. An edit that changes nothing copies nothing.
  Adding to a canvas, putting a source on the other canvas and removing from
  one canvas make the list first too, so that the other canvas does not change.
  Adding a source everywhere makes it as well: the new source is placed on
  Mobile as the next point says, not at its PC coordinates.
  Until then, an arrangement made on the PC canvas also shows on the Mobile one.
- **New on Mobile:** a source or a nested scene starts as wide as the canvas
  and centred, in bounds of 1080 x 1920, which need no size of the source. New
  on PC, it starts at the top left corner at its size, as today. A group put on
  the other canvas is copied with its members, scaled as a whole by 0.5625
  (1080 / 1920) and moved so that the canvas it comes from fits in the middle of
  the other one: a group has no size of its own to fit.
- **Removing** from one canvas leaves the other. The source leaves the
  collection when no item of either list, in any scene, places it.
- **Nesting** is checked over both lists together: a scene cannot contain itself
  through one list and then the other. The limit of 1,000 items is for each
  list; the 20,000 of a collection count both.
- **The chat widget's place on a tall canvas** becomes the position of its item
  when the list is copied, so the picture does not change. In a list of its
  own, the item's transform is what counts, and the place gives only the size.
- **The item's name** stays the same on both canvases: renaming an item renames
  the item of the other list that shows the same source and had the same name.
  Its blend mode, filters and scale filter are separate once the lists are.
- **The sound** of a video or an audio file is heard when the PC Program shows
  it, as today, or when the Mobile Program shows it, once its scene, or one
  visible in it, has a list of its own, and while a Mobile canvas is on in
  Settings > Video. In studio mode each canvas is read from its own copy of the
  scenes. There is one mix: what only the Mobile canvas shows is heard in the
  PC recording and stream too. Of a video both canvases show, the PC view is
  followed rather than the Mobile one beside it.
- **The state** of a source is what the PC preview says of it, and what the
  Mobile canvas's preview says for a source only that canvas shows.
- **The scene file** goes to version 18. The step from 17 gives each scene
  `mobile_items: null`. An older build refuses the file instead of losing the
  Mobile arrangement; the file of version 17 is kept beside it, as for every
  migration.

## Consequences

- Existing collections open and draw as before, on both canvases.
- Previews, recordings, streams, clips and the virtual camera need no choice of
  their own: they ask for the scene at their size.
- Right after the first Mobile edit the canvas still shows the left part of the
  PC picture, apart from what was edited. "Fit to canvas" arranges the rest.
- A source on one canvas only is captured only while that canvas is shown,
  recorded or streamed.
- A canvas of 1080 x 1920 draws a copied chat widget exactly where it was. On
  another tall shape its place was computed from that shape, and may move.

## Alternatives considered

- **A second placement in each item.** One identifier, a shared name and shared
  filters, but the order, what is on one canvas only and groups would need a
  second list anyway, and every edit a canvas.
- **Choosing the list by the canvas's mode.** A Custom canvas taller than wide
  would then draw PC coordinates on the tall stage.
- **Copying the list of every scene when a file is migrated.** An arrangement
  made on the PC canvas would stop showing on the Mobile one for people who
  never arrange it.

## Open questions for the owner

1. Is one mix right, or must what only the Mobile canvas shows be silent in the
   PC recording and stream? Separate mixes are a larger piece of work.
2. Should filters and the blend mode also stay the same on both canvases?
3. A Custom canvas taller than wide shows the PC Program's scene with that
   scene's Mobile arrangement. Is that what is wanted?
4. The first source added everywhere to an existing scene ends its following of
   the PC canvas: what is moved on PC later no longer moves on Mobile. Is that
   right, or should adding everywhere keep following until something is arranged
   on Mobile?

## Verification

The two lists, their edits with undo and the scene file are built (`TASK.md`
5.9a). Tests: `crates/domain/src/scene/{item,check,collection,render}` for the
model and the drawing, `scene/tests/canvases.rs` and the random sequences of
`scene/tests/random.rs` in the application for the edits, and
`schema/mobile_items.rs` with the file `v17.json` of `tests/upgrade.rs` in the
storage.

The outputs, the captures, the state and the sound are built (5.9b), tested
over fakes and the CPU compositor. In the application:
`program_preview/tests/only.rs` (the views and studio mode),
`program_canvas/stage_tests.rs` (9:16 of any size, a fade),
`multi_canvas/pipelines_tests.rs` (clips), `studio/shared_capture/tests.rs` (one
capture for both canvases), `delay_fillers/tests.rs`, `source_status/tests.rs`
and `audio_routing/scene_files_tests.rs`. In the app: `recording/system/camera.rs`
and `canvases/tests.rs`, `scene_audio_tests.rs`, `video_sound_tests.rs`.

The Sources panel is built (5.9d): `crates/ui/src/views/production/selection.rs`
(what is selected, and on which canvas) and
`crates/ui/src/views/production/scenes/{canvases,canvas_lists,items}.rs`, tested
without a window by `scenes/canvas_lists_tests.rs`.

Arranging on the Mobile canvas of the stage is built (5.9c):
`crates/ui/src/views/production/stage/arranging.rs` takes the canvas the pointer
or the selection is on, `stage/drawn.rs` keeps what each frame was drawn from,
and the transform editor edits the canvas of the selection. Tested without a
window, with mouse and key events, by `stage/mobile_tests.rs`,
`transform/tests/mobile_tests.rs` and `panels/tests/canvas_menu.rs`.

Nothing was looked at on screen, recorded, streamed or heard on a device.
