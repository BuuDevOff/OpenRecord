# ADR-0486: Nothing wakes for a picture that says nothing new

- **Status:** Proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff
- **Related:** ADR-0474 (the preview is shown from the graphics card),
  ADR-0034 (what the user can see), ADR-0372 (a frame wakes its view),
  ADR-0431 (a window that presents less).
- **Code:** `FrameDemand`, `VSyncWake` and `begin_vsync_thread` in
  `vendor/gpui_platform_windows` (see `vendor/README.md`);
  `Shared::says_something` in
  `crates/application/src/services/program_preview.rs`; `Room` and
  `FrameWait::next_in` in `crates/ui/src/frame_wait.rs`.
- **Tests:** `a_frame_wanted_ends_the_rest_even_when_it_was_wanted_before_it`
  and `a_vsync_that_comes_at_once_counts_only_after_a_rest` in
  `vendor/gpui_platform_windows/src/vsync.rs`;
  `a_picture_shown_from_a_surface_wakes_its_view_only_when_it_tells_something`
  in `program_preview/tests.rs`; the tests of `frame_wait.rs`.
- **Supersedes / superseded by:** none.

## Context

Since ADR-0474 a preview is on screen without the window being drawn. The
window's thread was woken all the same, to find that it had nothing to do:

- at each refresh of the display, by GPUI's thread of the vertical
  synchronisation, which invalidates every window whether or not it wants
  a frame;
- by each picture of each preview, since a picture published wakes the view
  that shows it.

## Decision

1. GPUI says when a window wants a frame (`frame_waker`), for the
   platforms that stop drawing idle windows. Its Windows platform now
   listens: the thread of the vertical synchronisation rests until a window
   wants a frame, then waits for the next synchronisation and has that
   window paint, as it did. Ten times a second it looks at every window all
   the same: for a cloaked window or a lost graphics device, which send
   nothing, and for a frame that something would want without saying so.
2. A frame published on the surface of the one before, drawn from the same
   scenes, at the same size, with the same sizes of the sources and the
   same status, wakes no view. Frames whose rows the view draws, and every
   frame while something moves, wake it as before.
3. A view whose picture is on a surface looks at its preview four times a
   second instead of thirty. What it found by looking often is told: a new
   size of the view ends the wait at once.

## Consequences

- A window that animates draws at each refresh as before.
- A preview whose view left the screen stops up to a quarter of a second
  later than before.
- The gain is on the window's thread and can only be measured with the
  window open: it is in the report of the measurements once it was.
- `vendor/` carries one more change to apply to a new GPUI version.
