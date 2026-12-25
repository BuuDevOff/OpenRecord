# Benchmark harness and encoder quality

The `bench` tool, its runs on the processor and on WARP of 2026-12-22, and
the quality of the software encoder against x264. None of these runs
measures the application beside OBS Studio: see
[`../benchmarks.md`](../benchmarks.md).

## Benchmark harness (ADR-0221)

The `bench` example of `openrecord-tests` runs named scenarios with
repeated trials and writes raw JSON and a summary. The Live scenarios
run in `bench_live`, an example of `openrecord-streaming` built beside
it (ADR-0281); `run` starts it for them and stops before any trial when
it is missing.

```text
cargo build --release -p openrecord-tests --example bench
cargo build --release -p openrecord-streaming --example bench_live
cargo run --release -p openrecord-tests --example bench -- list
cargo run --release -p openrecord-tests --example bench -- run [--scenarios a,b] [--hardware] [--trials 5] [--seconds 30] [--warmup 5] [--interval-ms 1000] [--out DIR]
```

Without `--scenarios`, `run` runs every scenario of the table below
that the OS can run (`preview-warp` is Windows only), except those on
the hardware GPU and NVENC: they need `--hardware`, and a machine whose
GPU is idle (ADR-0326).

### Protocol

- Each trial is a new process of the harness (`bench trial <name>`),
  so no trial inherits another's heap, threads or caches.
- A sampler thread in that process reads, every interval from the
  start of the trial: process CPU and system CPU (percent of all
  logical processors over the interval before the sample), private
  bytes (commit charge on Windows), the working set (`WorkingSetSize`
  on Windows, `VmRSS` on Linux, not read on macOS) and system memory
  in use. Samples during the warm-up are kept in the JSON but left out
  of the summary. The scenario is stopped after the last sample, so
  its stop is not measured.
- The scenario's media figures come from the existing metric types:
  `MediaMetrics` fed with the recording's report (encode latency,
  frames over budget, frames lost) and the preview's render times
  through `TimedPreviewRenderer`. Latencies from `MediaMetrics` are
  bucketed (ADR-0050): a quantile is the upper bound of its bucket,
  and beyond the last bucket (250 ms) it is the largest sample. The
  preview's `render_ms` figures are exact.
- Each scenario's JSON holds the environment (OS version, CPU model,
  logical processors, memory, each hardware GPU with its user-mode
  driver version from DXGI, app version, commit and whether tracked
  files were changed, build profile, `rustc`), the protocol, every
  sample, each trial's media figures and the summary: p50, p95, p99,
  mean, variance and standard deviation over the pooled samples and
  over the per-trial means, and the working set growth of each trial.
  Percentiles are nearest-rank, so each is a measured value. CPU is
  given both as percent of the machine and as percent of one core
  (times the logical processors).
- On Windows each sample also keeps the busiest GPU engine of the
  process and of the machine (PDH `GPU Engine`, Task Manager's
  definition), since ADR-0326 the process's busiest engine of each type
  (3D, copy, video encode, video decode), and the process's dedicated
  video memory (DXGI), as ADR-0015's monitor reads them. The sample does not say which adapter
  the busiest engine belongs to. They are `null` on Linux and macOS.
- Frame times are exact and per frame, inside the measured window
  (`FrameTimes`, ADR-0281): for each stage, frames counted, frames a
  second, and p50/p95/p99, mean and maximum of how long each frame
  took and of the time between consecutive frames. The recordings time
  the canvas converter (`canvas_convert`: scale and colour conversion
  of the CPU path), the previews the renderer (`frame_time`), the Live
  scenarios the canvas's pace (`canvas_frames`). Both the recordings
  and the Live scenarios time the encoder through one timed encoding
  port: each feed (`encode_feed`) and each frame's feed-to-packet
  latency (`encode_latency_exact` in the recordings, `encode_latency`
  in the Live scenarios), exact, beside the recordings' bucketed
  `encode_latency`, which reads its largest sample beyond 250 ms.
- Each recording names how its muxer ended (`mux_exit`): a stop that
  outlasts the plan's 60 s drain timeout cancels it, and the file is
  finished as far as it could be.
- Dropped frames: the capture queue's drops, the canvas's skipped
  slots and repeats, the encoder's lost frames and frames over budget,
  and each destination's congestion drops and reconnects.
- Upload bandwidth: each destination's own byte counter inside the
  measured window, per destination and in total; the recording's write
  rate beside it when the scenario records.
