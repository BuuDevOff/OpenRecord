# ADR-0041: The Production workspace layout and its persistence

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.4, 11.5, 11.8 and 11.10; ADR-0002 (hexagonal
  architecture), ADR-0014 (per-user config directory), ADR-0040
  (headless UI tests); `docs/design/visual-direction.md`, "Production
  workspace".
- **Supersedes / superseded by:** none

## Context

The Production tab had fixed proportions: a 232 px scenes rail, a 296 px
channels rail, a mixer under the preview that could only fold, nothing
saved between sessions. `TASK.md` 11.5 asks for resizable splits,
panels that hide, saved and reset layouts and an in-window fullscreen
preview; 11.4 for a mixer docked under the preview or on the right; 11.8
for the layout to be part of the display settings and kept.

The preview is what the user watches while live. Whatever the user
drags, it must keep most of the window. The tab also redraws with every
preview frame, so the layout must not add work to that frame, and a
drag must not write the disk on every pointer move.

## Decision

**A port and a file.** The application layer gains
`ports::workspace::WorkspaceStore` with `load` and `save` of a
`WorkspaceState`:

- `layout`: the widths of the left and right rails, the mixer's height,
  which panels are folded (left rail, right rail, mixer), the mixer's
  dock (`Bottom` or `Right`) and whether only the preview is shown;
- `saved`: named layouts, at most 8, names of 1 to 64 characters with no
  control character;
- `display`: how much the interface moves, `Full` or `Reduced`
  (Settings > Appearance; empty until version 2, see below).

Sizes are whole logical pixels (`u16`), rails 200 to 360, the mixer 120
to 2160. `load` answers from memory; `save` writes and syncs the disk, so
the UI calls it on the background executor. The UI depends on the port
only; `apps/desktop` wires the adapter, and `UiServices::in_memory()`
keeps an in-memory store, so the architecture check still holds.

`openrecord-storage` stores it in `workspace.json` in the per-user
config directory, format `openrecord.workspace` version 2, written
atomically (a temporary file, synced, renamed) as the other files of
that directory. Version 2 adds `display.motion`; a version 1 file, whose
`display` was empty, reads as full motion and is rewritten as version 2
by the next save. The file is read once, when the app starts. A file
that is corrupt or of a version this build does not read is not read:
the layout starts from the
defaults, a warning names the file and the reason (never the path), and
the file is left as it is until the user changes the layout, so a newer
version's file survives a session of an older build. A missing file is
the defaults, with no warning. As with the preferences, a debug UI
variable keeps the layout in memory.

**Saved once the user stops.** A change of the layout is saved 400 ms
after the last one, on the background executor, as the shell saves the
preferences: a drag of any length writes the file once. A change still
waiting is saved on the UI thread when the view goes away or the app
quits.

**The layout asked for, fitted at each draw.** The view keeps what the
user asked for and fits it to the room the window gives each time it is
drawn (`views/production/workspace/model.rs`, pure and tested for every
width from 960 to 3840 px in steps of 8, every panel combination and
both docks). What a narrow window takes away is never written back: a
wider window brings the panels back as they were.

- **The preview keeps the most room.** From 1280 px of room up, the
  rails and their gaps take at most 40 % of the width; under it they
  take at most 512 px (40 % of 1280, so the limit never jumps) and never
  so much that the preview drops under 480 px.
- **Rails** are 200 to 360 px. When those asked for do not fit, both
  shrink in proportion to what each has above 200; when two rails of
  200 px do not fit, the right rail is not shown, then the left one.
  At the smallest window (960 px, 926 px of room) the defaults become
  205.5 and 216.5 px around a 480 px preview; at 1440 px they stay 232
  and 296.
- **The mixer** is 120 px high up to half its column: the preview's
  column when docked under it, the right rail when docked on the right,
  where it goes with that rail.
- **Preview only** shows the preview alone, in the whole room; the
  transport bar stays, with the button that leaves it.

**Splitters.** A splitter is the 12 px gap between two parts
(`components/splitter.rs`): the pointer drags it, Tab reaches it, the
arrows move it by 8 px, Shift and an arrow by 32 px, Home puts back the
default; it is an accessible splitter with its value, limits and
orientation. A drag follows the pointer's position from the press, not
the sum of its moves, so nothing drifts. It does not use GPUI's drag and
drop: an active GPUI drag redraws the whole window on every pointer move
and bypasses every view cache. The splitter registers window-level
pointer listeners while its drag runs, the pattern of the stage's
overlay, and the press does not move the focus, which would also redraw
every view.

**Controls.** The transport bar ends with four icon buttons: the left
rail, the right rail, preview only (Ctrl+Shift+F, Cmd+Shift+F on macOS)
and the layout menu (reset the layout, save it as "Layout N", show a
saved one, show or hide each rail, move the mixer). Under 1200 px of
window, where the transport bar is compact, only preview only and the
menu stay. Escape closes the menu, else leaves preview only, else closes
the open drawer. The mixer's header has a dock button. Saving a ninth
layout replaces the oldest.

**Cached embeds.** The scenes rail and the stage are embedded with
GPUI's `Entity::cached` at the sizes the layout gives them: a frame that
does not notify them reuses what they drew. The stage is embedded
through a small host view so that `stage/` does not change. The layout
buttons are a cached view of their own, of a fixed size, notified only
when the layout changes: built in the Production view's render, their
icons, tooltips and listeners would be rebuilt with every preview
frame. A cached
view no longer hears of changes that only re-render its parent, so the
Production view now notifies the stage when the shell changes (the
stage's gate then expects the frame that follows; without it, a hidden
tab would look hidden after 500 ms) and the scenes rail when the
appearance changes.

## Consequences

- One new preview frame no longer renders the scenes rail (it rendered
  once per frame before). The Production view and the shell still render
  with every preview frame: GPUI re-renders every view above a notified
  one. Measured headless (`docs/benchmarks.md`, "The Production
  workspace with cached views"): the Production view's render allocates
  153 times instead of 145, a change of the shell 648 times instead of
  695 for the whole window, and a 2 s splitter drag writes the store
  once.
- The UI never reads the disk for the layout; it writes it once per
  burst of changes, off the UI thread.
- Saved layouts cannot be renamed or deleted from the UI yet; a ninth
  replaces the oldest.
- Detachable windows (`TASK.md` 11.5) are not part of this decision.
- The look of the splitters and of preview only has not been checked in
  a real window yet; the headless tests check geometry and behaviour.

## Alternatives considered

- **Keep the layout in `preferences.json`.** The preferences are the
  shell's appearance and are saved by the shell; mixing a view's layout
  into them would couple the two saves, and a corrupt layout would
  reset the appearance. A separate file is reset on its own.
- **GPUI's drag and drop for the splitters.** Simplest, but every pointer
  move would redraw every view of the window, cached or not.
- **Write the clamped sizes back.** Simpler state, but making the window
  narrow once would shrink the saved layout for good.
