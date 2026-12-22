# ADR-0272: Numeric transform editor, and several items arranged together

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (source inspector, transform handles, keyboard
  shortcuts); ADR-0026 (scene model, gestures in the undo history);
  ADR-0029 (arranging items on the canvas); ADR-0118 (localization);
  ADR-0144 (source inspector).
- **Supersedes / superseded by:** none

## Context

Items are arranged on the PC canvas by hand (ADR-0029): drags, handles,
the rotation knob, the arrow keys and four menu entries (Fit, Stretch,
Center, Reset). Two things were missing from 5.4: typing exact numbers
(position, size, rotation, crop, alignment, bounds) for the selected
item, and moving, resizing and aligning several selected items at once.
A drag, the arrow keys and the item keys acted on the one item pressed
or selected only.

The scene service merges the edits of one gesture into one undo entry,
but per item (`CoalesceTarget::Item`): moving two items with one gesture
would have left two entries, and undoing one would have split the move.

## Decision

1. **One edit for several items.** `SceneService::set_item_transforms`
   replaces the transforms of several items of one scene with one
   `Edit::Batch`. Either all change or none does: a locked, unknown or
   repeated item refuses the whole change. Edits of one gesture merge
   under `CoalesceTarget::Scene`, with the existing `TransformItem`
   label, so a drag of several items, or a key held on them, is one undo
   entry that puts every item back. A gesture names the same items each
   time; the stage and the editor end the gesture when the set changes.
2. **What a selection acts on.** The selected items that are laid out
   (shown, and of a known size), each once: an item inside a selected
   group goes with its group. Their *extent* is the smallest canvas
   rectangle around their boxes. Locked items count in the extent but are
   never changed. This is pure geometry in `arrange::many`.
3. **On the canvas.** A press on one of several selected items drags all
   of them that can move; their extent snaps as one box to the canvas,
   the safe areas when shown, and the boxes that are not dragged. The
   arrow keys nudge all of them. Escape undoes the drag. With one item
   selected nothing changes from ADR-0029.
4. **The transform editor.** A panel floating where the source inspector
   floats, opened and closed by Ctrl+E (Cmd+E on macOS, as OBS's "Edit
   Transform") and opened by "Edit transform…" at the top of an item
   menu's Transform section; it closes the inspector, and opening the
   inspector closes it. Opened where no field can be typed in (a locked
   item, nothing selected), it gives the focus to Close. It is no higher
   than the window leaves room for, and Tab scrolls the control it
   reaches into view. It follows the rail's selection and the scene while open.
   - One item: position X and Y, width and height, rotation, the
     alignment that pins the position (nine choices), the crop of each
     edge, the bounds (none, Stretch, Fit, Fill, Fit width, Fit height),
     their size and the content's alignment in them, six buttons that
     align it on the canvas, and Reset. A typed size, alignment or
     bounds changes the item about its position, the point its alignment
     pins, as the scene model places it. A new alignment keeps the box
     where it is by moving the position. Bounds added take the size of
     the box; bounds taken away leave the scale that drew the content
     the same. While bounds are set, the size fields are read only and
     the bounds' own size is typed instead. A group has position, size
     (its scale) and rotation only. An item hidden or of unknown size
     takes its position, rotation, crop and bounds size, not its size.
   - Several items: the extent's X, Y, width and height (a move, or a
     stretch from its top-left corner that scales each item along its
     own axes and keeps its centre's place in the extent), six buttons
     that align them with each other, and Reset.
   - A typed value is applied with Enter, one undo step; an arrow key
     held on a field steps it (1, 10 with Shift; 15 degrees for the
     rotation) as one step. A number typed and left with Tab or a click
     is applied the same way; a word left so is put back. Escape puts back what was typed, then closes.
     Tab and Shift+Tab go round the panel; the undo keys step the scene's
     history from anywhere in it. A text that is not a number, or a value
     the item cannot take, is refused with a notice and changes nothing.
   - Labels, accessible names and notices come from the catalog;
     numbers are written and read with the decimal mark of the language
     (a comma in French, where a point is read too). `px` and `°` after a
     number are read past.
5. **Startup stays light.** The editor is made with Production but makes
   its fields and reads the scenes and the preview's sizes only when it
   opens.
6. **Scale filter: not in this decision.** The scene model has no
   per-item scale filter; the compositors pick area averaging or bilinear
   sampling themselves (`LayerFilter::{Area, Bilinear}` in
   `openrecord-gpu`, mirrored by the CPU reference). A user's choice would need a field saved in
   `scenes.json` (a format change with its fixtures), the choice in the
   CPU reference and in the Direct3D 11 layer shader, and a parity test
   on WARP. The editor shows no control that would change nothing; the
   filter is left for a later decision.

## Consequences

- Several items move, stretch and align as one undo step from the canvas
  and from the editor; a locked item in a selection stays put instead of
  stopping the others.
- Handles still resize one item; resizing several is the editor's extent
  fields.
- A stretch of the extent that is not the same on both axes scales a
  turned item along its own axes, so its box is not exactly the stretched
  one; unturned items land exactly.
- The editor's values follow the scene and the selection; the source
  sizes the preview reports are read again only on those changes, so a
  source whose size arrives after the editor opened shows its size at
  the next change.

## Verification

- `services::scene::tests::transforms` (4): one step that undoes and
  redoes whole, a 40-move gesture as one entry, refusals that change
  nothing, members of a group changed with root items.
- `views::production::arrange::many_tests` (6): which items a selection
  acts on, moves, every alignment, stretches with bounds and a group, and
  the drag of several with snapping.
- `views::production::stage::herding_tests` (3) and the updated
  `arrange_tests`: drags, Escape and held arrow keys on several items
  through the headless Production window.
- `views::production::transform::model_tests` (6) and `tests` (14):
  writing and reading numbers in English and French, typed values about
  the position, bounds, a realignment that keeps the box in place, locked
  and hidden items, and through Production: Ctrl+E, typing, Tab, Enter,
  arrow keys held, Escape, the undo keys, several items, presses on the
  alignment, bounds, align and Reset buttons, French, following the
  selection, the item menu's entry, the focus on Close for a locked item
  or no selection, a value left with Tab, a short window, a walk of every
  stop with a screen reader attached, and the editor closed with no
  fields made at startup.
- Not verified: a look on screen at 100 and 150 %, a screen reader, and
  macOS (Cmd+E is not compiled here).
