# ADR-0416: Studio mode controls stand in the preview, not above it

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7; ADR-0078 (studio mode), ADR-0194 and ADR-0291
  (the Program views, the transition settings, the preview switches).
- **Code:** `crates/ui/src/views/production/studio/controls.rs`,
  `crates/ui/src/views/production/studio/program_view.rs`,
  `crates/ui/src/views/production/stage/power.rs`,
  `crates/ui/src/views/production/workspace/stage_host.rs`.
- **Supersedes:** in ADR-0078 and ADR-0291, where the controls stand: the row
  above the stage, the settings under it, and a panel per Program canvas.

## Context

The Studio mode switch and the transition's button had a row of their own above
the preview. It was there whether studio mode was used or not, took 42 px from
the canvases and pushed the preview's panel below the top of the panels beside
it. Opening the settings pushed it further. The two switches of the previews had
no name on screen. In studio mode the Program was two panels of other widths
than the Preview's. The owner asked for a better place and arrangement.

## Decision

- The header of the preview holds, after its title, the switch of each canvas's
  previews (an eye and the canvas's name), the Studio mode button and the
  transition's button. No row is left above the preview.
- The header writes less as it narrows: first the eyes lose their names and the
  transition is named alone, then every control is an icon. Each keeps its
  accessible name and a tooltip.
- While studio mode is on, one row under the Preview and the Program holds the
  canvas choice, what each canvas shows, Swap, the transition's button and
  Transition. Out of studio mode there is no such row.
- The Program is one panel, as wide as the Preview and laid out like it, with
  the wells of both canvases.
- The transition's settings float over the canvases by their button, and take
  the focus. Escape and a press elsewhere close them; a number being typed is
  then taken, as when its field is left.
- What takes the arrow keys, the canvas choice and the settings, is drawn
  beside the stage and not in it: the stage binds the arrows to moving the
  selected source, and a key binding comes before the keys of a control.

## Consequences

- The preview's panel starts at the height of the panels beside it, and the
  canvases have the room of the row.
- The transition's button moves from the header to the row under the canvases
  when studio mode turns on. It is one Tab stop in both places.

## Alternatives considered

- **Everything in the header in studio mode too.** The Preview has half the
  width then; the commands do not fit.
- **The preview switches on the canvases themselves.** The PC canvas takes the
  pointer for moving sources, and a switch there would cover the picture.

## Verification

`studio_tests.rs`, `studio/transition_panel_tests.rs` (the keyboard, a selected
source that stays in place, a press elsewhere), `studio/program_view_tests.rs`
and `studio/controls.rs` at the smallest window and at 1920 x 1080. Looked at on
Linux in a virtual screen, in English and French. Not looked at on Windows or
macOS.
