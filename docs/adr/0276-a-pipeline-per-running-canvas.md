# ADR-0276: A program pipeline per running canvas

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.5, 5.6, 5.8 and 9.4b; ADR-0061 (the program
  canvas), ADR-0090 (Record and Go Live on one encoder), ADR-0130
  (canvas sets and the canvas plan), ADR-0178 (stream profiles),
  ADR-0191 (one file per recorded canvas), ADR-0194 (one capture per
  source for the studio views), ADR-0258 (Instant Delay).
- **Supersedes / superseded by:** none

## Context

ADR-0130 gave the app a canvas set (PC, Mobile, Dual, Custom) and a
canvas plan that says which canvases run, which encoder sessions they
feed and which captures they need, over fakes. The running pipeline
still composed one canvas: the program, at the first enabled canvas of
the set. Record refused the Mobile canvas, and every destination got
the program whatever canvas its stream profile named (ADR-0178).

`ProgramOutputs` drives one pipeline (one capture source, one encoder)
and one stream; `StreamingService` runs one session with one status
hub. A capture shared through `SharedCapturePort` is shared only by
opens at the same frame rate, so a PC canvas at 60 fps and a Mobile
canvas at 30 fps would open a source twice, which a camera refuses.

## Decision

1. **The primary canvas keeps the program.** The first enabled canvas
   of the set is the *primary* canvas; the program the app always built,
   with its `ProgramOutputs`, composes it. `CanvasPipelines` keeps it and
   gives every other enabled canvas outputs of its own, over a launcher
   the composition root makes for that canvas (its own scene, size,
   frame rate and encoder). The outputs are made when an output first
   asks for the canvas, and launch nothing until a recording or a stream
   starts on them: a canvas that nothing reads draws, captures and
   encodes nothing. An idle canvas whose mode changed gets a new
   launcher; a busy one is kept until it is idle.
2. **Refused, never moved.** A canvas that is gone or turned off is
   refused (`CanvasRefusal`), as the canvas plan refuses an output routed
   to it. When the launcher factory makes nothing for a canvas, the
   build composes one canvas only (`NotComposed`): destinations then
   stay on the program, as before this decision.
3. **Each destination streams its canvas.** At a Go Live start,
   `CanvasStreams` reads each destination's canvas from its profile on
   the saved set (automatic: the Mobile canvas for a vertical platform)
   and routes the destinations through the canvas plan with one profile
   per canvas, so **each running canvas has one encoder session**,
   whatever the number of its destinations: its bitrate is the lowest
   its destinations ask for, and each destination's codec is checked
   against that canvas's encoder. The primary canvas's destinations are
   streamed by `LiveService` as before; each other canvas streams
   through a `StreamingService` of its own (made at startup, one per
   canvas that may run beside the primary one; they start no thread).
   `CanvasStatuses` reads the statuses of every canvas together for the
   interface. A retry, a stop or a start of one destination goes to the
   canvas streaming it.
4. **All or nothing per pipeline.** A canvas whose pipeline cannot start
   fails the whole start with a sentence naming the canvas; streams
   already started are stopped. A destination whose profile names a
   canvas that is gone or off fails alone, as not configured.
5. **Instant Delay and the relay keep one stream.** While a delay is
   set, every destination is streamed from the program, delayed: no
   destination may be sent the present while the user asked for a
   delay. Through a relay the canvases are not read: the relay forwards
   one stream.
6. **One capture per source across canvases.** `CanvasCapturePort`
   raises every open to the frame rate of the fastest enabled canvas
   before it reaches a `SharedCapturePort`, so every canvas showing a
   source reads one session, opened once; a slower canvas takes the
   newest frame on each of its slots. In the app this port carries the
   display and window captures of the program and of every canvas beside
   it. Cameras and capture cards do not go through it: every canvas
   draws them from the app's one table of device sessions (ADR-0271),
   one session per device and mode, so a camera two canvases show is
   opened once whatever their frame rates. In `SharedCaptures`, a video
   device is never reopened at a lower rate, and is closed before it is
   opened again faster (opened again at its former rate when that
   fails). **Amended 2026-12-28:** a display source that keeps a region
   (ADR-0196) goes through `CanvasRegionPort`, which does the same for
   each region; before, every canvas captured the region for itself. The
   previews share theirs through `SharedRegionPort`.
7. **Recording another canvas.** The Record launcher records a canvas
   other than the primary one on that canvas's outputs (ADR-0191 already
   drives one file per canvas, so "both canvases" writes two files from
   one start); without the canvases wired, or on a build that composes
   one canvas, it still refuses it.
8. **On Windows, beside the program on its device.** The desktop app
   makes each other canvas's launcher *beside* the program: a
   `WindowsProgram` on the program's NVIDIA device, with its scene
   source, audio engine and capture port, at that canvas's size, frame
   rate and colour, composing the Program studio mode puts on air on the
   studio canvas of its mode, as the program does (ADR-0273: the Mobile
   Program for a Mobile canvas, the PC Program for any other). A canvas
   beside the program never falls back to capturing the
   primary display: with no scene on air on it, it does not start, and
   says so. Without NVENC the program composes no scene, so no canvas
   is made beside it and every output stays on the program. The program
   is probed at the first start that asks for another canvas, not at
   startup.

## Consequences

- Dual streaming works without a second application or a second
  capture of the same display: one capture, two compositions, two
  encoders.
- Two hardware encoder sessions run while both canvases stream or
  record; their cost on the GPU is not measured yet.
- The Instant Delay rule keeps a delayed stream on one canvas. A delay
  per canvas needs a packet store per canvas.
- The upload estimate and the stream health read the program's stream
  only. **Amended 2026-12-23:** both count the stream of every canvas.
- A canvas beside the program takes engine taps of its own for its
  sound, as a second program pipeline does: at most 16 each. The app
  asks the engine for that many for every canvas a set may hold, and one
  for the monitor output, so no canvas is left without sound.
- The program's display and window captures go through one port for
  the whole session, opened at the fastest enabled canvas's rate even
  while only the program runs.
- The Stats panel's frame times are fed by every composing canvas
  together; they are not told apart per canvas yet.

## Verified since

On 2026-12-28, with NVENC on an RTX 3090 Ti, through the launcher the app
makes and without sound (`apps/desktop/src/recording/canvases_live.rs`,
run by hand in a debug build):

- both canvases recorded at once at 1920 × 1080 and 1080 × 1920; ffmpeg
  decoded every frame of both files;
- one capture for the two, for a whole display, at two frame rates, and
  for a region of it;
- one encoder session and no extra picture composed when one canvas is
  recorded, whichever it is, and two sessions for both, each closed once;
- a fade, a wipe and a stinger on both canvases, decoded and compared with
  the CPU reference.

## Not verified

What follows was written before those runs.


The second canvas on NVENC or any hardware encoder, frames of a real
GPU capture shared between two compositions, a real camera, a real
server, and the second canvas's sound are not run by any test: the
tests use fake launchers and encoders, rav1e on paced CPU patterns,
the WARP device for planning, and fakes of the stream transport. No
test launches a canvas beside the program: that path runs on NVENC
only. The program's own display captures now go through the shared
port at every start, which no test runs on a real display either.
