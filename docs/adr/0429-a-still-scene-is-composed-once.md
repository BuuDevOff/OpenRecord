# ADR-0429: The picture of a still scene is sent again, not composed again

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (GPU frames are never written once published),
  ADR-0061 section 14 (the program canvas), ADR-0127 (filters), ADR-0180 (the
  virtual camera), ADR-0198 (kept filtered copies), ADR-0260 (fades and
  wipes), ADR-0418 (the time of a slot).
- **Code:** `crates/application/src/services/program_canvas/still.rs`,
  `mix.rs`; `crates/compositor/src/filters/cache.rs`.
- **Tests:** `program_canvas/still_tests.rs`, `edit_tests.rs`; the tests of
  `cache.rs`.
- **Supersedes / superseded by:** none. It changes one consequence of ADR-0061
  section 14: a still scene still gives a frame per slot, no longer a
  composition per slot.

## Context

The program canvas filters and composes the scene on every slot. A scene of
images, texts or a window where nothing moves costs the same graphics work,
60 times a second, as one that moves, and gives the same pixels each time.

## Decision

- The canvas keeps the last picture with everything it was made of: the scene
  laid out (every property of every layer, their order, the background), the
  filters of each layer, and the frames of the sources, mask images included.
  While all of it is the same, the picture is sent again with the time of the
  new slot, and neither filters nor composition run.
- Two frames are the same when they are the same memory, read with the same
  format, size, row pitch and colour space. Pixels are never compared. A
  published frame is never written, and the canvas holds the frames it
  compares with, so their memory cannot come back with other pixels. A source
  that delivers a new frame of the same pixels is composed.
- Never kept: a frame of a fade or a wipe, a scene under a stinger frame, a
  picture drawn as a cut because the mix failed, one drawn unfiltered because
  a filter failed, and a composition that failed.
- A filter says whether it depends on the time. None does today; the list is
  matched in full, so a new filter does not compile before it says so.
- A picture is sent again for one second at most, then composed anew. Only
  composing tells that the graphics device is gone, and the virtual camera
  makes its canvas again when it falls silent.
- The kept picture and frames are let go before another picture is composed,
  so no pool needs one more texture.
- When only part of a scene moves, the filtered copy of a texture that did not
  change is kept as ADR-0198 keeps those of CPU frames. It is let go before a
  call that no longer has that texture filters anything.
- What is held on the graphics card for something past is let go: the filter
  textures of ADR-0127 after 120 calls without their size, all of them once no
  layer has a filter, the canvases of a fade once it has ended, and a texture
  registered with NVENC (ADR-0018) after 600 pictures without it.

## Consequences

- A still scene costs one composition a second instead of one per slot. A
  scene with a source that moves costs what it did.
- The encoders get the same texture several times in a row, as they already
  did when the pacer repeated a frame.
- A composer must give the picture of the scene it was handed. One that gives
  back an earlier picture, to read it back later, cannot be used with this.
- What is encoded is unchanged: a frame per slot, each with its own time.
