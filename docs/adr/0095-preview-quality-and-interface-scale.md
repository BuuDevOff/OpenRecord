# ADR-0095: Preview quality, and why the interface scale follows the system

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.8 (display settings) and 11.2c; ADR-0028
  (program preview of the active scene), ADR-0034 (the preview stops while
  its canvas cannot be seen), ADR-0041 (workspace layout and its
  persistence).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0161 (an interface scale of Open Record's own,
  which this ADR left for a later decision, and the preview quality kept
  in the preferences instead of for the session only).

## Context

`TASK.md` 11.8 asks for display settings covering themes, layout, preview
quality, UI scaling and animation preferences. Themes, the glass settings,
layout presets and the Motion choice (Full or Reduced) exist (11.8a to
11.8e). Two parts are missing: preview quality and UI scaling.

ADR-0028 draws the program preview at the PC canvas well's size in
physical pixels. On a 4K display at 200 % the well can be well over three
million pixels, all composited, converted and uploaded for every preview
frame, although the preview is only a monitor: recordings, streams and
the program output do not depend on it.

GPUI 0.3.0 has no production API that scales a whole window's interface:
`Window::set_scale_factor` exists only with `test-support`, and
`Window::set_rem_size` scales only sizes given in rems, while Open Record
sizes every element in logical pixels through `tokens::px`. GPUI already
follows the display scale the system sets for each monitor.

## Decision

**Preview quality.** `crates/ui` gains `PreviewQuality`, Full (default),
Balanced and Low, which ask the program preview for 1, 3/4 and 1/2 of the
well's physical size on each side (all, about 56 % and 25 % of its
pixels). The preview stage multiplies the display scale by that share
when it measures the well; the existing resize path (`ProgramPreview::start`
called again with the new size at the next poll) does the rest, and GPUI
scales the frame up to fill the well. Overlays and pointer hit-testing use
the program canvas's size, never the frame's, so they are unchanged. No
port changes.

The choice is made on Settings > Appearance > Display ("Preview quality")
and kept in a GPUI global for the session. It is not saved yet: the
fields that would hold it (`DisplayPreferences` in
`ports::workspace`, or `AppearancePreferences` in `ports::preferences`)
are port items `crates/ui` already builds, which this change does not
touch. The row's caption says the choice resets on restart.

**Interface scale.** No scale control is added. The interface follows the
system's display scale through GPUI. A scale of its own would need every
size routed through one factor, including the layout rules that fit the
rails and the preview to measured sizes (ADR-0041), and is left for a
later decision.

## Consequences

- A lower quality reduces the pixels the preview draws and uploads; how
  much GPU time it saves has not been measured, and how the upscaled
  preview looks has not been checked on screen.
- Keeping the choice across sessions needs one optional field, proposed
  as `display.preview_quality` (`"full"`, `"balanced"` or `"low"`, missing
  reads as full) in `workspace.json`, with `DisplayPreferences` gaining
  `preview_quality` and the struct literal in
  `crates/ui/tests/pointer_light.rs` updated. That is a change to a port
  item the UI uses, so it waits for the owner.
- An interface scale of the app's own remains open; until then the system
  display scale is the way to make the interface larger.
