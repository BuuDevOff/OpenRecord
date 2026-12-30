# ADR-0439: A display is drawn from the frame Windows gives

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0008, ADR-0017 (surface lifetime), ADR-0355 (captures
  stay on the shared device), ADR-0359 (the frames an input holds).
- **Code:** `crates/capture/src/windows/gpu_delivery.rs`, `session.rs`;
  `PooledTexture::lent` in `crates/gpu/src/d3d11/pool.rs`; `Newest::lay_by` in
  `crates/application/src/services/scene_sources/inputs/newest.rs`.
- **Tests:** `frames_held_stay_as_they_were_and_the_capture_goes_on` in
  `crates/capture/tests/wgc_gpu_live.rs` (needs a desktop session);
  `a_drawn_frame_goes_as_soon_as_a_newer_one_comes`.

## Context

Windows.Graphics.Capture draws a display into buffers of its own, two of
them. Each frame was copied at once into one of five textures of ours, so
that the buffer could be given back. For a 1920×1080 display that is
16 MiB of buffers and 40 MiB of copies, and one copy per frame.

## Decision

1. The frames of a whole display in standard range are lent: what is
   delivered is the buffer of Windows, given back when the last clone of the
   frame is dropped.
2. Three frames may be out at once: the one drawn and the two that wait for
   a tick (ADR-0359). The session has four buffers, so Windows always has one
   to draw into. A frame that comes while three are out is copied, as before;
   nothing is dropped for it.
3. A frame that is drawn goes back as soon as a newer one comes, not at the next
   tick: until then it is laid by, and drawn again if nothing else came. The
   commands that read it are sent to the graphics card before that.
4. A window, a part of a display and an HDR display are still copied: their
   content is not the whole buffer, or is converted.

## Consequences

- The pool of copies is not made as long as at most three frames are held. Without
  point 3 a fourth was often held for a moment: two copies were made and kept,
  16.4 MiB more on a 1920×1080 display (101.9 against 85.5 MiB for the whole
  application on a GeForce RTX 3090 Ti).
- With two frames lent at most, frames are copied again: three is the least.
- A frame that is held keeps its picture: Windows does not write to a buffer
  that was not given back. ADR-0017 forbade keeping a surface after its frame
  is given back, which still holds.
- A frame held after its session ended keeps the buffer alive.
