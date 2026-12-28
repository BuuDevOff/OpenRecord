# ADR-0411: No stream without a scene, and an empty scene is black

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5; ADR-0061 section 14 and ADR-0321 (the
  display captured until the scene holds a source), ADR-0072 (Go Live),
  ADR-0273 (the Program of each canvas), ADR-0276 (canvases beside the
  program), ADR-0364 (joining a running pipeline).
- **Code:** `apps/desktop/src/recording/system.rs`,
  `crates/application/src/services/live.rs`,
  `crates/application/src/services/recorder.rs`.

## Context

The program captured the primary display while the scene on air held no
source. Someone who made an empty scene and went live streamed their whole
screen without choosing to. A recording was wrong in the same way. The owner
asked for no stream without a scene, and a black picture for a scene without
a source.

## Decision

- A scene on air is always composed. Without a source it is black, on every
  canvas and with every encoder, and Record says that the recording is black.
  Its first source is drawn as soon as it is added.
- Go Live does not start without a scene on air, whoever asks for it and
  through a relay too. Its button says to add a scene first.
- The program refuses to open for a stream without a scene, and a stream does
  not join a program that shows the display.
- Record does not start without a scene either, and its button says the same
  (owner's answer, 2026-12-28). Clips are not concerned: kept ready before
  there is a scene, they show the display, and a recording or a stream that
  starts after opens a program of its own on the scene.
- A canvas beside the program starts with an empty scene, in black, and is
  still refused without a scene.

This replaces the display fallback of ADR-0061 section 14 and ADR-0321 for a
scene without a source.

## Consequences

- The display is never streamed or recorded unless a source shows it. The one
  exception is a computer that can compose no scene at all: there the program
  shows the display, as Settings and the Record hint say.
- A stream that runs goes on in black when its last scene is removed.
- Someone who records an empty scene by mistake gets a black file instead of
  their display; the note under Record says so while it runs.
