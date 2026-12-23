# ADR-0321: Scenes on the software encoder, and an encode per destination that asks for one

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1f and 9.4b; ADR-0061 (the program canvas),
  ADR-0090 (Record and Go Live on one encoder), ADR-0178 (stream
  profiles), ADR-0191 (which canvases a recording records), ADR-0276 (a
  pipeline per running canvas), ADR-0292 (Settings says what the wiring
  does).
- **Supersedes / superseded by:** none. Replaces the last sentences of
  points 2 and 8 of ADR-0276 for computers without NVENC, "one encoder
  session per running canvas" of its point 3, and point 4 of ADR-0292 for
  a destination's frame rate and audio.

## Context

Without NVENC, Record and Go Live captured the primary display at 640×360
whatever the scene held, and no canvas was composed beside the program: a
recording of the Mobile canvas was refused, and every destination got the
program. rav1e in this app keeps real time at about 640×360 at 30 frames
per second (`docs/benchmarks.md`), and cannot change its rate while it
runs, so an output that starts cannot join another's encoder.

Each destination keeps a stream profile (ADR-0178), of which Go Live
applied the canvas and, on that canvas's one encoder, the lowest bitrate
and a codec check. A destination could not have its own codec, bitrate,
frame rate or audio, and the form no longer offered the last two
(ADR-0292).

## Decision

1. **The software path composes scenes.** Once the scene on air holds a
   source, it is composed by Direct3D 11 on the default adapter, or by WARP
   when there is none, exactly as the virtual camera's picture is
   (ADR-0180), and read back once per frame. The device is made at the
   first start that composes a scene, never by a probe or a status. With no
   scene on air, the program still captures the primary display.
2. **Composed whole, encoded small.** A scene is laid out on the stage
   (amended 2026-12-23, see ADR-0291: before, in the pixels of its
   canvas), and is composed at the canvas's own size; the finished
   frame is averaged down: to the canvas's own shape within the pixels of
   640×360 (360×640 for a 9:16 canvas), its sides even, one frame of every
   few so that at most 30 per second are encoded, in the canvas's own
   colour, SDR BT.709 unless another is chosen (ADR-0130).
3. **Canvases beside the program as with NVENC.** ADR-0276 holds on both
   paths: each other enabled canvas gets a pipeline of its own, on the same
   device and the same shared captures, encoded by a rav1e of its own.
4. **Record's own pipeline records the scene too.** With rav1e, Record of
   the program's canvas keeps a pipeline of its own (ADR-0090): it composes
   the same scene, shares the captures and says the same notes about
   sources that are not drawn.
5. **`ProgramFacts` says so** (`encodes_small`), and Settings with it.
6. **An encode of its own, for a destination that asks for one.** At a
   Go Live start each destination's profile is compared with its canvas's
   shared encoder (`StreamEncode::asked`): another codec that an encoder
   here makes, a frame rate below the canvas's (chosen, or the maximum
   its platform documents), audio other than the default, or a bitrate.
   Destinations of a canvas that ask for nothing share its encoder as
   before, at the lowest maximum their platforms document. A bitrate
   alone shares it too when it is the one that encoder runs at. Any other
   demand gets a pipeline of the same canvas beside the program's, one
   per different demand, through `CanvasPipelines::stream_outputs`; its
   destinations are streamed through a service of their own, at most
   eight at once beside the program's.
7. **The bitrate chosen is the bitrate streamed** on NVENC, even above
   the program's own; on rav1e it stays a limit. HEVC comes from NVENC
   when the GPU makes it, AV1 from rav1e on any computer, the canvas then
   composed on the same device and read back. The audio choice re-encodes
   each mix the destination publishes, at the nearest bitrate the AAC
   encoder has, in mono as the mean of both channels.
8. **A stream beside a recording on rav1e.** A canvas beside the program
   that records on rav1e cannot be joined, so its stream gets an encoder
   of its own instead of being refused.
9. **Not with a delay or a relay.** Every destination then streams the
   program's one encode, as ADR-0276 point 5 says.

10. **rav1e ends with the device.** A software encoder never notices that
    the device its pictures are composed on is lost: the canvas loop would
    repeat the last picture until the user stops. It refuses the next frame
    as `EncoderError::DeviceLost` (`services/bound_encoder.rs`), so a lost
    device ends the recording or the stream as ADR-0060 decides, and the
    next start makes a new one.

## Options considered

- **Compose at the encoded size.** Items are placed in canvas pixels, so
  the layout would need a scale of its own through every layer, filter and
  transition; an averaged frame is also a better small picture.
- **The CPU reference compositor.** It is not fast, and WARP is present on
  every Windows this app runs on.

## Consequences

- Two canvases on rav1e cost two software encoders: on a slow processor
  frames are dropped, and each file or stream says how many.
- Each encode of its own costs a composition and an encoder session. The
  form says so; a GPU that refuses one more session fails the start with
  the canvas's name.
- A destination's quality no longer drops to its neighbour's lowest
  bitrate once it names its own.
- The stream health, the adaptive bitrate and the replay still read the
  program's own encode only. The upload estimate counts each bitrate.

## Not verified

The path was run on WARP with colour sources and rav1e in a debug build
only: no real display, camera, window or integrated GPU was captured into
it, and its load on a computer without an NVIDIA GPU is not measured.
