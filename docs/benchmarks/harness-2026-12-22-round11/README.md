# CPU and WARP scenarios of the benchmark harness, 2026-12-22 (round 11)

Raw results of three runs of the harness (ADR-0221, ADR-0281), as it
wrote them. Each scenario's JSON holds the protocol, the environment,
every resource sample of every trial (warm-up samples marked), each
trial's media figures and the summary; `summary.md` holds the tables
the harness printed. The tables in
[`../../benchmarks.md`](../../benchmarks.md#results-2026-12-22-round-11-cpu-and-warp-busy-machine)
are taken from these files.

| Folder | Scenarios | Harness build |
|--------|-----------|---------------|
| `run-1/` | all twelve of the first matrix: `idle`, `preview-cpu`, `preview-warp`, the recordings, `dual-canvas-rav1e` and the three Live scenarios | `bench`: the working tree right after `b023e79f`, which also held other work in progress in other crates; `bench_live`: a clean export of `main` plus the files committed in `5aefef77` |
| `run-2/` | `audio-engine-8-tracks`, the five recordings and `dual-canvas-rav1e` again, now with the encoder's exact frame times (`encode_feed`, `encode_latency_exact`) and the dual canvas's capture counters | a clean export of `main` plus the harness files as committed in `d8e7da4e` |
| `run-3/` | `record-rav1e-2160p60` again, now naming how each muxer ended (`mux_exit`) | the same export plus `4d794d73` |

The `commit` field of each JSON is the repository's `HEAD` when the run
started (other work was committed between the build and the run); the
table above says what the binaries were built from. Where a scenario
is in two runs, the later run's figures are the ones quoted; the
earlier files are kept as they were written.

Machine: Windows 11 Pro 10.0.26300.10251, AMD Ryzen 7 7800X3D (16
logical processors), 64 GiB, NVIDIA GeForce RTX 3090 Ti (driver
32.0.16.2140) and AMD Radeon Graphics (driver 32.0.21045.11001), neither
used: every scenario runs on the CPU, `preview-warp` on WARP (Windows'
software rasterizer). Release builds, rustc 1.100.1. 3 trials per
scenario, each a new process, 5 s warm-up, 20 s measured, a sample a
second.

**The machine was saturated.** Other builds and test runs shared it
during all three runs: the mean system CPU of a trial was 64 to 100 %
(`system_cpu_percent` of each sample; 78 to 92 % even in `idle`).
rav1e, built without its assembly, took in a median of 0.05 (2160p60)
to 2.25 (720p30) frames a second inside the window. These files show
what the harness records and how the pipeline behaves when it cannot
keep up; they are not a baseline, say nothing about an idle machine or
a hardware encoder, and must not be compared with any other
application.

In `run-2/dual-canvas-rav1e.json`, each canvas's own
`capture_frames_delivered` and `capture_frames_dropped` read 0: the
shared capture session does not report counters to its readers. They
are not measured there; the top-level `capture_frames_delivered` and
`capture_frames_dropped`, read from the source itself, are the figures.

What these runs do not contain: any hardware GPU or NVENC figure, the
app with its window, real capture, real audio devices, and any OBS run.

Reproduce, from the repository root:

```text
cargo build --release -p openrecord-tests --example bench
cargo build --release -p openrecord-streaming --example bench_live
cargo run --release -p openrecord-tests --example bench -- run --trials 3 --seconds 20 --warmup 5 --out bench-results/round11
```
