# ADR-0438: A preview picture redraws the preview only

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0040 (cached views), ADR-0041 (gates), ADR-0358 (idle cost).
- **Code:** `crates/ui/src/views/kept.rs`, `production/layout.rs`, `shell.rs`.

## Context

GPUI marks every ancestor of a view that changed, and draws them again.
The preview changes at each new picture and the meters with it. What the
Production tab and the shell draw themselves, the title bar, the channels,
the mixer's header and the transport bar, was therefore laid out and painted
again for each picture, though nothing in it had changed.

## Decision

1. Those four parts are views of their own, embedded from GPUI's cache
   (`views/kept.rs`). A part is drawn again when its owner is notified, when
   an entity it was told of changes, when the language or the shortcuts
   change, or when something inside it changes.
2. GPUI draws the cached views inside a part again with it. The mixer's
   strips and the library stay outside the kept parts, with caches of their
   own.
3. A capture that is still opening is not opened again when only the
   drawing rate changes.
4. Each panel replaces its own place in the pointer light's list, which is
   no longer emptied when the tab is drawn: a panel that is not drawn again
   still catches the light.
5. GPUI does not keep the window control areas of a cached view. The shell
   marks those of the title bar itself, in every frame, around the kept bar
   (`title_bar::with_system_areas`).

## Consequences

- A part that reads something new must follow it, or it shows the old state
  until its owner changes. Tests hold the four parts still while the preview
  and the meters change, and check that the owner, the language and the
  shortcuts reach them.
- On the development computer, with a video on screen and nothing recorded,
  the processor use went from 13.9 and 14.4 % of one core to 10.7 and
  11.6 % (two runs of 15 s each, in turn). Two runs show the direction, not
  a published figure.
