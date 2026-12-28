# ADR-0392: Clips of the Mobile canvas

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.2d; ADR-0121 (replay buffer), ADR-0276 (one
  pipeline per canvas), ADR-0364 (clips without recording), ADR-0389 (clips by
  game).
- **Code:** `crates/application/src/services/clip_canvases.rs` and
  `clip_keeper.rs`; `ReplaySaver::save_clips` in
  `apps/desktop/src/recording/replay.rs`;
  `crates/ui/src/views/settings/recording/clip_canvases.rs`.

## Context

The replay buffer is fed by the program's canvas alone. A person who posts
clips on a phone network wants the Mobile canvas, framed as they set it.

## Decision

1. **The user chooses the canvas of clips:** PC, Mobile or both. PC is the
   default, and costs what clips cost before.
2. **The Mobile canvas is clipped on its own pipeline**, the one a recording or
   a stream of that canvas uses, with a replay buffer of its own. It is made
   the first time it is asked for, and its memory is given back when it is no
   longer.
3. **One press saves both**, in two files, taken one right after the other
   before either is written: they end together, and each starts on its own
   keyframe. The Mobile one ends in `.mobile` before its extension. A canvas
   that holds nothing is left out; one that fails is told, and the other is
   kept.
4. **The Mobile canvas shows its scene**, never the full-screen game, which is
   wide.
5. **When the Mobile canvas is off**, its clips wait and say why. When it is
   the only canvas on, it is the program, and is clipped as such.

## Alternatives considered

- **Crop the PC clip when it is saved:** no second encoder, but the picture is
  encoded again and is not the layout the user made.
- **A second buffer always:** twice the memory and an encoder for everyone.

## Consequences

- Both canvases take twice the memory chosen for clips and a second encoder.
- A save copies the whole window of each canvas into memory before it writes,
  so saving both takes that memory twice for a moment.
- Tested over fake encoders. Not run with a real one, so the cost of the
  second encoder during a game is not known.
