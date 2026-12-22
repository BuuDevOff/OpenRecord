# ADR-0221: The benchmark harness, and PSNR and SSIM over decoded frames

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 15 (benchmarks and acceptance);
  ADR-0015 (resource monitoring), ADR-0028 and ADR-0030 (program
  preview), ADR-0011 and ADR-0012 (CPU recording path), ADR-0050
  (encode loop figures), ADR-0088 (media pipeline metrics).
- **Code:** the `bench` example of `openrecord-tests`
  (`tests/examples/bench/`), `tests/src/bench.rs` (summary statistics),
  `tests/src/quality.rs` (PSNR, SSIM, Y4M), and
  `SystemResourceMonitor::working_set_bytes` in
  `crates/platform/src/resources/`.
- **Supersedes / superseded by:** none.

## Context

`docs/benchmarks.md` asks for named scenarios, repeated trials,
process figures apart from system figures, p50/p95/p99 with their
variance, the machine and versions of every run, raw machine-readable
results and objective quality metrics. Until now each measurement was
its own ignored test printing its own lines: comparable runs needed a
person to copy numbers by hand, and nothing recorded the CPU, GPU,
driver or commit next to them. Quality was judged by eye.

## Decision

1. **One harness binary, no new crate.** The harness is an example of
   the existing `openrecord-tests` crate, which already depends on
   every adapter it drives; examples may use its dev-dependencies.
   `cargo run --release -p openrecord-tests --example bench -- list`
   names the scenarios; `run` runs them.
2. **A new process per trial.** `run` starts the same executable with
   `trial <scenario>` once per trial, so no trial inherits the heap,
   threads or caches of another, and reads one JSON line from it.
3. **What a trial measures.** A sampler thread reads the resource
   monitor of ADR-0015 at a fixed interval from the start of the trial
   (process and system CPU, private bytes) and the new
   `working_set_bytes` (resident pages: `WorkingSetSize` on Windows,
   `VmRSS` on Linux, none on macOS yet). Samples during the warm-up are
   kept in the raw results but left out of the summary. The scenario's
   own media figures come from the existing types: `MediaMetrics`
   (encode latency, frames over budget, frames lost) fed with the
   recording's report, render latency through `TimedPreviewRenderer`.
   A scenario is stopped after the sampler, so its stop is not
   measured.
4. **What is written.** For each scenario a JSON file with the
   protocol, the environment (OS version, CPU model, logical
   processors, memory, each hardware GPU with its user-mode driver
   version from DXGI, app version, commit and whether tracked files
   were changed, build profile, `rustc`), every sample of every trial,
   each trial's media figures, and the summary: p50, p95, p99, mean,
   variance and standard deviation over the pooled samples, the same
   over the per-trial means, and the working set growth of each trial.
   A `summary.md` holds the tables. Percentiles use the nearest-rank
   rule, so each is a measured value. No user, path, window or device
   name is written.
5. **Scenarios.** Only CPU scenarios run in the harness: `idle` (the
   harness process alone: the floor of the measurement, not the app's
   idle, which needs its window), `preview-cpu` (the program preview
   service on the CPU renderer with a synthetic 1920×1080 display at
   60 fps, previewed at 640×360) and `record-rav1e-720p30` (synthetic
   1280×720 source, CPU converter, rav1e, fragmented MP4 to a
   temporary folder). The GPU and NVENC runs are listed by `list`
   with the existing commands, for the owner to run on an idle GPU.
6. **Quality.** PSNR and SSIM are computed in Rust over decoded 8-bit
   4:2:0 frames read from Y4M files, which any decoder writes
   (`ffmpeg -i in.mp4 -f yuv4mpegpipe out.y4m`). PSNR follows FFmpeg's
   `psnr` filter: per plane from the MSE averaged over the frames, and
   "all" from the plane-weighted MSE. SSIM is the index of Wang et al.
   (2004): 11×11 Gaussian window, σ = 1.5, K1 = 0.01, K2 = 0.03, over
   the windows inside the plane; "all" weights the planes by size.
   `quality-source` encodes the recording scenario's source offline,
   one frame per frame, and writes the frames the encoder was given as
   the reference.
7. **No VMAF.** VMAF needs its trained models and the libvmaf library
   (or a port of both); the workspace takes no new dependency for it.
   The harness says so in its output instead of approximating it.

## Options considered

- **An `xtask` command.** `xtask` has no dependency on the media
  crates and forbids `unsafe`; driving the pipeline from it would mean
  either those dependencies or a second binary anyway. Rejected.
- **Criterion or another bench framework.** A new dependency, and
  built for micro-benchmarks of a function, not for minutes of a
  running pipeline with process counters. Rejected.
- **Sampling the child from the parent.** Would measure the child
  without a sampler thread inside it, but needs per-OS process handles
  and privileges; the in-process sampler is the same code the app's
  Performance panel uses and costs about 1.3 to 1.55 ms a sample on
  Windows (ADR-0015). Chosen: in-process, its cost is what `idle`
  shows.
- **FFmpeg's SSIM (8×8 windows on a 4-pixel grid).** Faster, but not
  the published definition; the Gaussian index is the one papers and
  most tools report. Chosen: Wang et al., with the difference to
  FFmpeg's figure stated.

## Consequences

- Results are comparable run to run only on the same machine and an
  equally quiet one: the summary records system CPU next to process
  CPU so a busy machine shows.
- The harness cannot open the app's window (the stage's drawing, GPUI
  and the real capture are not in these scenarios); whole-app figures
  still come from the methods in `docs/benchmarks.md`.
- The GPU scenarios have no harness JSON yet: they remain the existing
  ignored tests until they are ported into the harness and run on an
  idle GPU.
- Working set on macOS is not read.
