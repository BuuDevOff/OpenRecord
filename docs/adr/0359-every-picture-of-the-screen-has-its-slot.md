# ADR-0359: Every picture of the screen has its slot in the recording

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13; ADR-0008 (display capture), ADR-0017 (frames
  on the graphics card), ADR-0050 and ADR-0061 (the canvas's grid, the
  program canvas), ADR-0194 (shared captures).
- **Code:** `crates/capture/src/windows/mod.rs` (`shortest_wait`),
  `crates/application/src/services/scene_sources/inputs/newest.rs`.
- **Tests:** `no_screen_is_captured_slower_than_the_canvas_or_than_it_refreshes`,
  `newest_tests.rs`; `tools/bench/compare`.
- **Supersedes / superseded by:** changes how ADR-0008 sets
  `MinUpdateInterval`.

## Context

A recording at 60 frames a second of a video at 60 had pictures drawn
twice, while its log counted no repeat: the canvas composed on every slot,
but with the picture of the slot before. The capture alone was measured on
a computer whose main screen runs at 100 Hz, the video being on another
one at 60 Hz. There were two causes.

1. Windows was asked for at most one frame every 16.67 ms
   (`MinUpdateInterval`). It gives frames on the refreshes of its
   compositor, here every 10 ms, and passes over those that come too soon:
   it gave one every 20 ms, 50 a second.
2. Asked for more, it gave the 60, at intervals of 10, 20 and 20 ms. The
   canvas took the newest at each slot. Two could come between two slots
   and none before the next: one was never drawn, and the other was drawn
   twice. Depending on where the slots fell, that was none of the pictures
   or up to one in three.

## Decision

1. Windows is asked for a wait of half a frame. Rounded up to a refresh, it
   is no longer than a frame, or it is one refresh.
2. An input that follows a capture keeps the last two frames that came,
   when they were captured more than 0.55 of a slot apart. The older is
   drawn at this slot and the newer at the next. Closer ones come from a
   source about twice as fast as the canvas, or faster: the newest is
   drawn, as before.

## Consequences

- A picture can be drawn one slot later than before, 16.7 ms at 60 frames
  a second. The sound is not moved.
- A source that changes faster than the canvas is copied more often than
  before: up to about twice per slot on screens that refresh fast enough.
- Measured with a clip at 60 on a display at 60 Hz: 23 to 28 repeated
  pictures of about 2870 became 1 or 2. It costs about 0.4 % of a core,
  18 MiB of memory and 26 MiB of video memory.
- An input holds up to three textures of the capture's pool of five.
- A capture through Desktop Duplication, on Windows builds without
  Windows.Graphics.Capture, has the second change only.

## Alternatives considered

- **Ask for no wait at all.** A game at 240 frames a second would be
  copied 240 times a second for a recording at 60.
- **Match the wait to the refresh rate.** The compositor's rate is not the
  one of the display captured, as here, and changes with what is shown.
- **Draw by capture time, one frame late.** It gives the same pictures on a
  regular source and needs a clock per source; the two kept frames do not.
