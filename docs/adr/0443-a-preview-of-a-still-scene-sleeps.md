# ADR-0443: A preview of a still scene sleeps

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0030 (the preview), ADR-0358 (ticks shared by the
  previews), ADR-0359 (the frames an input holds), ADR-0372 (its rate).
- **Code:** `wait` in `crates/application/src/services/program_preview.rs`,
  `Inputs::only_wait_for_frames`, `Newest::tell`.
- **Tests:** `a_preview_at_rest_draws_the_next_frame_and_sees_its_window_close`,
  `a_reader_is_told_of_the_frames_that_come_after_it_asked`.

## Context

A preview drew nothing while its scene did not change, but woke at every tick to
find that out: 60 times a second for each canvas on screen, on a display where
nothing moves. Such a display still sends a few frames a second.

## Decision

1. After 3 ticks in a row with nothing to draw, a preview whose sources are only
   images, colors, displays and windows rests: it waits for a frame, an edit of the
   scenes or 100 ms, whichever comes first.
2. A frame that comes ends the rest. It is drawn at the next shared tick, as it
   would have been.
3. A scene with a source that changes with time (video, slideshow, camera, chat,
   page, plugin, network) never rests.

## Consequences

- A closed window, a lost device, a Reconnect or a new size of the preview is seen
  up to 100 ms after a rest began to wait, instead of one tick.
- The program canvas of a recording or a stream is unchanged: it composes a frame
  at every slot.
