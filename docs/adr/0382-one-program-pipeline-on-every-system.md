# ADR-0382: One program pipeline on every system

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (frames that stay on the GPU), ADR-0061 (the program
  pipeline), ADR-0324 (encoders in the app), ADR-0330 (an encoder reads the
  composed textures).
- **Code:** `apps/desktop/src/recording/graphics.rs`,
  `apps/desktop/src/recording/display.rs`,
  `apps/desktop/src/recording/system.rs` and the folders beside them.
- **Supersedes / superseded by:** none. Older ADRs that name
  `recording/windows` mean what is now `recording/system`, and
  `WindowsProgram` is now `SystemProgram`.

## Context

What records and streams the program was written for Windows and compiled only
there. Linux and macOS opened the window and answered that recording was not
available. Little of that code needs Windows: the scenes, the canvases, the
clips, the studio, the choice of an encoder and its fallbacks only name a
device, a compositor, an encoder and a capture port.

A second pipeline for the other systems would have to be kept equal to the
first one by hand.

## Decision

1. **The pipeline is one module**, `recording/system`, compiled on the three
   systems. It holds no name of a system's own interface.
2. **`recording/graphics`** gives it the device, the compositor, the read back
   and the system's encoder under the same names everywhere. On Windows they
   are Direct3D 11 and Media Foundation, unchanged. Elsewhere they are the
   adapters of Linux and macOS.
3. **`recording/display`** gives it the capture of displays and windows in the
   same way.
4. **Off Windows, pictures cross in CPU memory** between the capture, the
   compositor and the encoder. No encoder there reads a composed texture yet
   (`ENCODER_READS_TEXTURES`).
5. **The tests go with the pipeline.** A test runs on every system unless it
   names an interface of Windows.

## Consequences

- A change of the pipeline reaches the three systems at once, and CI runs its
  tests on each.
- Copies through CPU memory cost time and memory that Windows does not pay. No
  figure measured on Windows holds for Linux or macOS.
- What a system lacks is said by its adapter, in one place.

## Alternatives considered

- **A pipeline per system:** faster on each in time, three times the behaviour
  to keep equal. Refused.
- **One graphics library for all, Windows included:** would give up the path
  with no copy that ADR-0330 measured. Refused.

## Verification

- The tests of `apps/desktop` on Windows, Linux and macOS in CI.
- The desktop session workflow opens the app and records on each system.
