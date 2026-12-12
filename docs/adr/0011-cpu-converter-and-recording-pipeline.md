# ADR-0011: CPU frame converter and the recording pipeline

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.1, 4.5, 8.1. Builds on
  [ADR-0006](0006-capture-abstraction.md),
  [ADR-0007](0007-media-clock-and-encode-loop.md),
  [ADR-0009](0009-software-av1-encoder.md) and
  [ADR-0010](0010-fragmented-mp4-muxer.md).
- **Supersedes / superseded by:** none

## Context

Capture delivers BGRA frames at the source's size (3440×1440 on the
development machine); encoders take 4:2:0 Y'CbCr at the output size. A
first recording needs a stage between them, and a use case that wires
capture, that stage, the encoder and the muxer into a file with a clean
start and stop.

The target compositor is a GPU scene graph (`TASK.md` section 4): many
sources, transforms, filters, zero-copy interop. That is weeks of work and
needs its own decision on wgpu and per-OS texture sharing. The old
`CompositorPort` stub took no parameters and described none of it.

## Decision

### `FrameConverter` port and `CpuConverter`

The application layer gets a narrow port for what a one-source recording
needs, `FrameConverter`: given a captured frame, return a frame on the
canvas (`CanvasFormat`: size, pixel format, color space). It replaces the
unused `CompositorPort` stub. The scene compositor will be a separate,
richer port.

`openrecord-compositor` implements it on the CPU (`CpuConverter`), as the
bounded fallback that runs everywhere and in CI:

- Input BGRA or RGBA CPU frames, honouring the stride. Output I420 or NV12
  at the canvas size.
- The source is fitted to the canvas keeping its aspect ratio, centered,
  with even size and offsets; the bars are black (Y 16, Cb/Cr 128).
- Downscaling is an area average (box filter), which avoids the aliasing
  of nearest-neighbour on text; upscaling repeats source pixels.
- Limited range only, BT.709 or BT.601 matrices, 16-bit fixed-point
  coefficients whose chroma rows sum to zero so grays stay neutral.
  Chroma is computed from the 2×2 average of the scaled R'G'B'. Sources
  are treated as gamma-encoded R'G'B', as video pipelines do.
- Full range, other matrices, GPU frames and odd canvas sizes are refused
  instead of approximated.

### Recording use case

`Recording::start` opens the encoder, the container writer and the
capture session, spawns two threads, then starts capturing:

```
capture backend ──frames (bounded, drop newest)──▶ encode thread
  (convert + encode, never drops packets) ──packets (bounded)──▶ mux thread
  ──▶ MuxSink (file)
```

- `ConvertingVideoSession` converts on the encode thread. When the
  encoder answers `EncoderBusy`, it keeps the converted frame so the
  retry does not convert again.
- The mux loop writes every packet and finishes the container when the
  packet stream closes. On cancellation it still finishes the container
  so complete fragments stay readable.
- The capture port contract now states that `stop` closes the frame
  stream: the receiver disconnects once the queued frames are drained.
  Backends release their sender explicitly on stop, because WinRT may
  keep the WGC callbacks, and the state they hold, alive a while longer.
- `Recording::stop` stops the capture; the encoder drains the queue and
  flushes, the packet stream closes, the muxer finishes. If that drain
  exceeds the plan's timeout, the pipeline is cancelled. It blocks for up
  to that timeout, so the UI must call it off its main thread.
- The recording keeps the capture's event stream: callers can watch it
  while recording, and unread events (a lost source, for instance) are in
  the final report.
- A recording that captured no frame ends `Stopped` with an empty
  container: a writer that received no packet writes nothing. The domain `RecordingSession` moves through `Starting →
  Recording → Stopping → Stopped`, or `Failed` when any stage did not end
  cleanly, and reports the recorded duration on the media clock.
- The video track timescale is 90 kHz, so capture timestamps survive
  muxing to about 11 µs.

## Consequences

- One source, one video track, no audio yet. Audio (section 6) adds a
  second encode loop and a second track to the same writer.
- The CPU path costs one full-frame pass on the encode thread. It is a
  fallback; the GPU compositor will replace it for live work and for
  multi-source scenes.
- Windows.Graphics.Capture delivers frames only when the screen changes,
  so recordings are variable frame rate: sample durations come from the
  capture timestamps. A constant-rate canvas clock (repeating the last
  frame) belongs to the compositor and is a later item.

## Verification

- 8 unit tests in `openrecord-compositor`: BT.709 values of white, black
  and the primaries, BT.601 red, pillarboxing of a 4:3 source on a 16:9
  canvas, area averaging of a checkerboard, NV12 interleaving and the
  kept timestamp, RGBA channel order, refused canvases and frames, and
  aspect-fit placement of 3440×1440 and 1080×1920 sources on 1920×1080.
- 3 unit tests of the mux loop: packets written then the container
  finished, a write error stopping the loop, cancellation still finishing
  the container.
- `tests/tests/recording_pipeline.rs`: a synthetic 320×180 BGRA source
  through `Recording::start` / `stop`, the CPU converter (160×90 I420),
  rav1e and the fragmented MP4 muxer: state `Stopped`, 60 frames captured,
  encoded and written, no busy skips, a 7,622-byte file of 2 fragments
  and 2 s. A second test records no frame: `Stopped`, an empty file.
- CI run on commit `a3f896e`: green on Windows, Linux and macOS; on
  Ubuntu, with ffprobe required, the assertions on its report pass (all
  60 frames decoded, 160×90, 2 s). From commit `3d1b517` on, the same
  job also asserts that ffprobe reads BT.709 primaries, transfer and
  matrix and limited range; it passes.
- A capture fixture test checks that `stop` ends the frame stream after
  the queued frames even while the producer side is still alive.

## Revisions

- 2026-12-12: stop closes the frame stream by contract; events kept in
  the report; empty recordings; color signalling checked.
- 2026-12-12: [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md)
  adds a canvas thread between capture and encoder. Conversion moves
  there (once per captured frame), `ConvertingVideoSession` is removed,
  and recordings are constant frame rate. The constant-rate clock lives
  in the application layer, not in the compositor as anticipated above.
