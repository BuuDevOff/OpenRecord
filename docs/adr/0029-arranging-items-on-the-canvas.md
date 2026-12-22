# ADR-0029: Arranging items on the canvas

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (transform handles, snapping, guides, context
  menus, shortcuts); ADR-0026 (scene model, transforms, gestures in the
  undo history); ADR-0028 (program preview).
- **Supersedes / superseded by:** none

## Context

The PC canvas shows the active scene (ADR-0028), but an item can only be
placed with "Fit to canvas" from its menu. The owner asked to resize and
arrange sources on the canvas itself.

Three facts shape the design:

- The scene model already holds everything an arrangement changes: the
  item's `Transform` (position, anchor, scale, rotation, crop, bounds) and
  the pure `render_list` that maps every item to canvas pixels.
- The scene service already merges repeated edits of one *gesture* (a
  drag, a key held down) into one undo entry whose inverse restores the
  state from before the gesture (ADR-0026, `history.rs`).
- Only the preview knows how large a display or an image is, and the
  rail owns the selection.

## Decision

1. **Geometry comes from the render list.** The preview publishes the
   pixel size of every source it drew (`ProgramPreview::source_sizes`,
   empty by default). The stage lays the active scene out with the same
   `render_list` and uses it to hit-test, outline and edit items. A
   source the preview cannot size has no outline and is picked in the
   Sources list only. The outlines and handles are laid out from the
   scenes the frame on screen was drawn from (`ProgramPreview::drawn`),
   so they move with the picture; presses, drags and keys use the scenes
   as they are now.
2. **The rail keeps the selection.** A press on the canvas selects the
   front-most item under the pointer: the top-level item, or the selected
   member of a group that is already on that item's path. A nested scene
   is one item. Ctrl-press (Cmd on macOS) adds or removes it; a press on
   empty canvas clears the selection. The stage reads the rail's
   selection and outlines its items.
3. **A drag is one gesture.** The stage sets the item's transform with
   the drag's gesture, so the preview shows the real result while the
   drag goes on and the history keeps one entry for it. The first move
   after a frame is applied at once; the moves after it wait for the
   next frame, so there is at most one edit a frame. Releasing the
   button ends the gesture; Escape ends it and undoes it when it changed
   anything. Locked items are outlined but do not move.
4. **Move.** The pointer's movement in canvas pixels moves the item's
   anchor; for a member of a group it is converted into the group's
   frame first.
5. **Resize.** Eight handles sit on the item's box: the rectangle its
   content is drawn into, as `Transform::matrix` places it. Without
   bounds that is the scaled content; with bounds it is the content
   fitted into them, so a contained picture's box is narrower or shorter
   than its bounds, and a covering one's is larger. The box is also what
   is hit-tested, snapped and centred. The handle opposite the dragged
   one stays where it is. Corners keep the box's aspect ratio unless
   Shift is held; edges change one side. With bounds, the new box
   becomes the bounds, and the fit becomes Stretch when the box no
   longer has the content's aspect ratio; without bounds, the scale
   changes, keeping its sign. A side never gets shorter than 1 pixel,
   and the item never flips. Groups have no box: they move
   but have no handles.
6. **Crop.** Alt-dragging an edge handle crops that edge. Bounds are first
   replaced by the scale that draws the item identically, so the pixels
   that remain do not move. A crop never removes the whole source.
7. **Snapping.** While an item whose box is not rotated (a multiple of 90
   degrees, groups included) is moved or resized, its box edges and centre
   snap to the canvas edges and centre and to the boxes of the other items
   of the scene, within 8 screen pixels. A guide is drawn along every line
   it snapped to.
8. **Keys.** With the stage focused and one item selected, the arrow keys
   move it by 1 canvas pixel, 10 with Shift. Holding a key is one gesture,
   which ends when the key is released. Undo and redo work there as in the
   rail.
9. **Menu.** The item menu gains a Transform section: Fit to canvas,
   Stretch to canvas, Center and Reset transform, each one undo entry and
   disabled while the item is locked. Fit and Stretch give the item canvas
   bounds and are not offered for groups; inside a group they fill the
   canvas when the group is only moved, turned or evenly scaled. Center
   needs the item's size from the preview.

Not decided here: moving several items at once, rotation handles,
snapping rotated items, and the Mobile canvas.

## Options considered

### Option A — preview the drag in the UI, commit on release

The outline would follow the pointer, but the picture would only move on
release, since the preview draws from the scene service. Rejected: the
gesture merge already gives one undo entry per drag.

### Option B — gestures on the scene service (chosen)

Every move is a real edit, merged into one entry. The preview needs no
override, and saving, undo and other views stay consistent. The cost is
one copy-on-write edit per frame while dragging.

### Option C — a transform override in the preview service

The preview would draw a transient transform until the drag ends. It adds
a second source of truth for one item, and the rail and the save would
not see the drag until it ends.

## Consequences

- The arrangement math is pure and tested on its own: hit testing, move,
  resize (all nine anchors, rotations, flips, bounds, rotated groups),
  crop and snapping.
- A drag costs one scene edit per frame; the history keeps one entry.
- The outline and the picture move together: both come from the frame
  on screen, which is drawn as soon as the edit is made and shown as
  soon as it is published. The delay from a drag step to that frame
  cannot be zero, since the picture is a rendered frame; it is measured
  in `docs/progress.md`.
- Items of sources that are not drawn cannot be picked on the canvas.

## Compliance and license notes

The UI crate now depends on `tracing`, already used by the workspace, to
log the timings of a drag at debug level (durations only). The handles
behave as streaming users expect from OBS Studio's preview (handles on
the bounding box, Alt to crop, Shift to free the aspect ratio); no code
was taken.

## References

- ADR-0026, "Undo and redo" (gestures) and "Transforms".
- `crates/application/src/services/scene/history.rs` (gesture merge).
