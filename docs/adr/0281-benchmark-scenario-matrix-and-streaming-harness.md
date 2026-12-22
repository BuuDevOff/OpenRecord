# ADR-0281: The benchmark's scenario matrix, its streaming harness and the OBS baseline protocol

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 15; ADR-0221 (the harness), ADR-0015
  (resource monitor), ADR-0072 (one encoder for Record and Go Live),
  ADR-0276 (a pipeline per running canvas), ADR-0216 (soak tests and
  their loopback ingest server).
- **Code:** `tests/examples/bench/` (`scenarios.rs`, `record.rs`,
  `preview.rs`, `synthetic.rs`, `audio.rs`, `timed_encoding.rs`),
  `tests/src/bench.rs` (`FrameTimes`, `kbps`),
  `crates/streaming/examples/bench_live/`.
- **Supersedes / superseded by:** none; extends ADR-0221.

## Context

ADR-0221 gave the benchmark one harness with three CPU scenarios.
Section 15 asks for idle, preview-only, 1080p60, 1440p60, 4K60,
mobile-only, dual canvas, multistream and simultaneous recording, and
for GPU engines, VRAM, frame time p50/p95/p99, dropped frames, audio
underruns, encode latency and upload bandwidth, with repeated trials
and a baseline against a pinned OBS version. The development machine
may run the CPU path and WARP (Windows' software rasterizer) only;
hardware GPU and hardware encoder runs belong to the owner.

The streaming client and the loopback ingest server live in
`openrecord-streaming`; the harness lives in `openrecord-tests`, which
does not depend on that crate, and the workspace takes no new
dependency line for it.

## Decision

1. **A scenario per item, run without a hardware GPU.** The harness
   runs `idle`, `preview-cpu`, `preview-warp` (the Direct3D 11 preview
   renderer on a WARP device), `record-rav1e-720p30`,
   `record-rav1e-1080p60`, `record-rav1e-1440p60`,
   `record-rav1e-2160p60`, `record-rav1e-mobile` (the Mobile canvas of
   the standard set alone, 1080×1920 at 60 fps),
   `dual-canvas-rav1e` (PC and Mobile recorded at once from one capture
   opened through `CanvasCapturePort`), `audio-engine-8-tracks`,
   `live-rav1e-720p30-1`, `multistream-rav1e-720p30-3` and
   `record-and-live-rav1e-720p30`.
   Every scenario names the item of the plan in `docs/benchmarks.md` it
   stands for. The hardware runs stay commands that `list` prints.
2. **The Live scenarios run in a second harness binary.** `bench_live`,
   an example of `openrecord-streaming`, runs them over the app's
   `ProgramOutputs`, `StreamingService` and `RtmpTransport`, publishing
   Enhanced RTMP over loopback to the in-process ingest server of the
   crate's tests (`tests/support/fake_rtmp.rs`, counting and discarding
   the media). It prints the same trial line as `bench trial`, and
   `bench run` starts it for those scenarios, from the folder its own
   executable is in. The sampler and the statistics are the same source
   files, included with `#[path]`, so both binaries sample and
   summarize the same way; so is the timed encoding port that wraps
   rav1e in both. The recording of `record-and-live` writes each packet
   to a file as it comes: the fragmented MP4 muxer is not a dependency
   of the streaming crate, and the figure says so.
3. **What is added to each trial.** Each sample also keeps the busiest
   GPU engine of the process and of the machine and the process's
   video memory, as ADR-0015's monitor reads them on Windows (PDH
   `GPU Engine`, DXGI); elsewhere they are `null`. The canvas converter
   (recordings), the preview renderer, the pass-through canvas of the
   Live scenarios and, in both, the encoder (feed time, and
   feed-to-packet latency of each frame) record exact per-frame times
   inside the measured window: count, frames a second, p50/p95/p99 of
   the time each took and of the time between frames. Upload bandwidth is the
   bytes each destination's own counters say it sent inside the
   measured window. Dropped frames are the capture's queue drops, the
   canvas's skipped slots, the encoder's lost frames and each
   destination's congestion drops, as the existing reports count them.
4. **Audio underruns on simulated devices.** `audio-engine-8-tracks`
   runs the app's threaded audio engine on the fake device backend,
   four simulated devices fed in real time into eight tracks whose taps
   are read, and counts blocks, late blocks, source underrun blocks and
   tap overflows inside the window. No device is opened. The video
   scenarios have no audio; with real devices the figures come from
   the app (the hardware protocol of `docs/benchmarks.md`).
5. **The OBS baseline protocol** is written in `docs/benchmarks.md`: the
   OBS version is the latest stable release of the official installer
   on the day of the first baseline run, with a fresh profile, recorded
   with the results and kept until the owner moves the baseline; the
   same machine, driver, source, canvas, codec, encoder preset, rate
   control and bitrate, keyframe interval and output; OBS's figures
   read from its log and from the same process counters. No comparison is written before both runs exist.

## Options considered

- **Add `openrecord-streaming` and `openrecord-muxing` to the tests
  crate's dev-dependencies.** One binary, but a new dependency line,
  which this round does not allow. Rejected.
- **A copy of the sampler and the statistics in the streaming
  example.** Two copies drift apart. Rejected for `#[path]` includes of
  the one source.
- **A minimal RTMP receiver written for the benchmark.** The crate's
  tests already have one written independently of the client, with a
  mode that keeps no media. Reused.
- **Measure the app's own process with its window.** The real whole-app
  figure, but it opens a window, which this round must not do. Left to
  the owner's protocol.

## Consequences

- `bench run` needs `bench_live` built in the same profile for the Live
  scenarios; it says so and stops before any trial when it is missing.
- The figures of this machine are CPU and WARP figures on a machine
  shared with other builds; they are labelled as such and are not a
  baseline. The hardware GPU, NVENC and OBS figures need the owner's
  runs.
- A change to the ingest server of the streaming tests or to the
  harness's sampler is a change to both binaries; both are built by
  `clippy --all-targets` in CI.
