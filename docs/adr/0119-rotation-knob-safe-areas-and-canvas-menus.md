# ADR-0119: Rotation knob, safe areas and canvas menus

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (source inspector, snapping, guides, safe
  areas, transform handles, context menus and keyboard shortcuts);
  ADR-0029 (arranging items on the canvas), ADR-0026 (gestures in the
  undo history).
- **Code:** `crates/ui/src/views/production/arrange/rotate.rs`,
  `arrange/safe.rs`, `arrange/snap.rs` (`Targets::with_lines`),
  `arrange/press.rs` (`Action::Rotate`, `Drag::with_safe_areas`),
  `stage/overlay.rs`, `stage/keys.rs` (`OpenMenu`),
  `scenes/menus.rs` (`MenuKind::Canvas`, `context_menu_from_canvas`).
- **Supersedes / superseded by:** none

## Context

ADR-0029 left rotation handles out, and the canvas had no safe areas
and no menu of its own: an item's menu opened only from its row in the
Sources list, and the canvas answered only the left button.

## Decision

1. **Rotation knob.** A selected, unlocked source or nested scene shows
   a round knob 20 screen pixels beyond the middle of its top edge, on
   a stem. The canvas well clips what lies outside it, so when that
   spot is off the canvas the knob goes beyond the middle of the bottom
   edge, and when that one is off the canvas too (a box as large as the
   canvas), inside the box below the top edge; the overlay and the
   press use the same placement. A press on it comes before the resize handles and the item
   under the pointer. Dragging it turns the box about its centre, which
   stays in place: the position is recomputed for the item's anchor.
   The turn is the pointer's sweep about the centre, measured in the
   axes of the item's parent, so a member of a turned, scaled or
   mirrored group follows the pointer, and a press away from the knob's
   exact centre does not jump. With Shift the angle is rounded to 15
   degree steps and stored exactly, so a quarter turn is upright again
   and snaps (ADR-0029, decision 7). The angle is kept within
   (-180, 180] and never saved as -0. Groups have no knob. A turn is
   one gesture of the undo history; Escape cancels it like any drag.
2. **Safe areas.** Action safe keeps 93 % of the canvas's width and
   height and title safe 90 %, both centred: the values given for 16:9
   production in SMPTE ST 2046-1 and EBU R 95, as they are commonly
   cited (the standards' texts were not consulted for this ADR). They
   are drawn as thin muted rectangles over the PC canvas while shown,
   and their edges join the lines a box snaps to while they are.
3. **Shown or hidden is UI state.** The rail holds it, next to the
   selection it already owns, and it starts hidden at every start: it
   is not saved, because the workspace port is frozen and the choice is
   cheap to make again. Showing or hiding changes no scene and adds no
   undo entry.
4. **Canvas menus.** A right click on the PC canvas focuses the stage,
   ends a drag or a held key, and opens a menu at the pointer through
   the rail: the menu of the item under it (picked as a left press
   picks, and selected unless already part of the selection), or, on
   empty canvas, the canvas's own menu with Show or Hide safe areas,
   Undo and Redo. With the stage focused, the rail's menu keys
   (Shift+F10 and the Menu key) open the same menus without a pointer:
   the one selected item's, at its centre, or the canvas's, at its
   top-left corner. Closing a menu from the keyboard gives the focus
   back to the stage.

Not decided here: a numeric transform editor, moving several items at
once, snapping rotated items, a rotation step other than 15 degrees,
legacy 4:3 safe areas, and saving the choice to show safe areas.

## Options considered

### Safe area sizes

- **93 % and 90 % (chosen).** The 16:9 values of current broadcast
  practice; the margins are small enough to leave room on the canvas.
- **90 % and 80 %.** The older 4:3 values. Rejected: they waste a fifth
  of a 16:9 frame for titles on screens that no longer overscan much.

### Where the shown state lives

- **The rail (chosen).** The stage already reads the rail's selection
  and redraws when it changes, and the rail runs the menu commands.
- **A UI global.** Works too, but the rail's menus would read a global
  for one entry, and nothing else needs it.
- **The saved workspace.** Rejected for now: it would change a frozen
  port.

## Consequences

- The rotation and safe-area math is pure and unit tested; the keys and
  the menus are tested in a headless window. What the overlay paints is
  not checked by a test.
- The canvas menu reuses the rail's menu panel, keys and focus rules, so
  there is one menu implementation for the rail and the canvas.

## Compliance and license notes

No dependency was added. The knob behaves as streaming users expect
from OBS Studio's preview and common editors (a knob above the box,
Shift for steps); no code was taken.

## References

- ADR-0029, decisions 5 to 8.
- SMPTE ST 2046-1, "Safe Areas for 16:9 Television Production".
- EBU R 95, "Safe areas for 16:9 television production".