- Audio underruns: `audio-engine-8-tracks` counts the engine's
  source underrun blocks, late blocks and tap overflows on simulated
  devices; no other scenario has audio. Per-path latency and cost with
  1 to 16 tracks are in
  [`benchmarks/audio-tracks.md`](audio-tracks.md); with
  real devices the figures come from the app (protocol above).
- The sampler's own cost is in every figure: on Windows a sample
  reads the PDH GPU counters of every process. `idle` measures that
  floor. Windows counts process CPU in 15.6 ms ticks, so a figure under
  about 1.6 % of one core per one-second sample reads as 0 or 1.56.

### Scenarios

| Name | What runs |
|------|-----------|
| `idle` | The harness process with no pipeline: the sampler alone. The floor of the measurement, not the app's idle (S-00 needs its window). |
| `preview-cpu` | The program preview service on the CPU renderer: one scene, a synthetic 1920×1080 display changing 60 times a second (4 distinct frames) fitted to the 1920×1080 canvas, previewed at 640×360 and 30 fps. No window: the stage's drawing, GPUI and the real capture are not included. |
| `preview-warp` | As `preview-cpu`, drawn by the Direct3D 11 preview renderer on a WARP device (Windows' software rasterizer): the GPU path's work, on the CPU. Stands for S-01. |
| `record-rav1e-360p30` | As `record-rav1e-720p30`, from a 640×360 source (4 distinct frames) to a 640×360 canvas, VBR 800 kb/s: small enough to run for minutes and see whether memory goes on growing ([below](#memory-while-recording-with-rav1e)). |
| `record-rav1e-720p30` | A recording through the CPU path: a synthetic 1280×720 source at 30 fps (8 frames of moving bars, stamped on arrival, dropped when the queue is full), the canvas and CPU converter to I420, rav1e AV1 (speed 10, VBR 2500 kb/s, low latency, 60-frame GOP), the fragmented MP4 muxer, written to a temporary folder deleted after the trial. |
| `record-rav1e-1080p60` | The same path at 1920×1080 and 60 fps (4 distinct frames), VBR 6000 kb/s, 120-frame GOP. S-02 with the CPU encoder. |
| `record-rav1e-1440p60` | The same at 2560×1440, VBR 9000 kb/s. S-05 with the CPU encoder. |
| `record-rav1e-2160p60` | The same at 3840×2160, VBR 20000 kb/s. S-06 with the CPU encoder. |
| `record-rav1e-mobile` | The Mobile canvas of the standard set alone: 1080×1920 at 60 fps, a synthetic 1920×1080 display fitted on it (centred on black), VBR 6000 kb/s. S-10. |
| `dual-canvas-rav1e` | The PC (1920×1080) and Mobile (1080×1920) canvases recorded at once at 60 fps, each with its own converter and rav1e encoder (VBR 6000 kb/s), reading one synthetic display opened once through `CanvasCapturePort` (ADR-0276; `capture_sessions_opened` is 1). S-04, and two simultaneous recordings. |
| `audio-engine-8-tracks` | The app's threaded audio engine mixing four simulated devices (two 48 kHz loopbacks, two 44.1 kHz microphones drifting by +60 and −40 ppm, 10 ms packets fed in real time) through a Master bus into eight tracks, each track's tap read as a recording reads it: blocks, late blocks, source underrun blocks and tap overflows. No audio device is opened. |
| `live-rav1e-720p30-1` | Go Live through `ProgramOutputs`, `StreamingService` and `RtmpTransport`: a synthetic 1280×720 I420 source at 30 fps (no conversion), rav1e AV1 (speed 10, CBR 2500 kb/s with a 2 s buffer, 60-frame GOP), Enhanced RTMP over loopback to one in-process ingest server that counts and discards the media. `bench_live`. |
| `multistream-rav1e-720p30-3` | The same to three loopback ingest servers: one encoder, three destinations. S-07 with the CPU encoder. `bench_live`. |
| `record-and-live-rav1e-720p30` | `live-rav1e-720p30-1` while recording from the same encoder (ADR-0072); the recording's packets are written as they come to a file in a temporary folder, not muxed (the MP4 muxer is not a dependency of the streaming crate). S-03 with the CPU encoder. `bench_live`. |
| `preview-d3d11` | As `preview-cpu`, drawn by the Direct3D 11 preview renderer on the default hardware adapter. S-01. `--hardware`. |
| `record-nvenc-1080p60`, `-1440p60`, `-2160p60` | As the rav1e recordings, through the Direct3D 11 compositor and NVENC H.264: preset P4, low latency, CBR 12000, 24000 and 40000 kb/s with a 1 s buffer, 2 s GOP, no B-frames. The synthetic frames are uploaded from system memory (33 MB each at 2160p), which a screen capture does not need. `canvas_convert` is then the upload and the submission, not the GPU's own time. S-02, S-05, S-06. `--hardware`. |
| `record-nvenc-mobile` | The Mobile canvas alone on that path. S-10. `--hardware`. |
| `dual-canvas-nvenc` | The PC and Mobile canvases at once, one device, one NVENC session each. S-04. `--hardware`. |

None of the `--hardware` scenarios has run yet. The Live scenarios have
no NVENC form: the streaming crate does not depend on that adapter, so
S-03 and S-07 on hardware are measured on the app, with the protocol
above. Other runs on an idle GPU print their own figures, not the
harness's JSON:

| Run | Command |
|-----|---------|
| Preview on the Direct3D 11 renderer | `OPENRECORD_PREVIEW_RENDERERS=gpu cargo test --release -p openrecord-tests --test preview_live -- --ignored --nocapture --test-threads=1` |
| 1080p60 screen recording, NVENC H.264 | `OPENRECORD_BENCH_RUNS=3 OPENRECORD_BENCH_SECONDS=60 cargo test --release -p openrecord-tests --test gpu_recording_live gpu_nvenc_h264_1080p60 -- --ignored --nocapture --test-threads=1` |
| Full-motion source, NVENC H.264, 2160p60 | `OPENRECORD_BENCH_SIZE=3840x2160 cargo test --release -p openrecord-tests --test gpu_recording_live gpu_nvenc_h264_motion -- --ignored --nocapture --test-threads=1` |
| NVENC encode hot path | `cargo test --release -p openrecord-tests --test encode_hot_path_bench -- --ignored --nocapture --test-threads=1` |

### Results, 2026-12-22 (busy machine)

Raw files: [`benchmarks/cpu-harness-2026-12-22/`](cpu-harness-2026-12-22/).
Windows 11 Pro 10.0.26300.10251, AMD Ryzen 7 7800X3D (16 logical
processors), 64 GiB, release build of `ef948d484b` with other
uncommitted work in the tree. 5 trials per scenario, 5 s warm-up, 30 s
measured, a sample a second.

**Other builds ran on the machine during the whole run**: the mean
system CPU of a trial was 50 to 83 % in `idle`, 50 to 99 % in
`preview-cpu` and 87 to 100 % in `record-rav1e-720p30`. The figures
below show what the harness records under that load. They are not a
baseline and must not be compared with any other application.

| Scenario | Process CPU, % of one core: p50 / p95 / p99 of samples | Trial means, min–max (variance) | Working set p50, MiB | Private p50, MiB | Working set growth per trial, MiB |
|----------|------|------|------|------|------|
| `idle` | 0.00 / 0.00 / 1.56 | 0.00–0.16 (0.00) | 21.03 | 9.14 | 0.08 to 0.11 |
| `preview-cpu` | 18.75 / 28.10 / 31.09 | 17.71–21.55 (2.50) | 54.05 | 42.13 | −0.72 to 1.91 |
| `record-rav1e-720p30` | 83.65 / 103.32 / 107.78 | 50.81–93.00 (309.30) | 200.46 | 191.05 | −0.75 to 5.15 |

`preview-cpu`, one value per trial (median, min–max): 28.63 renders a
second (27.17–30.00); exact render time p50 7.20 ms (5.65–7.95), p95
12.66 ms (7.19–15.60), p99 20.79 ms (8.32–28.85).

`record-rav1e-720p30`, one value per trial (median, min–max): 98
frames presented (60–107) of about 1,065 slots in 35.5 s recorded, 954
slots skipped (944–983), 965 source frames dropped at the queue
(959–997), 100 frames encoded (64–107), 90 of them over the 33 ms
budget (52–94), 244.5 kb/s written (155.7–255.9). rav1e here is built
without its assembly (`default-features = false`, `threading` only, in
`crates/encoding/Cargo.toml`); the whole process used at most about
one core (p99 107.78 % of one core), and on this loaded machine about
3 frames a second were encoded at 1280×720. Every trial's encode
latency quantiles equal its largest sample (10.3 to 17.2 s), beyond
the last histogram bucket: frames waited behind the encoder and were
drained on stop. Whether rav1e keeps 720p30 on an idle machine is not
measured.

### Results, 2026-12-22, round 11 (CPU and WARP, busy machine)

Raw files: [`benchmarks/harness-2026-12-22-round11/`](harness-2026-12-22-round11/)
(three runs; its README says which binary each was built from). Same
machine as the run above, release builds, 3 trials per scenario, 5 s
warm-up, 20 s measured, a sample a second. No hardware GPU or hardware
encoder was used; `preview-warp` drew on WARP.

**The machine was saturated by other builds and tests during every
run**: the mean system CPU of a trial was 64 to 100 %, and 78 to 92 %
in `idle`. These figures show what the harness records and how the
pipeline behaves when it cannot keep up. They are not a baseline, and
they are not compared with OBS or any other application.

Resources (process figures unless named; the process's video memory
was 0 MiB in every scenario, WARP included):

| Scenario | Process CPU, % of one core: p50 / p95 / p99 | Trial means min–max (variance) | System CPU, % of machine: trial means min–max | Working set p50, MiB | Private p50, MiB | Working set growth per trial, MiB | Busiest GPU engine of the process, %: p50 / p95 |
|---|---|---|---|---|---|---|---|
| `idle` | 0.00 / 1.56 / 1.57 | 0.00–0.47 (0.07) | 77.72–91.55 | 19.21 | 9.18 | 0.03 to 0.07 | 0.00 / 0.00 |
| `preview-cpu` | 20.34 / 26.44 / 31.25 | 20.38–21.25 (0.22) | 96.26–97.74 | 52.74 | 42.09 | -0.77 to 0.30 | 0.00 / 0.00 |
| `preview-warp` | 62.50 / 85.86 / 92.21 | 56.63–64.53 (20.21) | 65.53–99.19 | 75.52 | 62.09 | 0.04 to 1.16 | 27.20 / 49.44 |
| `record-rav1e-720p30` | 87.36 / 104.71 / 107.80 | 83.75–95.71 (41.63) | 69.31–98.53 | 200.02 | 191.23 | 0.92 to 4.55 | 0.00 / 0.00 |
| `record-rav1e-1080p60` | 84.35 / 95.35 / 106.24 | 73.63–90.20 (69.82) | 88.23–99.98 | 365.59 | 356.82 | 81.79 to 84.46 | 0.00 / 0.00 |
| `record-rav1e-1440p60` | 87.25 / 101.68 / 109.40 | 79.63–95.80 (79.18) | 79.23–99.46 | 507.25 | 498.22 | 131.32 to 137.01 | 0.00 / 0.00 |
| `record-rav1e-2160p60` | 93.53 / 100.28 / 106.30 | 78.23–94.51 (78.35) | 86.48–91.67 | 1014.69 | 1006.75 | 63.28 to 111.61 | 0.00 / 0.00 |
| `record-rav1e-mobile` | 96.96 / 104.66 / 107.83 | 89.75–96.96 (15.78) | 78.61–86.84 | 370.83 | 362.37 | -2.06 to 64.52 | 0.00 / 0.00 |
| `dual-canvas-rav1e` | 196.86 / 206.25 / 206.38 | 183.97–198.75 (59.89) | 70.59–88.14 | 696.89 | 688.38 | 76.91 to 169.64 | 0.00 / 0.00 |
| `audio-engine-8-tracks` | 3.13 / 9.43 / 15.62 | 3.81–5.39 (0.78) | 87.73–97.50 | 31.63 | 21.55 | 0.15 to 0.27 | 0.00 / 0.00 |
| `live-rav1e-720p30-1` | 95.30 / 103.13 / 104.66 | 89.04–97.97 (20.13) | 83.52–98.90 | 172.79 | 163.82 | -8.43 to 22.93 | 0.00 / 0.00 |
| `multistream-rav1e-720p30-3` | 92.19 / 101.58 / 107.87 | 84.35–93.14 (20.44) | 80.11–99.72 | 174.32 | 165.48 | -1.84 to 25.45 | 0.00 / 0.00 |
| `record-and-live-rav1e-720p30` | 70.91 / 87.84 / 96.84 | 61.52–71.50 (32.34) | 99.02–100.00 | 172.84 | 163.89 | -0.59 to 1.84 | 0.00 / 0.00 |

Media figures: the median of the trials' values, with the range over
the trials in brackets where given. Percentiles are those of the frames
inside the measured window: read them with the frame count beside
them.

| Recording | Frames presented | Slots skipped | Frames encoded | Converted in the window (frames a second) | Convert ms p50 / p95 / p99 | Encoder feed ms p50 / p99 | Feed-to-packet latency ms p50 / p95 / p99 (frames) | kb/s written |
|---|---|---|---|---|---|---|---|---|
| `record-rav1e-720p30` | 74 (67–81) | 676 (676–695) | 75 (67–84) | 45 (36–53) (2.25) | 8.64 / 10.25 / 10.51 | 19.77 / 35.13 | 6861 / 13822 / 14663 (45) | 254.4 (227.5–288.8) |
| `record-rav1e-1080p60` | 37 (33–43) | 1467 (1458–1475) | 39 (38–44) | 15 (14–20) (0.75) | 20.88 / 22.82 / 23.04 | 59.11 / 100.53 | 13345 / 23985 / 23985 (15) | 125.0 (115.2–160.1) |
| `record-rav1e-1440p60` | 28 (28–33) | 1473 (1458–1535) | 30 (30–34) | 6 (6–11) (0.30) | 37.26 / 48.46 / 48.46 | 103.99 / 132.20 | 30723 / 39411 / 39411 (6) | 134.4 (118.5–164.6) |
| `record-rav1e-2160p60` | 21 (20–22) | 1408 (1376–1458) | 24 (24–25) | 1 (1–2) (0.05) | 62.35 / 73.70 / 73.70 | 145.26 / 172.94 | 68263 / 68263 / 68263 (1) | 57.1 (45.3–210.4) |
| `record-rav1e-mobile` | 51 (50–51) | 1417 (1409–1443) | 51 (50–51) | 25 (25–28) (1.25) | 8.77 / 9.95 / 11.35 | 42.38 / 72.05 | 11494 / 22374 / 22733 (25) | 349.5 (243.9–354.1) |
| `dual-canvas-rav1e` pc | 43 (41–51) | 1454 (1447–1467) | 46 (45–51) | 22 (22–27) (1.10) | 19.88 / 21.90 / 22.11 | 39.64 / 63.32 | 10477 / 20872 / 21586 (22) | 208.6 (156.9–213.6) |
| `dual-canvas-rav1e` mobile | 67 (58–87) | 2515 (2254–2716) | 67 (63–87) | 23 (21–28) (1.15) | 9.02 / 9.89 / 10.27 | 45.66 / 89.20 | 13887 / 15547 / 15795 (23) | 217.9 (177.0–261.5) |

| Live | Destinations live at the window's start | Canvas frames a second | Canvas interval ms p50 / p95 / p99 | Encoder feed ms p50 / p99 | Feed-to-packet latency ms p50 / p95 / p99 | Upload kb/s, each destination | Upload kb/s, all | Dropped frames per destination (whole run) | Reconnects | Recording kb/s written |
|---|---|---|---|---|---|---|---|---|---|---|
| `live-rav1e-720p30-1` | 1 (1–1) | 2.10 (1.85–3.15) | 491 / 666 / 786 | 20.74 / 34.47 | 6953 / 10478 / 11525 | 215.7 (192.3–230.5) | 215.7 (192.3–230.5) | 13 (12–13) | 0 | – |
| `multistream-rav1e-720p30-3` | 3 (3–3) | 2.00 (1.80–2.20) | 498 / 723 / 743 | 21.70 / 45.97 | 7250 / 14038 / 15407 | 202.5 (174.3–224.6), 202.5 (174.3–224.6), 202.5 (174.3–224.6) | 607.6 (522.8–673.8) | 11 (11–12), 11 (10–13), 12 (11–13) | 0, 0, 0 | – |
| `record-and-live-rav1e-720p30` | 1 (1–1) | 1.35 (1.30–1.50) | 711 / 990 / 993 | 29.63 / 73.31 | 10759 / 17326 / 18090 | 134.1 (131.4–150.2) | 134.1 (131.4–150.2) | 13 (13–13) | 0 | 150.0 (131.2–168.8) |

| Preview | Renders a second | Render ms p50 / p95 / p99 | Interval ms p50 / p95 / p99 |
|---|---|---|---|
| `preview-cpu` | 28.80 (27.60–29.10) | 7.62 / 15.27 / 26.60 | 33.48 / 47.66 / 70.43 |
| `preview-warp` | 28.50 (26.75–30.00) | 10.33 / 25.82 / 35.00 | 33.46 / 47.80 / 73.38 |

| Audio | Blocks | Late blocks | Source underrun blocks | Tap overflow blocks | Largest lateness, µs (whole run) |
|---|---|---|---|---|---|
| `audio-engine-8-tracks` | 2054 (2051–2054) | 75 (66–85) | 12 (11–13) | 0 (0–0) | 36720 (31092–49262) |

What the figures show, and what they do not:

- rav1e (built without its assembly) took in a median of 0.05 to 2.25
  frames a second inside the window, on a machine with no CPU to
  spare: every recording and Live scenario skipped most canvas slots.
  The feed-to-packet latencies of seconds to over a minute are frames
  waiting in the encoder at that rate, not its latency when it keeps
  up. Whether rav1e keeps up at any of these sizes on an idle machine
  is not measured.
- `record-rav1e-2160p60`: one or two frames were converted inside the
  window, so its percentiles are those of one or two frames. Two of
  the three trials' muxers were cancelled at the plan's 60 s drain
  timeout (`mux_exit`), so their bytes written cover a cut file.
- The working set grew by 63 to 170 MiB inside the 20 s window at
  1080p60, 1440p60, 2160p60 and in `dual-canvas-rav1e`, by up to 65 MiB
  in `record-rav1e-mobile`, and by 1 to 5 MiB at 720p30. This is rav1e
  filling its look-ahead and its reference pictures at a few pictures a
  second, and it stops: see
  [Memory while recording with rav1e](#memory-while-recording-with-rav1e).
- `dual-canvas-rav1e` opened its capture once (`capture_sessions_opened`
  1 in every trial); the source delivered 2,354 to 2,814 frames and
  dropped 0 to 2. Each canvas's own losses are its skipped slots.
- `preview-warp` is the only scenario whose process showed a busy GPU
  engine (p50 27 %, p95 49 %) while no hardware GPU was asked for; that
  this is WARP's drawing, counted by Windows, is an attribution, not
  verified (the sample does not record the adapter). Its process held
  no dedicated video memory.
- The Live scenarios: every destination was live when the window
  started and none reconnected; each dropped 10 to 13 frames over the
  whole run (cause not determined). The three destinations of
  `multistream-rav1e-720p30-3` sent the same bytes, as they publish the
  same encoded packets. Upload was 131 to 231 kb/s per destination
  against a 2500 kb/s target because 1.3 to 3.2 frames a second were
  encoded.
- `record-and-live-rav1e-720p30` used less CPU and encoded fewer frames
  than `live-rav1e-720p30-1` with the system CPU at 99 to 100 % in all
  its trials: the process got less of the machine; this says nothing
  about the cost of recording.
- `audio-engine-8-tracks`: 2,051 to 2,054 blocks in about 20.5 s, 66 to
  85 of them late, 11 to 13 source underrun blocks and no tap overflow,
  with the mixer at normal priority (`NoRealtimeThreads`, not MMCSS) on
  the saturated machine. Whether the underruns come from the engine or
  from the harness's own feeder thread running late is not determined.

### Memory while recording with rav1e

What the growth in round 11 was: the memory follows the number of
pictures the encoder has taken in, not the time. rav1e gives a picture's
packet only once 13 newer ones are fed (its look-ahead at speed 10) and
keeps the pictures it still predicts from. The 19th picture fills both.
A machine with no CPU to spare takes in a picture every second or so, so
this lasted past the 5 s of warm-up and through the 20 s window.

`record-rav1e-360p30` for 20, 60, 180 and 600 s after 5 s of warm-up, on
2026-12-23, one run each, rav1e optimized and the rest in the dev
profile, on a machine at 100 % CPU:

| Measured | Pictures encoded | Working set at the end of the warm-up, MiB | Largest, MiB | Last sample, MiB |
|---|---|---|---|---|
| 20 s | 24 | 69.3 | 72.1 | 72.1 |
| 60 s | 38 | 63.3 | 76.8 | 76.3 |
| 180 s | 87 | 63.1 | 79.5 | 75.4 |
| 600 s | 311 | 67.1 | 85.2 | 82.2 |

The steep rise ends within the first minute. After it the private bytes
of the 600 s run still went from a median of 62.4 MiB in the first
minute to 67.2 in the last, about 0.5 MiB a minute, and this is mostly
the harness measuring:

- The same run with every allocation counted by size: the only small
  blocks whose number went on growing came at whole numbers a second, as
  the sampler's do: it keeps a JSON record of each second until the end
  (3.3 KB a second, 2 MiB in ten minutes). Nothing grew with the
  pictures.
- `idle`, the sampler with no pipeline, gained 2.5 MiB in the same time.
- An encoder alone over 288 pictures at 320×180 stayed between 18 and
  22 MiB of private bytes once full.

The 2 to 3 MiB left between the counted heap and the private bytes are
the system allocator's; whether they stop is not measured past ten
minutes.

The live heap of one encoder session, counted by the allocator after
every picture, rises to its highest at the 19th picture, falls by a
quarter at each keyframe, when the references go, and comes back to the
same value:

| Canvas | Highest, bytes a pixel | MiB |
|---|---|---|
| 320×180 | 282 | 15.5 |
| 640×360 | 178 | 39 |
| 1280×720 | 144 | 127 |

The padding around each picture weighs less in larger ones, so 144
bytes a pixel is the figure to reckon with above 720p: about 285 MiB at
1920×1080, 505 MiB at 2560×1440 and 1.1 GiB at 3840×2160, for each
canvas recorded with rav1e. These three are calculated, not measured.
With the idle process, the harness's own source frames and the canvas
queue, they come within 10 % of the levels round 11 settled at: 200 MiB
at 720p30, about 370 at 1080p60 and about 615 at 1440p60. Its 2160p
trials presented 17 to 23 pictures in the whole run, so most ended
their window before the 19th.

The other holders in the recording path are queues of a fixed length:

| Holder | At most |
|---|---|
| Captured frames | the plan's `frame_queue_capacity` |
| Canvas pictures on their way to the encoder | 4 (`CANVAS_QUEUE_CAPACITY`), and one in the hands of each of the pacer, the converter and the encode loop |
| Packets | the plan's `packet_queue_capacity`, twice (to the fan-out, to the muxer), and the fragment being gathered |
| Replay | its own memory limit, reused once full |

What does grow with the length of a recording is small, and read in the
code rather than measured: an entry for each part of a split recording,
16 bytes for each keyframe's cue in Matroska, and the sample tables of a
classic MP4 or MOV, which the format writes at the end. Fragmented MP4,
the default, keeps none.

The tests that hold these bounds:

- `rav1e_memory` (`openrecord-encoding`): after two keyframe intervals a
  session must not hold one more picture, nor pass 400 bytes a pixel at
  320×180.
- `recording_soak` (`openrecord-tests`): a recording split every minute,
  with two FLAC tracks, its recovery journal and a replay buffer, on a
  simulated clock. Heap, private memory, handles and threads after the
  first three minutes are checked against the rest of the run. With a
  stalled disk, the pictures and packets alive may not pass the queues'
  capacities. Its video encoder is a stand-in that keeps 13 pictures.

The soak's figures on 2026-12-23, dev profile, same busy machine: 10
simulated minutes in 139 s, live heap 5.03 MB once warm and 4.99 at most
after, private memory +0.6 MiB, handles and threads unchanged; 24
simulated minutes in 443 s, the heap no higher and +0.9 MiB. The hours
variant (`docs/testing/hardware-test-plan.md`, section 8) has not run.

### Quality: PSNR and SSIM

`tests/src/quality.rs` computes PSNR and SSIM over decoded 8-bit 4:2:0
frames read from Y4M files. PSNR follows FFmpeg's `psnr` filter (per
plane from the MSE averaged over the frames; "all" from the
plane-weighted MSE). SSIM is the index of Wang et al. (2004): 11×11
Gaussian window, σ = 1.5, K1 = 0.01, K2 = 0.03, over the windows inside
the plane; FFmpeg's `ssim` filter uses 8×8 windows on a 4-pixel grid,
so its figures differ slightly. Unit tests check closed-form values
(PSNR of known errors, SSIM of flat planes) and SSIM against a direct
two-dimensional window sum. VMAF needs its models and library, a
dependency the workspace does not take: `quality-matrix` reads it from an
installed ffmpeg that has libvmaf.

```text
cargo run --release -p openrecord-tests --example bench -- quality-source --out q --frames 120
ffmpeg -i q/recording.mp4 -f yuv4mpegpipe -pix_fmt yuv420p q/decoded.y4m
cargo run --release -p openrecord-tests --example bench -- quality q/reference.y4m q/decoded.y4m
```

`quality-source` encodes the `record-rav1e-720p30` source offline, one
frame per frame (120 frames, a manual clock, nothing dropped), with
the same encoder settings, and writes the frames the encoder was given
as `reference.y4m`. On 2026-12-22 (same machine, same load) it wrote
1,232,841 bytes, 2465.7 kb/s for 4 s. Decoded by FFmpeg 9.1 with
libdav1d:

| | Y | U | V | All |
|---|---|---|---|---|
| PSNR, this harness (dB) | 58.173142 | 57.632286 | 58.192633 | 58.081364 |
| PSNR, FFmpeg `psnr` filter (dB) | 58.173142 | 57.632286 | 58.192633 | 58.081364 |
| SSIM, this harness (Gaussian 11×11) | 0.998687 | 0.998991 | 0.998833 | 0.998762 |
| SSIM, FFmpeg `ssim` filter (8×8) | 0.998641 | 0.998865 | 0.998854 | 0.998714 |

The source is synthetic moving bars over a gradient and very easy to
compress: these figures check the metrics and the path, they say
nothing about the encoder's quality on real content.

### Quality at equal bitrates (ADR-0326)

`bench quality-matrix` encodes every frame of a clip offline with several
encoders at the same bitrates, decodes each result with the installed
ffmpeg and compares it with the frames that encoder was given: PSNR and
SSIM as above, VMAF (model v0.6.1) from ffmpeg's libvmaf. It then compares
the scores **at the very bitrates the first encoder reached**, reading the
others between their measured points, because no encoder lands exactly on
the bitrate it is asked.

```text
bench quality-matrix --reference CLIP.y4m --kbps 1500,3000,6000 --out DIR [--encoders rav1e,x264,nvenc-h264,nvenc-hevc]
```

Measured on 2026-12-22: Open Record's software encoder (rav1e AV1 at
speed 10, as the app sets it) against x264 as OBS Studio sets it by
default (veryfast, CBR), both with a keyframe every 2 s and no B-frames,
at 1280×720 and 60 fps, 180 frames. Raw results, pictures and commands:
[`benchmarks/quality-2026-12-22/`](quality-2026-12-22/README.md).

**`motion`**: a zoom into the Mandelbrot set. Fine detail moving everywhere,
harder than most games.

| Asked, kb/s | Encoder | Reached, kb/s | PSNR, dB | SSIM | VMAF mean | VMAF worst frame |
|---|---|---|---|---|---|---|
| 1500 | rav1e | 1589 | 31.67 | 0.9421 | 57.24 | 43.48 |
| 1500 | x264 | 1657 | 31.60 | 0.9389 | 54.71 | 42.49 |
| 3000 | rav1e | 3163 | 32.71 | 0.9539 | 67.36 | 54.92 |
| 3000 | x264 | 3385 | 33.37 | 0.9592 | 69.71 | 57.77 |
| 6000 | rav1e | 6344 | 34.44 | 0.9665 | 77.20 | 65.10 |
| 6000 | x264 | 6813 | 35.64 | 0.9749 | 79.98 | 70.46 |
| 12000 | rav1e | 12964 | 37.58 | 0.9797 | 87.35 | 77.49 |
| 12000 | x264 | 13526 | 38.94 | 0.9870 | 88.85 | 79.54 |

At rav1e's own bitrates, x264 scores +0.9 VMAF and +0.49 dB at 3163 kb/s,
+1.7 and +0.96 dB at 6344, +1.0 and +1.15 dB at 12964. At 1589 kb/s
nothing can be read for x264 (its lowest point is 1657), and rav1e is
ahead with fewer bits: +2.5 VMAF, +0.07 dB.

**`page`**: a page of text scrolling. What a screen recording often is.

| Asked, kb/s | Encoder | Reached, kb/s | PSNR, dB | SSIM | VMAF mean | VMAF worst frame |
|---|---|---|---|---|---|---|
| 300 | rav1e | 371 | 31.94 | 0.9522 | 78.21 | 37.90 |
| 300 | x264 | 312 | 22.65 | 0.8541 | 0.44 | 0.00 |
| 600 | rav1e | 709 | 37.38 | 0.9748 | 94.82 | 62.17 |
| 600 | x264 | 577 | 33.93 | 0.9870 | 81.54 | 48.37 |
| 1200 | rav1e | 1383 | 44.61 | 0.9931 | 99.33 | 76.83 |
| 1200 | x264 | 922 | 42.92 | 0.9979 | 98.50 | 76.88 |

At rav1e's own bitrates, x264 scores −55 VMAF at 371 kb/s, and −5.8 VMAF
with +0.49 dB and +0.017 SSIM at 709. At 1383 kb/s x264 has no point: it
stopped at 922 with a picture this good.

**By eye**, one frame of each, doubled (made and looked at while writing
this, not by the owner):

- `motion`, 1500 kb/s: rav1e keeps the fine speckle, x264 smooths it away
  and leaves cleaner flat areas; rav1e's dark discs turn blotchy.
- `motion`, 6000 kb/s: x264 is close to the clip; rav1e still shows
  specks along sharp coloured edges and in the dark discs.
- `page`, 300 kb/s: rav1e's text reads, on a grainy ground whose shade is
  slightly off in places; x264's cannot be read.
- `page`, 1200 kb/s: neither can be told from the clip.

What this says and does not: at this speed setting rav1e is worth
its place for screens and low bitrates, and a little behind x264 on hard
motion from 3 Mb/s up. rav1e missed the bitrate by up to 24 % on these
3 s clips. Two synthetic clips are not a verdict: real footage, NVENC
against OBS's NVENC, and the owner's eye come with step 9 of
[the owner's runs](protocol.md#the-owners-runs-adr-0326). How many frames a second
either encoder manages is not measured here.
