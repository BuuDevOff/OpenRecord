# ADR-0403: A frame that comes late takes the next free slot

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0012 (frame pacing), ADR-0050 (allocation-free hot path),
  ADR-0132 (live counters), ADR-0382 (one program pipeline on every system).
- **Code:** `crates/application/src/services/canvas_loop.rs`.
- **Tests:** its unit tests, and `canvas_loop/pacing_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

The canvas repeats its last picture once a slot has been over for a grace
period. A captured frame that came after that was dropped, as its slot was
filled. When every frame takes longer than the grace period to arrive, every
frame is dropped: on Linux without a graphics card, scenes composed on the
processor at 1080p gave a recording of 8 seconds that showed its first
picture only (48 frames captured, 47 dropped, 476 repeats). Nothing in it
depends on the system: a slow or busy computer on Windows can do the same. A
last change before a source goes quiet could also never be shown.

## Decision

A frame newer than the last one kept, whose slot was filled by a repeat, is
given the next free slot. It waits there like any pending frame, until that
slot is over: a newer frame replaces it, and late frames that come together
cannot fill slots before their time. A frame older than the last one kept,
or of the same slot, is dropped as before.

## Consequences

- The picture moves at the rate the computer can compose, late by the time
  it takes, instead of standing still.
- That delay is not taken from the sound, which stays on time.
- `frames_late` counts dropped frames only, as `frames_lost` needs.
- Frames that arrive in time are placed as before.
