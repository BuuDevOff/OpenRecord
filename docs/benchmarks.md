# Open Record — benchmarks

**Status:** component measurements, one whole-pipeline measurement
(1080p60 screen recording), two runs of the benchmark harness's CPU
and WARP scenarios (on a busy machine, see
[Benchmark harness](#benchmark-harness-adr-0221)) and the quality of
the software encoder against x264 at equal bitrates
([Quality](#quality-at-equal-bitrates-adr-0326)) exist. No scenario
below (S-00 to S-10) has been run as specified, and no comparison with
OBS Studio itself has been run: that needs an idle machine, its GPU and
its owner, and takes [one command per run](#the-owners-runs-adr-0326).
The purpose of this document is to make the methodology explicit before
such numbers are published, so that comparisons are reproducible and
honest.

## Non-negotiables

- Raw measurements and reproduction commands are published alongside any
  summary number. A summary without the raw data is not acceptable.
- Comparisons use the same hardware, operating system, drivers, display
  resolution, codec, bitrate (or quality target), audio configuration
  and test clip for every tested application.
- Process resource usage is reported separately from system-wide
  resource usage.
- Each scenario is repeated at least three times and reports the
  minimum, median and p95 of the metric of interest, together with the
  variance.
- Encoder quality comparisons use VMAF and SSIM at matched bitrates, or
  bitrate at matched VMAF. Visual review is noted but does not replace
  objective metrics.
- "Open Record outperforms OBS" is never written here without numbers,
  version pins and a link to the reproduction scripts.

## Reference application

- **OBS Studio 33.0.3**, published 2026-11-22 (ADR-0326): the archive
  `OBS-Studio-33.0.3-Windows-x64.zip` of its GitHub release, SHA-256
  `18a68c325adbda6f6082d5281021a8d1e35a6432842800618e8690b71925c107`,
  unpacked in portable mode with the profiles of `tools/bench/obs-profile`.
  It stays the reference for every later comparison until the owner moves
  it on purpose, and then every comparison is made again. No run of
  33.0.3 has been made yet. Short runs beside OBS 32.2.2, driven by
  `tools/bench/compare/compare.py`, are in
  [obs-2026-12-24](benchmarks/obs-2026-12-24/README.md), with where each
  application does better.
- Open Record version: pinned per release tag, or by commit for runs
  between releases.

### The owner's runs (ADR-0326)

`tools/bench/owner-run.ps1` does the protocol below, one command at a
time, from a PowerShell window in the repository. It downloads nothing,
installs nothing and sends nothing, and leaves an installed OBS Studio
alone. Close everything else first, and keep the computer on mains
power.

| Step | Command | Your time | Machine time |
|---|---|---|---|
| 1. Build | `tools\bench\owner-run.ps1 build` | – | 10 to 30 min |
| 2. Every harness scenario, NVENC included, and the budgets | `tools\bench\owner-run.ps1 harness` | – | about 80 min |
| 3. Make the clip both applications capture, once | `tools\bench\owner-run.ps1 clip`; it prints how to play it, looping, on the display you capture | 1 min | 1 to 3 min |
| 4. Unpack OBS, once | download the archive named above, then `tools\bench\owner-run.ps1 obs-setup -ObsZip <the archive>`; open it once, cancel its assistant, add a Display Capture | 3 min | – |
| 5. One run of Open Record | `tools\bench\owner-run.ps1 app -Scenario S-02 -Run 1` | 1 min | 5.5 min |
| 6. The same run of OBS | `tools\bench\owner-run.ps1 obs -Scenario S-02 -Run 1` | 1 min | 5.5 min |
| 7. Runs 2 and 3 of each, alternated | the same with `-Run 2`, then `-Run 3` | 4 min | 22 min |
| 8. The table | `tools\bench\owner-run.ps1 report` | – | seconds |
| 9. Quality of NVENC on your own clip | `tools\bench\owner-run.ps1 quality -Clip <a video>` | – | about 20 min |

Steps 5 to 8 for `S-02` are the first useful comparison: about 40
minutes. The other scenarios are `S-00`, `S-01`, `S-03` to `S-07` and
`S-10`; the script says what to set and what to press for each, and opens
the loopback receivers of the streaming ones. Open Record starts with
settings of its own (`bench-results\owner\app-settings`), as OBS does.
Everything lands in `bench-results\owner`, which Git ignores; what is
published is copied to `docs/benchmarks/<date>/` with a README.

Not tried yet: the steps that start an application, and OBS 33.0.3
reading the profiles (their names were checked against the program files
of 32.2.2). If Settings > Output of the unpacked OBS does not show the
settings below, stop there and say so.

### OBS baseline protocol (ADR-0281)

Run by the owner on an idle reference machine, with the script above.
Nothing below has been run; it says how, so that the two applications
are measured the same way.

**Pin and record.** The OBS Studio version (the first lines of its log,
which `attach-log` keeps), every OBS plugin used and its version, the
Open Record commit or tag, the Windows build, the GPU model and driver
version, the display mode and refresh rate, the power plan, and the
clip (file name and SHA-256). Both applications run on the same
machine, the same day, one at a time, the other closed.

**Same settings in both.** For each scenario: the same source, the
same canvas and output size (no scaling unless the scenario scales),
60 fps, the same encoder (NVENC H.264 for the hardware scenarios),
preset P4, low-latency tuning, the same rate control and bitrate, a 2 s
keyframe interval, no B-frames, look-ahead off, spatial AQ on, the
same container (fragmented MP4) on the same drive, audio off in both
(or the same single source in both, written down). A recording made
while streaming (S-03) uses the stream's encoder in both: Open Record
encodes once for the two, and the profile sets OBS to do the same. Bitrates for the
recording scenarios: 12000 kb/s at 1920×1080, 24000 kb/s at 2560×1440,
40000 kb/s at 3840×2160 (the same values through
`OPENRECORD_BENCH_KBPS` for Open Record's own tests); 6000 kb/s per
destination for streaming.

**The source.** The clip of the step `clip`, playing full screen and
looping on a 60 Hz display, captured by display capture in both: 30 s of a
zoom into the Mandelbrot set and back, 1920×1080 at 60 fps, close to
lossless, made by ffmpeg from a formula, so it can be made again anywhere;
its SHA-256 is noted with the results. A clip of real content
may be measured beside it, never instead. The
synthetic sources of the harness are Open Record's regression measure
only: OBS cannot play them.

**Receivers for the streaming scenarios.** One FFmpeg listener per
destination on loopback, the same for both applications:

```text
ffmpeg -hide_banner -listen 1 -i rtmp://127.0.0.1:19351/live/bench -c copy -f null -
ffmpeg -hide_banner -listen 1 -i rtmp://127.0.0.1:19352/live/bench -c copy -f null -
ffmpeg -hide_banner -listen 1 -i rtmp://127.0.0.1:19353/live/bench -c copy -f null -
```

If the pinned OBS version cannot stream to three destinations at once
(S-07) or draw a second, vertical canvas (S-04) by itself, the plugin
used for it is named with its version beside the results, or those
scenarios are left without an OBS figure.

**Process counters, from outside both processes.** `bench watch`
samples either process once a second, after a 30 s warm-up, with the
sampler of the harness and the counters of the app's own monitor
(ADR-0015), read by their English names on any Windows:

```text
bench watch --pid <process id> --application "OBS Studio 33.0.3" --scenario S-02 --run 1 --out bench-results\owner\runs
```

It keeps process CPU (percent of the machine and of one core), working
set, private bytes, the busiest GPU engine and the busiest of each type
(3D, copy, video encode, video decode, as Task Manager reads them), and
the process's dedicated video memory; and, beside them and never mixed
with them, the CPU and the busiest GPU engine of the whole machine. The
video memory of another process comes from Windows' `GPU Process Memory`
counter, since DXGI tells a process only its own.

**Media figures.** `bench attach-log RUN.json LOG` reads what each
application counted in its own log and adds the counts to the run; no
line of the log is kept.

| Figure | Open Record's log | OBS Studio's log |
|---|---|---|
| Frames encoded | `encoded` of `program pipeline stopped` | `Total frames output` |
| Missed in rendering | `slots_skipped` | `Number of lagged frames due to rendering lag/stalls` |
| Skipped in encoding | `skipped_busy` | `number of skipped frames due to encoding lag` |
| Dropped by the network | `dropped_frames` of `stream destination counts` | `Number of dropped frames due to insufficient bandwidth/connection stalls` |
| Encode latency p50, p95, p99 | `encode_p50_us` and the others | not logged: Open Record alone |

Quality: SSIM, PSNR and VMAF at the same bitrate, below.

**Repetitions.** Three runs of 300 s per scenario and application,
alternated (Open Record, OBS, Open Record, ...), the machine idle and
its system CPU recorded for every run. `bench report` gives the per-run
means with their minimum, maximum and variance, and names the runs to
redo: those with more than 5 % of the machine busy outside the measured
process. The raw files are published with it. No sentence comparing the
two is written without them.

### Comparing an encoder run with OBS

The usual OBS encoder comparisons tabulate, per encoder, preset,
rate control and bitrate: average CPU and GPU load, frames encoded,
duplicated and skipped (with their share of the frames encoded), file
size and a quality judgement. `gpu_recording_live` prints the same
columns on its `OBS columns:` line, and every figure on its `BENCH`
line:

| OBS column | Open Record figure |
|------------|--------------------|
| Encoded | frames encoded (`encoded`) |
| Duplicated | canvas repeats (`repeats`): a slot with no new frame, filled with the last one |
| Skipped | canvas slots with no frame encoded (`slots_skipped`) plus frames skipped while the encoder was busy (`busy`) |
| CPU | this process (`process_cpu_pct`, % of one core) and the whole system (`system_cpu_pct`) |
| GPU | `nvidia-smi dmon` for the whole GPU (`gpu_sm_mean`, `gpu_enc_mean`), not Open Record alone |
| File size | `bytes` |

A run is set by `OPENRECORD_BENCH_SIZE` (`1920x1080` by default),
`OPENRECORD_BENCH_KBPS` (12000), `OPENRECORD_BENCH_RC` (`cbr` or `vbr`),
`OPENRECORD_BENCH_SECONDS` and `OPENRECORD_BENCH_RUNS`. Two sources:

- **Full-motion noise** (`gpu_nvenc_h264_motion`,
  `gpu_nvenc_hevc_motion`): a new frame every slot from system memory,
  the same load on every run. A duplicate is a fault here only when the
  source kept up (`fps_captured` 60.0): the source paces itself on its
  own thread and the compositor uploads every frame from system memory
  (33 MB a frame at 2160p). The noise repeats every 8 frames; a run
  whose achieved bitrate falls well below the target means the encoder
  found the repeat. It is Open Record's own regression measure: OBS
  cannot play this source, and noise says nothing about quality.
- **The screen** (`gpu_nvenc_h264_1080p60`, `gpu_nvenc_hevc_1080p60`):
  for a comparison with OBS, a 60 fps clip plays full screen, looping,
  on a 60 Hz display, for both applications, one at a time. Open Record
  counts a canvas slot with no new screen frame as a duplicate, which
  OBS does not, so duplicates are compared only for runs that captured
  60.0 frames a second. OBS is set to match the bench (`QualityPreset::
  Balanced` with `LowLatency` maps to NVENC preset P4, low-latency
  tuning, spatial adaptive quantization on): display capture, the same
  canvas and output size, 60 fps, NVENC H.264 or HEVC, preset P4,
  tuning "Low Latency", the same rate control and bitrate, a 2 s
  keyframe interval, no B-frames, look-ahead off, spatial AQ on,
  recording to fragmented MP4. Its duplicated and skipped frames
  come from its log ("frames missed due to rendering lag", "skipped
  frames due to encoding lag"), its CPU from the same process counters.
  Quality is compared with VMAF and SSIM of each recording against the
  clip, at the bitrate both used.

None of these runs has been made yet; no figure from them appears
in this document.

## Scenarios (all TBD until measured)

None of these has been run as specified (the application with its
window, on the hardware it names). The harness runs a stand-in for
each on the CPU and WARP, listed by `bench list` with the ID it stands
for ([Benchmark harness](#benchmark-harness-adr-0221)).

| ID   | Scenario                                   | Resolution | FPS | Duration |
|------|--------------------------------------------|------------|-----|----------|
| S-00 | Idle (app open, no sources)                | —          | —   | 60 s     |
| S-01 | Preview only, synthetic source             | 1920×1080  | 60  | 120 s    |
| S-02 | Recording to MP4, H.264 HW encoder         | 1920×1080  | 60  | 300 s    |
| S-03 | Recording + streaming (local RTMP sink)    | 1920×1080  | 60  | 300 s    |
| S-04 | Dual canvas (PC + mobile) with shared cap  | mixed      | 60  | 300 s    |
| S-05 | 1440p60 recording                          | 2560×1440  | 60  | 300 s    |
| S-06 | 4K60 recording (hardware-dependent)        | 3840×2160  | 60  | 300 s    |
| S-07 | Multistream to 3 local sinks               | 1920×1080  | 60  | 300 s    |
| S-08 | Long soak (resource growth check)          | 1920×1080  | 60  | 4 h      |
| S-09 | Instant Delay: B1 to B13, step by step in [`benchmarks/instant-delay.md`](benchmarks/instant-delay.md) | 1920×1080  | 60  | per scenario |
| S-10 | Mobile canvas only, recording              | 1080×1920  | 60  | 300 s    |

## Instant Delay: encoders and systems (TASK.md 17.11c)

The delayed path is the program pipeline's store hook, the packet store,
one cursor feed per destination and the output timeline (ADR-0212,
ADR-0213, ADR-0231, ADR-0258). Each encoder and system is either
verified in a test that sends that encoder's packets through the path,
or marked untested. "Verified in tests" (2026-12-22, Windows 11 Pro
10.0.26300, debug test builds, a simulated media clock) means: payloads
leave byte for byte in stored order from a stored keyframe, nothing
before its capture time plus the delay, DTS growing on every track
across a reconnect's splice, PTS − DTS and the A/V offset as the
encoders made them, and audio under two AAC frames from each splice.
It does not mean a decode at a receiver, a real platform's ingest, a
frame time or a cost: S-09 above measures those, and has not run.

| Video / audio encoder | System | Status | Evidence |
|-----------------------|--------|--------|----------|
| rav1e AV1 (software), no audio | Windows 11 | verified in tests | `cargo test -p openrecord-tests --test instant_delay_encoders rav1e_av1_leaves` |
| rav1e AV1 + Media Foundation AAC | Windows 11 | verified in tests | `... --test instant_delay_encoders rav1e_av1_with_media_foundation_aac` |
| Media Foundation software H.264 (two B-frames) + Media Foundation AAC | Windows 11 | verified in tests | `... --test instant_delay_encoders media_foundation_h264` (it found the B-frame audio splice fixed in ADR-0213) |
| Synthetic H.264 and AAC packets over loopback RTMP | Windows 11 | verified in tests | `cargo test -p openrecord-streaming --test instant_delay_go_live --test delayed_multistream` |
| rav1e AV1 (software), no audio | Linux, macOS | untested | the first test above is not gated to Windows, but was neither built nor run on Linux or macOS |
| NVENC H.264, HEVC and AV1 (NVIDIA) | Windows | untested | GPU tests here use WARP only |
| Media Foundation hardware MFTs: AMD, Intel Quick Sync, NVIDIA | Windows | untested | no hardware MFT is opened in tests |
| Media Foundation software HEVC | Windows | untested | needs the HEVC Video Extensions |
| Opus (libopus), for WHIP | every system | untested | its 20 ms frames go through the delayed path as made-up packets only: `cargo test -p openrecord-application --lib an_opus_track_for_whip` |
| Any AAC encoder | Linux, macOS | untested | no AAC adapter exists there |
| Any hardware encoder (VA-API, VideoToolbox) | Linux, macOS | untested | no adapter exists |

## Instant Delay: content at another speed (ADR-0301)

What the Cinematic effects cost while they play (`TASK.md` 17.7d): stored
packets decoded, retimed, their sound stretched, and both encoded again.
1920 by 1080 at 60 fps, 6 Mbit/s, one stereo AAC track, 3 s of content.
2026-12-22, Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16 logical
processors), Microsoft's **software** H.264 encoder and decoder and its AAC
codecs, one run of a debug build with the crates measured at `opt-level`
3, on a machine whose processor was busy with other builds:

| Effect | Output | Pictures | Processor time | Cores while it plays | Wall time |
|---|---|---|---|---|---|
| Catch-up at 1.10x | 2.73 s | 164 | 5.44 s | 1.99 | 6.99 s |
| Catch-up at 2.00x | 1.50 s | 90 | 3.30 s | 2.20 | 6.54 s |
| Slow motion at 0.50x with the sign | 6.00 s | 360 | 6.88 s | 1.15 | 9.81 s |

The processor time holds opening the codecs. On that busy machine none of
the three was made as fast as it plays: a live stream would have gone back
to the stored packets, as it does when a run is late. An idle machine, an
NVENC session, which takes the encoding off the processor and adds an
upload and a conversion per picture, and the effect on a game were not
measured. To run it:

```text
cargo test --release -p openrecord-tests --test instant_delay_cinema -- --ignored --nocapture
```

## Goals and budgets (ADR-0326)

The goals of `TASK.md` 15.7, what shows each today, and its number. The
numbers are in [`benchmarks/budgets.json`](benchmarks/budgets.json) and
`bench check DIR` applies them to the results of a run:

```text
cargo run --release -p openrecord-tests --example bench -- check bench-results/owner/harness [--baseline DIR]
```

| Goal | Budget | Shown today by | Left |
|---|---|---|---|
| Stable 1080p60 (and 1440p60, 2160p60, Mobile, both canvases) | 59.9 frames a second into the encoder, feed to packet p95 under 16.7 ms, the canvas p99 under 8.3 ms | 1080p60 NVENC recordings at 59.1 to 60.0 fps, 0 dropped, p95 under 10 ms ([2026-12-12](#1080p60-screen-recording-gpu-and-cpu-paths-adr-0017-adr-0018)); the paced 2160p bench ([hot path](#encode-hot-path-adr-0050)) | `owner-run.ps1 harness` |
| No unbounded memory growth | 16 MiB of working set over the measured window | `soak`: recording and two destinations, memory and handles bounded, 15 s in every CI run, 5 min by hand (+0.8 MiB over 500 start and stop cycles); `recording_soak` and `rav1e_memory` ([memory with rav1e](#memory-while-recording-with-rav1e)) | the 30 min and 4 h runs (`docs/testing/hardware-test-plan.md`, section 8) |
| No avoidable frame copies | none from the screen to the encoder; one of each packet to the file | counted per device: `d3d11_transfers` and `d3d11_zero_copy` on WARP; [one packet copy](#mux-and-write-path-adr-0051) (`fmp4_writer_allocations`) | – |
| No audio drift audible in long sessions | under 1 ms from the picture | three simulated hours (`long_session`) and one with two drifting clocks (`drift_two_clocks`), `openrecord-audio` | an hour with real devices, by ear |
| No audio underrun | 0 blocks | – (12 blocks on a saturated machine, below) | `owner-run.ps1 harness` |
| Recovery of committed segments under tested faults | every committed fragment, byte for byte | `faults`, `killed_multitrack`, `salvage`, `repair` and `checksums`, `openrecord-recovery`: full disk, lost permission, removed device, power cut, killed process | – |
| No regression against the first idle run | 1.2 times its process CPU and private bytes | – | the run that becomes the baseline, then `--baseline` |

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
  [`benchmarks/audio-tracks.md`](benchmarks/audio-tracks.md); with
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

Raw files: [`benchmarks/cpu-harness-2026-12-22/`](benchmarks/cpu-harness-2026-12-22/).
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

Raw files: [`benchmarks/harness-2026-12-22-round11/`](benchmarks/harness-2026-12-22-round11/)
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
[`benchmarks/quality-2026-12-22/`](benchmarks/quality-2026-12-22/README.md).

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
[the owner's runs](#the-owners-runs-adr-0326). How many frames a second
either encoder manages is not measured here.

## Component measurements so far

Single-component measurements, not scenario results. Windows 11 Pro
10.0.26300, NVIDIA RTX 3090 Ti, release builds, 2026-12-12.

| Component | Measurement | Result | Reproduce |
|-----------|-------------|--------|-----------|
| WGC readback (ADR-0008) | GPU → CPU copy of a 3440×1440 BGRA frame | mean 5.5 ms, max 17.5 ms | `cargo test --release -p openrecord-capture --test wgc_live -- --ignored --nocapture` |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 640×360 I420 | 3.1 ms per frame | `cargo test --release -p openrecord-compositor -- --ignored --nocapture` |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 1280×720 I420 | 6.4 ms per frame | same |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 1920×1080 I420 | 12.2 ms per frame | same |
| Live recording (ADR-0011) | primary display → 640×360 AV1 (rav1e) → fMP4, 5 s | 70 frames captured (the screen changed about 14 times a second), 0 dropped, 0 encoder-busy skips, drain on stop 0.40 s | `cargo test --release -p openrecord-tests --test wgc_recording_live -- --ignored --nocapture` |
| Live recording with the 30 fps canvas (ADR-0012) | same, `LowLatency`, repeats after 50 ms | 99 frames captured, 0 dropped; 99 presented + 46 repeats = 145 encoded (29.0 fps), 4 slots skipped, 0 late; 4.97 s in the file, 23,510 bytes, 3 fragments; drain on stop 0.79 s | same |
| Durable checkpoints (ADR-0013) | live recording as above, sync and journal record at every checkpoint; NTFS on an NVMe SSD (CT2000T700) | 3 runs: sync mean 1.8–2.4 ms, max 4.7 ms; journal record mean 1.3–2.0 ms, max 4.9 ms; 4–5 checkpoints per 5 s; 0 dropped | same as the live recording |
| Idle source to file (ADR-0012) | 30 frames over 1 s then silence, `ZeroLatency`, GOP 15, 500 ms fragments | all 30 frames in complete fragments 1.24–1.26 s after the start (3 runs), while still recording; with repeats off, 15 of 30 after 10 s | `cargo test --release -p openrecord-tests --test recording_pipeline an_idle_source -- --nocapture` |
| NVENC rate control (ADR-0018) | 640×360 noise at 30 fps for 6 s, CBR, 250 ms buffer; the bound allowed by the buffer is ±4.7 % | H.264: 1007 kb/s for 1000, 4072 for 4000; HEVC: 1028 for 1000, 4081 for 4000 | `cargo test --release -p openrecord-tests --test nvenc_clips_live cbr_spends -- --nocapture` |

The converter's cost grows with the output size because of per-pixel
overhead in the area filter; a separable two-pass filter is the obvious
next step. Throughput under continuous full-screen motion is not
measured yet.

## Program preview (ADR-0028)

Whole-app measurement, not a scenario result, taken on 2026-12-13:
Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16 logical
processors), NVIDIA RTX 3090 Ti. The app ran with a scratch config
folder holding one scene: the primary display (3440×1440, 99 Hz) fitted
to the canvas, a 400×300 BMP and a 400×300 color patch. The window was
1456×939 at 100 % scale, so the PC canvas well was 614×345 pixels.
Process CPU comes from `TotalProcessorTime` over 20 s, after 8 s of
warm-up; memory is the working set and private bytes at the end of each
run. The app was on the display it captured, so the preview kept
changing.

| Build | What was shown | Process CPU, % of one core, per run | Working set / private bytes |
|-------|----------------|-------------------------------------|-----------------------------|
| release `5f9258f` | the scene, display live | 35.3, 27.7 (a), 38.0 | 120–144 / 144–166 MiB |
| release `5f9258f` | the scene with the display item hidden (drawn once) | 19.1 (b), 1.1, 0.9 | 69–77 / 86–89 MiB |
| debug `3bf29cc` (compositor and image decoders optimized) | the scene, display live | 50.0 | 183 / 184 MiB |
| debug `3bf29cc` | the Settings tab, no preview (window 1550×830) | 57.2 | 157 / 172 MiB |

(a) A menu was open in the window during this run; the script did not
open it. (b) Unexplained: the second launch after the build; no capture
of the window was kept for that run.

The debug app costs about half a core with or without the preview, so
its figures say nothing about the preview. The release runs do: a live
3440×1440 display costs about a third of one core (2.2 % of the
machine). It was not profiled; the likely costs are the read back of
every captured frame (5.5 ms per 3440×1440 frame, see above) and the
composition. The CPU renderer draws the fitted display in 5.1 ms at
640×360, 22.1 ms at 1280×720 and 41.4 ms at 1920×1080 (release,
`cargo test --release -p openrecord-compositor --lib -- --ignored --nocapture render_time`).
A preview larger than about 1280×720 therefore cannot keep 30 frames a
second on the CPU; the Direct3D 11 output that ADR-0028 lists as a
follow-up removes both the full read back and the CPU composition.

## UI rendering (ADR-0040)

The "before" figures for the design-system work of `TASK.md` section
11, taken on 2026-12-13 on the tree of the commit that adds this
section: Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16 logical
processors), Rust 1.100.1, `dev` profile (opt-level 0 for our crates and
GPUI). Nothing was optimised yet.

`cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`
opens the shell over in-memory services and a fake program preview in a
1440×900 GPUI test window (`TestAppContext`): drawn into memory, text
laid out by GPUI's `NoopTextSystem`, nothing on screen. Time is GPUI's
fake clock, advanced one 60 Hz frame at a time, each step delivering the
frame callbacks animations wait for. The second of two consecutive runs:

```text
UI render cost: GPUI test window 1440 x 900, NoopTextSystem, simulated 60 Hz frames, debug build
renders per view                                      Shell ProductionView     ScenesRail   PreviewStage   SettingsView   RecoveryView
(a) 2 s idle, preview stopped                             0              0              0              0              0              0
(b) one preview frame (+100 ms)                           1              1              1              1              0              1
(c) 100 pointer moves over the left rail                  3              3              3              3              0              3
(d) Production -> Settings (+1 s)                        16              1              1              1             15             16
(e) one slider key step (+1 s)                           10              0              0              0             10             10
allocations inside render() (element tree only: no layout, paint or child views), mean of 200 frames on Production:
  Shell          57.0 allocations, 24316.0 bytes per render
  ProductionView 139.0 allocations, 38613.0 bytes per render
allocations per frame (whole window), median of 200: 661 allocations, 130369 bytes
frame time over 200 frames (layout + element tree only, NoopTextSystem): median 2.516 ms, p95 3.004 ms
```

The render counts and allocations were identical in both runs; the
first run's frame times were a median of 2.918 ms and a p95 of 4.061 ms.

How to read it:

- A row counts the `render` calls of each view during the scenario
  (`openrecord_ui::probe`). (a) is 2 s with nothing happening, the fake
  preview stopped and the resource monitor of the in-memory services
  unavailable, so it is not the idle of the real app with live meters.
  (b) is one new frame of a running preview, counted over the 100 ms
  that follow it. (c) moves the pointer 100 times over the left rail,
  one frame apart; its points come from layout figures, not from a hit
  test. (d) clicks the Settings tab and (e) presses Right on the focused
  window-opacity slider; both count the second that follows.
- Every row renders every view on screen together: one change anywhere
  redraws the whole window from the shell down.
- The test platform draws at the end of every update that changed the
  window; a real window draws at most once per display frame, so these
  counts are upper bounds of a real window's.
- "Allocations inside render()" is what the body of `render` allocates
  while it builds the view's element tree: layout, paint and the child
  views' own renders are not in it. "Allocations per frame" is the
  whole window's draw (every render, layout, prepaint and paint), with
  the counting allocator of the test.
- Frame time is the wall-clock time of one full redraw started by a
  change of the shell. It covers the element tree and layout with no
  glyph shaping, no rasterisation and no GPU, in an unoptimised build:
  compare it with itself across changes, not with the app.
- The headless smoke test (`cargo test -p openrecord-ui --test
  headless_smoke -- --nocapture`) adds the opening: the shell renders
  twice when the window opens (the first frame of the Production tab
  asks for a second one), 8 times in all (its `until settled:` line)
  until the in-memory services have all answered, then once per change.

### Appearance page and slider, before the redesigned controls

The same test, extended on 2026-12-13 with a scenario (f) and the
Appearance lines below, run twice on the controls of the WP1 tree (the
slider, switch and segmented control of 11.3a); both runs printed the
same counts. The slider's band now carries a GPUI debug selector so the
test can find it; GPUI records selectors only in debug builds with its
test support, where each costs two allocations per render (8 per
Appearance render for the four sliders), in this table and every later
one alike.

```text
(f) 20 slider drag steps, one frame apart                39              0              0              0             39             39
Appearance page: SettingsView render() 348.0 allocations, 103288.0 bytes per render (mean of 50)
  one slider key step (+1 s), whole window: 10356 allocations, 2106982 bytes; 16 frame callbacks
  frame callbacks in the next 1 s (springs settled): 0; in 1 s after a key step with reduce motion: 0
  slider drag, renders per step: Shell 2.0, ProductionView 0.0, ScenesRail 0.0, PreviewStage 0.0, SettingsView 2.0, RecoveryView 2.0
  frame callbacks during the drag and 1 s after: 96
```

- "Appearance page" is the body of `SettingsView::render` on the
  Appearance page, redrawn 50 times with nothing changed.
- The key step counts every allocation of the whole window from the
  Right key on the focused opacity slider to 1 s later; the two springs
  of the slider (fill and thumb) asked for 16 frames in all.
- (f) presses the opacity slider's thumb, moves the pointer one percent
  to start the drag, then 20 more moves one percent apart, a frame
  between moves. Each move changes the setting (one render) and starts
  the glide (one more render on the next frame). `RecoveryView` renders
  with the shell because it is an uncached child view; the Production
  views are not on screen.

### After the redesigned controls

The same command on the redesigned controls (`TASK.md` 11.3, 11.3b),
2026-12-13, commit e39e569, debug build:
`cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`.

```text
renders per view                                      Shell ProductionView     ScenesRail   PreviewStage   SettingsView   RecoveryView
(a) 2 s idle, preview stopped                             0              0              0              0              0              0
(b) one preview frame (+100 ms)                           1              1              1              1              0              1
(c) 100 pointer moves over the left rail                  3              3              3              3              0              3
(d) Production -> Settings (+1 s)                        17              2              2              2             15             17
(e) one slider key step (+1 s)                           10              0              0              0             10             10
(f) 20 slider drag steps, one frame apart                39              0              0              0             39             39
allocations inside render() (element tree only: no layout, paint or child views), mean of 200 frames on Production:
  Shell          59.0 allocations, 24476.0 bytes per render
  ProductionView 145.0 allocations, 39789.0 bytes per render
allocations per frame (whole window), median of 200: 695 allocations, 134921 bytes
frame time over 200 frames (layout + element tree only, NoopTextSystem): median 3.558 ms, p95 4.174 ms
Appearance page: SettingsView render() 308.0 allocations, 104460.0 bytes per render (mean of 50)
  one slider key step (+1 s), whole window: 9954 allocations, 2143294 bytes; 16 frame callbacks
  frame callbacks in the next 1 s (springs settled): 0; in 1 s after a key step with reduce motion: 0
  slider drag, renders per step: Shell 2.0, ProductionView 0.0, ScenesRail 0.0, PreviewStage 0.0, SettingsView 2.0, RecoveryView 2.0
  frame callbacks during the drag and 1 s after: 96
```

- **Appearance page:** 348 to 308 allocations per `SettingsView`
  render (-11.5 %): the slider readouts come from a table built at
  compile time instead of `format!`, its springs have fixed names
  instead of formatted ones, and the setting labels are static strings
  instead of owned copies. Bytes rose 1.1 % (103288 to 104460): the
  thumb's highlight, outline and glow, the switch knob's highlight.
- **Slider key step:** 10356 to 9954 allocations in the whole window
  (-3.9 %), the same 16 frame callbacks; still 0 frame callbacks in the
  second after the springs settle, and 0 with reduced motion.
- **Drag:** still 2 renders per step of `Shell`, `SettingsView` and
  `RecoveryView` and none of the Production views; the value bubble
  adds no render (it reads GPUI's drag state while drawing).
- **Production got dearer:** `ProductionView` 139 to 145 allocations
  per render, the whole frame 661 to 695. GPUI builds the hover and
  pressed styles of every button on each render (a boxed style each)
  and registers two mouse listeners per pressed style at paint; a
  disabled button adds its key guard; the scene rail's tooltip adds its
  element state and two listeners. Shell: 57 to 59 (the tab bar's focus
  and keys, less the vector of tab labels it no longer collects). Since
  the Production views render with every preview frame (row b), this is
  paid per preview frame; row (b) itself is unchanged. (At b9545af,
  before the disabled buttons dropped their pointer guard:
  `ProductionView` 150, whole frame 705.)
- **Tab switch (d):** one more render of each Production view: pressing
  the Settings tab now focuses the tab bar on the mouse down (it is a
  Tab stop), and that frame is drawn before the click switches tabs.
- Frame-time medians ranged from 2.745 to 3.558 ms over the runs of this
  session with no code change between some of them; they are layout and
  element-tree time with no text shaping, not paint, and too noisy here
  to compare the trees.

### The Production workspace with cached views (ADR-0041)

The same command on the resizable workspace (`TASK.md` 11.5), on
2026-12-13, debug build, before its commit:
`cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`.
The scenes rail, the stage (through a host view) and the new layout
buttons are embedded with GPUI's `Entity::cached`; the test now also
fails if a preview frame renders the scenes rail, and drags the left
splitter.

```text
renders per view                                      Shell ProductionView     ScenesRail   PreviewStage   SettingsView   RecoveryView
(a) 2 s idle, preview stopped                             0              0              0              0              0              0
(b) one preview frame (+100 ms)                           1              1              0              1              0              1
(c) 100 pointer moves over the left rail                  3              3              3              3              0              3
(d) Production -> Settings (+1 s)                        17              2              2              2             15             17
(e) one slider key step (+1 s)                           10              0              0              0             10             10
(f) 20 slider drag steps, one frame apart                39              0              0              0             39             39
allocations inside render() (element tree only: no layout, paint or child views), mean of 200 frames on Production:
  Shell          59.0 allocations, 24476.0 bytes per render
  ProductionView 153.0 allocations, 42701.0 bytes per render
allocations per frame (whole window), median of 200: 648 allocations, 121490 bytes
frame time over 200 frames (layout + element tree only, NoopTextSystem): median 3.589 ms, p95 4.699 ms
one preview frame (+100 ms), renders: ScenesRail 0; inside render(): Shell 59 allocations, 24476 bytes, ProductionView 153 allocations, 42701 bytes; whole window: 730 allocations, 126246 bytes
splitter drag (120 moves over 2 s), renders per move: Shell 0.2, ProductionView 0.2, ScenesRail 0.2, PreviewStage 0.2, SettingsView 0.0, RecoveryView 0.2
  workspace saves during the drag and 400 ms after: 1
```

Lines (e), (f) and the Appearance lines were unchanged and are left
out.

- **Preview frame (b):** the scenes rail no longer renders (1 to 0). The
  shell and the Production view still render once each: GPUI re-renders
  every view above a notified one, cached or not, and the stage is
  notified by its preview frames.
- **Per preview frame**, the shell's render allocates as before (59
  allocations) and the Production view's 153 instead of 145 (+5.5 %):
  the container query that lays the workspace out, the mixer's dock
  button and the three splitters' parts. The four layout buttons, their
  tooltips and listeners are in their own cached view: built in the
  Production view's render, they cost 49 more allocations per render
  (202 measured in an earlier run of this session).
- **Whole frame** (a change of the shell, median of 200): 695 to 648
  allocations (-6.8 %), 134921 to 121490 bytes (-10.0 %): the scenes
  rail and the layout buttons are not rebuilt.
- **One preview frame and the 100 ms after it**, whole window: 730
  allocations, 126246 bytes. This line is new; there is no figure
  before it.
- **Splitter drag:** 0.2 renders of each Production view per pointer
  move: the layout changes, and the window redraws, only when the size
  reaches a new whole pixel (20 px over 120 moves). The settings view is
  not drawn. The workspace was saved once, 400 ms after the drag.
- The first change of the shell after the window settles still renders
  the scenes rail once (`headless_smoke`); the next changes render it no
  more. Why the first one does is not established yet.

## Program preview on the GPU (ADR-0030)

Component and whole-path measurements, not scenario results, taken on
2026-12-13: Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16 logical
processors), NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140) on the
default adapter, primary display 3440×1440 at 99 Hz. Ordinary desktop
applications were open. The source is a 3440×1440 display fitted into
the preview (letterboxed). Times are means, with p95 where given.

### Before: the CPU renderer

`CpuPreviewRenderer` alone, 30 frames each, release (`cargo test
--release -p openrecord-compositor --lib -- --ignored --nocapture
render_time`): 3.77 ms at 640×360, 15.66 ms at 1280×720, 38.28 ms at
1920×1080.

Through the preview service, on the instrumented baseline (`ec43e34`,
before any renderer change), release, 10 s per size (`cargo test
--release -p openrecord-tests --test preview_live -- --ignored
--nocapture --test-threads=1`). The service ticks 30 times a second and
draws when an input changed. "Synthetic" is a 3440×1440 capture that
changes 60 times a second, stamped when it is queued, so its ages are
exact. "Live" is the primary display through Windows.Graphics.Capture
with the read back of ADR-0008; it delivers a frame only when the screen
changes, so its counts depend on what the screen did.

| Source | Preview | Published a second | Render | Capture → published (p95) |
|--------|---------|--------------------|--------|---------------------------|
| synthetic | 640×360 | 30.0 | 4.49 ms | 15.90 ms (22.19) |
| synthetic | 1280×720 | 30.0 | 19.00 ms | 32.93 ms (38.22) |
| synthetic | 1920×1080 | 20.0 | 45.62 ms | 75.24 ms (118.58) |
| synthetic | 2560×1440 | 12.0 | 75.70 ms | 142.72 ms (203.32) |
| live | 640×360 | 12.8 | 4.50 ms | 27.72 ms (46.56) |
| live | 1280×720 | 1.3 | 16.45 ms | 46.07 ms (74.31) |
| live | 1920×1080 | 1.4 | 40.45 ms | 73.30 ms (92.17) |
| live | 2560×1440 | 3.5 | 69.63 ms | 105.53 ms (127.03) |

The live capture's read back took 7.6 to 8.4 ms a frame in its
callback.

### After: the Direct3D 11 renderer's stages

`D3d11PreviewRenderer` alone, 300 frames per row after 30 to warm up
(`cargo test [--release] -p openrecord-compositor --test
d3d11_preview_measure -- --ignored --nocapture --test-threads=1`).
"GPU texture" is the display as a texture of the renderer's device, as
a capture on that device delivers it; "CPU frame" is the display as the
read-back capture delivers it, uploaded for every frame. Columns:

- GPU: drawing the layers, then making the BGRA rows and copying them
  into the staging ring, from timestamp queries (an upload's GPU work is
  in neither);
- submit: CPU time of `submit` (the upload included);
- mapped: from `submit` returning to the rows mapped, the wait for the
  GPU included; copy: the mapped rows copied out;
- render: `render` as the service calls it, returning new rows each
  frame; publish: the copy into an `Arc<[u8]>` that the service makes;
  end to end: both.

Submit, mapped and copy come from a submit and a read into a reused
buffer; render is timed apart, on the next frame, and its extra time is
mostly writing into a fresh buffer. All times in ms.

Release, on `b36507d`:

| Source | Preview | GPU: draw + rows | Submit | Mapped | Copy | Render | Publish | End to end (p95) |
|--------|---------|------------------|--------|--------|------|--------|---------|------------------|
| GPU texture | 640×360 | 0.095 + 0.042 | 0.080 | 0.287 | 0.055 | 0.552 | 0.170 | 0.723 (1.129) |
| GPU texture | 1280×720 | 0.067 + 0.160 | 0.074 | 0.404 | 0.209 | 1.048 | 1.025 | 2.074 (2.735) |
| GPU texture | 1920×1080 | 0.127 + 0.357 | 0.075 | 0.679 | 0.467 | 1.991 | 2.190 | 4.182 (5.044) |
| GPU texture | 2560×1440 | 0.215 + 0.628 | 0.080 | 1.033 | 1.023 | 3.327 | 3.967 | 7.295 (8.280) |
| CPU frame | 640×360 | 0.095 + 0.044 | 1.739 | 0.978 | 0.063 | 2.875 | 0.170 | 3.045 (3.797) |
| CPU frame | 1280×720 | 0.065 + 0.161 | 1.806 | 1.074 | 0.271 | 3.457 | 1.054 | 4.511 (5.288) |
| CPU frame | 1920×1080 | 0.125 + 0.596 | 1.916 | 1.685 | 0.676 | 4.941 | 2.518 | 7.459 (9.109) |
| CPU frame | 2560×1440 | 0.214 + 0.973 | 2.011 | 2.536 | 1.207 | 6.780 | 4.422 | 11.203 (13.246) |

Debug, on `b36507d`. The dev profile builds `openrecord-compositor` at
`opt-level = 3` (see `Cargo.toml`) and the rest is Direct3D calls and
copies, so debug and release are close:

| Source | Preview | GPU: draw + rows | Submit | Mapped | Copy | Render | Publish | End to end (p95) |
|--------|---------|------------------|--------|--------|------|--------|---------|------------------|
| GPU texture | 640×360 | 0.094 + 0.042 | 0.082 | 0.274 | 0.067 | 0.546 | 0.157 | 0.704 (1.154) |
| GPU texture | 1280×720 | 0.066 + 0.160 | 0.088 | 0.398 | 0.258 | 1.160 | 1.103 | 2.264 (3.452) |
| GPU texture | 1920×1080 | 0.126 + 0.464 | 0.088 | 0.752 | 0.475 | 2.076 | 2.212 | 4.289 (5.049) |
| GPU texture | 2560×1440 | 0.215 + 0.842 | 0.099 | 1.274 | 1.148 | 3.632 | 4.287 | 7.919 (9.435) |
| CPU frame | 640×360 | 0.093 + 0.043 | 1.443 | 0.967 | 0.081 | 2.591 | 0.169 | 2.760 (3.417) |
| CPU frame | 1280×720 | 0.066 + 0.311 | 1.582 | 1.458 | 0.286 | 3.601 | 1.060 | 4.661 (6.299) |
| CPU frame | 1920×1080 | 0.126 + 0.530 | 1.725 | 1.830 | 0.630 | 4.800 | 2.425 | 7.225 (9.154) |
| CPU frame | 2560×1440 | 0.386 + 0.774 | 1.794 | 2.533 | 1.153 | 6.738 | 4.424 | 11.163 (13.163) |

Throughput at 1920×1080, unthrottled for 10 s, from four animated
3440×1440 GPU textures, one copied into the display texture before each
frame:

| Build | Pipelined: submit N, read N − 1, ring of 3 | Blocking: `render` |
|-------|--------------------------------------------|--------------------|
| release | 12,775 frames, 1277 fps (0.783 ms a frame) | 4,325 frames, 432 fps (2.312 ms) |
| debug | 12,921 frames, 1292 fps (0.774 ms a frame) | 4,477 frames, 448 fps (2.234 ms) |

Two earlier release runs that day gave 1198 and 1329 fps pipelined, 392
and 440 fps blocking.

Against the target of well under 4 ms for a 1080p frame: from a GPU
texture the renderer returns the frame in 2.0 ms (0.5 ms of GPU work,
0.8 ms a frame when pipelined); the service's publish copy brings that
to 4.2 ms. From the read-back CPU frame that the app's capture delivers
today, the upload makes it 4.9 ms (7.5 ms with the publish copy), which
misses the target.

### After: through the preview service

The same harness as the baseline, on `b36507d`, both renderers in the
same session. The app ships this path: the preview's capture still
reads every frame back (the service takes CPU frames only), and the GPU
renderer uploads it.

| Source | Renderer | Preview | Published a second | Render | Capture → published (p95) |
|--------|----------|---------|--------------------|--------|---------------------------|
| synthetic | CPU | 640×360 | 30.0 | 4.67 ms | 17.74 ms (22.34) |
| synthetic | CPU | 1280×720 | 30.0 | 18.67 ms | 32.75 ms (38.53) |
| synthetic | CPU | 1920×1080 | 21.1 | 43.20 ms | 69.93 ms (80.96) |
| synthetic | CPU | 2560×1440 | 12.8 | 70.38 ms | 131.75 ms (143.08) |
| synthetic | GPU | 640×360 | 29.9 | 4.08 ms | 18.13 ms (23.44) |
| synthetic | GPU | 1280×720 | 30.0 | 4.42 ms | 18.31 ms (24.61) |
| synthetic | GPU | 1920×1080 | 30.0 | 5.88 ms | 20.86 ms (27.76) |
| synthetic | GPU | 2560×1440 | 30.0 | 7.81 ms | 25.95 ms (32.72) |
| live | CPU | 640×360 | 25.3 | 4.73 ms | 29.56 ms (47.03) |
| live | CPU | 1280×720 | 25.3 | 17.80 ms | 43.70 ms (60.21) |
| live | CPU | 1920×1080 | 21.8 | 40.05 ms | 71.62 ms (92.54) |
| live | CPU | 2560×1440 | 13.0 | 66.51 ms | 104.69 ms (127.21) |
| live | GPU | 640×360 | 25.5 | 4.95 ms | 29.40 ms (45.39) |
| live | GPU | 1280×720 | 23.5 | 7.45 ms | 36.08 ms (62.87) |
| live | GPU | 1920×1080 | 25.3 | 7.14 ms | 35.96 ms (54.87) |
| live | GPU | 2560×1440 | 25.4 | 8.29 ms | 37.62 ms (53.58) |

The live capture's read back took 4.9 to 7.9 ms a frame in its
callback.

Debug, same harness and code. Other programs were using the GPU during
these runs (`nvidia-smi` showed it 27 to 41 % busy with nothing of mine
running), and the live rows are disturbed: during the live GPU run at
1920×1080 the capture's read back averaged 28 ms a frame instead of 5
to 11 ms. An earlier debug run was disturbed more (for example 96 ms of
render a frame with the GPU renderer at 1920×1080) and is not used.

| Source | Renderer | Preview | Published a second | Render (ms) | Capture → published, ms (p95) |
|--------|----------|---------|--------------------|-------------|-------------------------------|
| synthetic | CPU | 640×360 | 30.0 | 4.49 | 12.95 (22.29) |
| synthetic | CPU | 1280×720 | 30.0 | 17.97 | 27.19 (37.59) |
| synthetic | CPU | 1920×1080 | 21.6 | 42.17 | 67.63 (82.76) |
| synthetic | CPU | 2560×1440 | 10.8 | 83.46 | 160.94 (206.35) |
| synthetic | GPU | 640×360 | 30.0 | 4.92 | 15.57 (28.33) |
| synthetic | GPU | 1280×720 | 28.9 | 6.25 | 24.48 (37.19) |
| synthetic | GPU | 1920×1080 | 29.0 | 7.41 | 16.93 (33.55) |
| synthetic | GPU | 2560×1440 | 30.0 | 8.55 | 20.91 (34.68) |
| live | CPU | 640×360 | 23.8 | 4.91 | 24.73 (40.23) |
| live | CPU | 1280×720 | 22.1 | 21.07 | 45.15 (71.57) |
| live | CPU | 1920×1080 | 16.2 | 51.20 | 86.27 (145.30) |
| live | CPU | 2560×1440 | 11.2 | 77.83 | 121.72 (214.83) |
| live | GPU | 640×360 | 22.4 | 4.18 | 19.70 (35.18) |
| live | GPU | 1280×720 | 21.5 | 9.04 | 35.74 (70.22) |
| live | GPU | 1920×1080 | 18.6 | 10.16 | 68.63 (156.59) |
| live | GPU | 2560×1440 | 24.3 | 9.14 | 34.58 (51.36) |
 With the GPU renderer every size keeps the service's 30 frames
a second; the time from capture to the UI is then mostly the wait for
the next 30 fps tick (11.6 to 13.8 ms on average with the synthetic
source) and, for a live display, the read back. A first run of the same
harness, partly while a build was running, gave the same picture.

Live ages are measured from the frame's Windows.Graphics.Capture stamp,
its presentation time, not from its arrival. In the run below, frames
reached the consumer 1.6 to 2.2 ms before their stamp on average
(between 10.6 ms after and 7.4 ms before it), so live ages are about
2 ms short of the time since the frame arrived.

### Zero copy: Windows capture textures into the renderer

`gpu_capture_into_the_gpu_preview` (same command) bypasses the service:
the primary display is captured as textures of the renderer's device
(60 frames a second requested, no cursor), and each frame is drawn as
soon as it arrives, then copied into an `Arc<[u8]>`. Release, 10 s per
size, `b36507d`.

| Preview | Frames drawn a second | Arrival → published (p95) | Capture's GPU copy | Frames read back |
|---------|-----------------------|---------------------------|--------------------|------------------|
| 640×360 | 48.0 | 0.67 ms (1.01) | 0.071 ms | 0 |
| 1280×720 | 48.3 | 2.21 ms (2.77) | 0.074 ms | 0 |
| 1920×1080 | 49.0 | 4.60 ms (5.51) | 0.065 ms | 0 |
| 2560×1440 | 48.8 | 8.03 ms (9.56) | 0.060 ms | 0 |

The capture delivered 48 to 49 frames a second (60 requested, the screen
changing); the renderer drew every one.

### In the app

My own release instance (the code of `b36507d`), with a scratch
configuration folder whose scene fits the primary display into the
canvas, started and closed with `WM_CLOSE` after 7 to 25 s, nothing
clicked.
The log said `the program preview draws on the GPU` (device and shaders
ready 51 to 140 ms after the first frame was asked for, in 11 starts), and
`TimedPreviewRenderer` logged a summary every 5 s. The stage's preview
was 613×344 pixels. Means of render per 5 s summary:

| Run | Renderer | Render means (ms) | Renders a second |
|-----|----------|-------------------|------------------|
| 1 | GPU | 18.5, 51.5, 45.4, 55.9 | 7 to 14 |
| 2 | GPU | 12.5, 16.9, 19.8, 14.5, 13.3 | 13 to 19 |
| A | GPU | 4.3, 5.3, 4.3, 5.4, 7.4 | 24 to 25 |
| B | CPU | 3.8, 3.9, 4.1, 4.1, 4.1 | 24 to 25 |
| C | GPU | 4.1, 3.7, 3.7, 4.5, 4.5 | 23 to 26 |
| D | CPU | 6.8, 6.3, 5.8, 11.6, 12.9, 8.8 | 12 to 22 |

Runs A to D alternated, on a build with a temporary switch to the CPU
renderer and a probe of where the GPU renderer's time went (neither
committed): the time outside the wait for the rows, mostly uploading
the 3440×1440 frame, was 2.3 to 3.6 ms on average, and the wait 1.1 to
3.7 ms. I did not
find why runs 1 and 2, minutes earlier, were slower: `nvidia-smi` showed
the GPU 6 to 41 % busy during run 2 (27 to 41 % before any instance was
started), and a run of `d3d11_preview_measure` started during a third
instance saw its own waits for the rows rise to 2.4 ms on average (p95
13.8 ms) at 640×360 while that instance's renders averaged 15 to 21 ms,
then both returned to normal. So at the size the app showed here, and
while the capture delivers CPU frames, the GPU renderer is about as
fast as the CPU renderer; it is faster from 1280×720 up (tables above),
and the upload goes away once the capture delivers textures (phase 2).

In 3 of 19 closes the process ended with an access violation
(0xC0000005) after the preview had stopped: 2 of 11 with the GPU
renderer, 1 of 8 with the CPU switch, which never creates the Direct3D
device. Not investigated, and not checked on `main`.

### What limits the frames shown

The renderer is not the limit any more. In order along the path:

- Windows.Graphics.Capture delivers a frame only when the screen
  changes, at most at the display's refresh rate (99 Hz here), and at
  most at the session's minimum update interval, which follows the
  preview's frame rate (30 a second in the app).
- The preview's capture reads every frame back to the CPU (5 to 8 ms a
  3440×1440 frame in its callback) because the service takes CPU frames
  only.
- The preview service draws on a 30 fps tick, so a frame waits for the
  next tick: half a tick on average.
- The service copies each rendered frame into a new `Arc<[u8]>`: 2.2 ms
  at 1920×1080, 4.0 ms at 2560×1440 (the "publish" column above). New
  multi-megabyte buffers are fresh pages, which the first write faults
  in.
- The stage polls for a new frame and then waits 33 ms before polling
  again, so it polls fewer than 30 times a second. It copies each
  frame into a new GPUI image and drops the previous one.
- The GPUI window presents at its own rate.

## 1080p60 screen recording: GPU and CPU paths (ADR-0017, ADR-0018)

Whole-pipeline measurement, not a scenario result: it records whatever
the screen shows, so the content differs from run to run.

- **Machine.** Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16
  logical processors), 64 GiB, NVIDIA RTX 3090 Ti with driver 621.40
  (NVENC API 13.1). Source: the primary display, 3440×1440. Release
  build, 2026-12-12.
- **Load.** No build running. Ordinary desktop applications open (a game
  client, voice chat, an audio mixer, a browser). The whole-system CPU
  column shows the load during each run.
- **Settings.** Canvas 1920×1080 at 60 fps, BT.709 limited range,
  keyframe every 120 frames, no B-frames, `LowLatency`, fragmented MP4
  with a recovery journal synced at every checkpoint, 15 s per run, 3
  runs per path.
  - GPU path: Windows.Graphics.Capture textures, the Direct3D 11
    compositor (NV12), NVENC with CBR 12,000 kb/s (1 s buffer), preset
    `Balanced`. No frame is copied to the CPU.
  - CPU path: the capture copied to the CPU (the ADR-0008 readback), the
    CPU converter (I420), rav1e AV1 at `UltraFast` with VBR 12,000 kb/s
    average.
- **Columns.**
  - "Captured" is frames Windows.Graphics.Capture delivered. It delivers
    one only when the screen changes, and the canvas repeats the last
    frame to keep 60 fps.
  - "Latency" runs from handing a frame to the encoder to receiving its
    packet.
  - "Process CPU" is the test process's CPU time over the run, in % of
    one core.
  - "GPU 3D / enc" is `nvidia-smi dmon` for the whole GPU and every
    process, so it is not Open Record's alone.
  - Every file was decoded in full by Media Foundation, picture count
    checked, and then deleted.

| Path | Run | Captured fps | Encoded fps | Dropped at source | Latency mean / p95 (ms) | Process CPU | System CPU | GPU 3D / enc (mean %) | Achieved kb/s | Stop drain |
|------|-----|--------------|-------------|-------------------|-------------------------|-------------|------------|-----------------------|---------------|------------|
| NVENC H.264 | 1 | 38.3 | 60.0 | 0 | 6.07 / 8.63 | 3 % | 21.6 % | 28 / 31 | 3,443 | 22 ms |
| NVENC H.264 | 2 | 42.1 | 59.7 | 0 | 4.62 / 6.51 | 4 % | 44.2 % | 24 / 21 | 8,373 | 12 ms |
| NVENC H.264 | 3 | 1.9 | 59.7 | 0 | 6.06 / 9.63 | 1 % | 20.7 % | 24 / 43 | 4,167 | 19 ms |
| NVENC HEVC | 1 | 1.5 | 59.6 | 0 | 7.89 / 9.66 | 1 % | 17.7 % | 23 / 42 | 2,684 | 56 ms |
| NVENC HEVC | 2 | 1.8 | 59.5 | 0 | 7.23 / 9.54 | 1 % | 13.9 % | 21 / 44 | 2,712 | 16 ms |
| NVENC HEVC | 3 | 2.3 | 59.1 | 0 | 7.42 / 9.41 | 1 % | 17.6 % | 19 / 40 | 2,760 | 13 ms |
| rav1e AV1 | 1 | 3.5 | 3.9 | 527 | 5,950 / 8,555 | 124 % | 23.4 % | 26 / 0 | 557 | 10.2 s |
| rav1e AV1 | 2 | 3.5 | 3.8 | 506 | 6,074 / 8,921 | 124 % | 22.6 % | 28 / 0 | 565 | 10.3 s |
| rav1e AV1 | 3 | 3.5 | 3.8 | 536 | 6,210 / 9,104 | 124 % | 30.4 % | 30 / 0 | 550 | 10.9 s |

What the runs show:

- **NVENC keeps 60 fps.** Both NVENC paths encoded 59.1 to 60.0 fps with
  no frame dropped at the source and none late. The files hold 14.92 to
  15.00 s of the 15 s recorded: the canvas starts at the first captured
  frame, and it skipped 0 slots in the H.264 runs and 2 to 8 in the
  HEVC runs.
  Encode latency stayed under 10 ms at p95, and the test process used 1
  to 4 % of one core.
- **Achieved bitrate is below the 12,000 kb/s target.** Open Record sets
  no NVENC option that pads the stream, and a mostly static screen cost
  less than the target. On noise, CBR spends the target within 3 %
  (`cbr_spends_the_configured_bitrate_on_noise` above).
- **Screen activity varied.** The screen changed 38 to 42 times a second
  in H.264 runs 1 and 2, and 1.5 to 2.3 times a second in the others.
  This is not a full-motion benchmark: continuous full-screen motion
  (scenario S-02 with a synthetic source) is still to be measured.
- **The CPU path cannot keep up at 1080p60.** rav1e at `UltraFast`
  encoded under 4 fps. Its bounded queues dropped over 500 captured
  frames per run, latency reached 6 s on average, and draining on stop
  took 10 s. The software AV1 fallback suits lower resolutions, as the
  640×360 recording above shows. Media Foundation still decoded every
  picture it wrote.

Reproduce (the recordings are written to the Cargo target temporary
directory and deleted after each run):

```text
OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1
```

### Audio mix cost per 10 ms block (ADR-0021)

AMD Ryzen 7 7800X3D, Windows 11 Pro 10.0.26300, rustc 1.100.1, release
build, 2026-12-12. Reproduce with
`cargo test --release -p openrecord-audio --test bench_mix -- --ignored --nocapture`.

Four loopback inputs on simulated devices (two at 48 kHz stereo, two at
44.1 kHz stereo that need sample-rate conversion), drift correction on
as in production, so every input goes through the resampler; a Master
bus fed by every input; N stereo tracks, each fed by every input
(4 + 4N connections, gain 0.5, faders 0.8); meters on every node. Each
run times `run_block` alone (pull from the input rings, resample, render
the graph, meter) over 60,000 blocks (10 minutes of audio) after 300
blocks of warm-up. The benchmark thread runs at normal priority, not
with the mixer thread's MMCSS "Pro Audio" class, so the maximum column
includes preemptions by the operating system. "Allocations" counts the
benchmark thread's allocations inside the timed calls; "preallocated
bytes" is the engine's own count of what it allocates up front (mixer
buffers, parameter bank, meter bank, rings); "graph bytes" is the size
of the compiled graph; "heap after warm-up" is the whole test process's
live heap.

Output as printed:

| tracks | run | min µs | median µs | p95 µs | max µs | mean µs | % of real time | allocations | preallocated bytes | graph bytes | heap after warm-up |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | 73.40 | 76.40 | 131.20 | 1153.4 | 89.95 | 0.899 % | 0 | 507904 | 46904 | 3732682 |
| 1 | 2 | 72.60 | 75.00 | 128.30 | 1783.1 | 86.95 | 0.869 % | 0 | 507904 | 46904 | 3732682 |
| 1 | 3 | 72.60 | 74.90 | 125.10 | 641.1 | 85.31 | 0.853 % | 0 | 507904 | 46904 | 3732682 |
| 2 | 1 | 74.30 | 78.10 | 129.40 | 711.9 | 89.90 | 0.899 % | 0 | 507904 | 54840 | 3741354 |
| 2 | 2 | 73.80 | 77.10 | 130.60 | 694.6 | 88.35 | 0.883 % | 0 | 507904 | 54840 | 3741354 |
| 2 | 3 | 73.80 | 76.90 | 129.00 | 5581.7 | 88.84 | 0.888 % | 0 | 507904 | 54840 | 3741354 |
| 6 | 1 | 79.20 | 84.40 | 139.90 | 693.9 | 96.13 | 0.961 % | 0 | 507904 | 86584 | 3777226 |
| 6 | 2 | 79.60 | 84.80 | 137.50 | 686.3 | 95.44 | 0.954 % | 0 | 507904 | 86584 | 3777226 |
| 6 | 3 | 80.30 | 85.60 | 138.60 | 3240.4 | 96.98 | 0.970 % | 0 | 507904 | 86584 | 3777226 |
| 8 | 1 | 82.30 | 86.60 | 144.80 | 1156.7 | 99.90 | 0.999 % | 0 | 507904 | 102456 | 3797482 |
| 8 | 2 | 83.10 | 87.40 | 143.40 | 3169.0 | 100.04 | 1.000 % | 0 | 507904 | 102456 | 3797482 |
| 8 | 3 | 82.00 | 86.10 | 143.50 | 972.6 | 98.82 | 0.988 % | 0 | 507904 | 102456 | 3797482 |
| 16 | 1 | 92.80 | 98.70 | 159.20 | 3273.2 | 111.91 | 1.119 % | 0 | 507904 | 165944 | 3872714 |
| 16 | 2 | 93.40 | 97.60 | 161.00 | 3099.5 | 111.32 | 1.113 % | 0 | 507904 | 165944 | 3872714 |
| 16 | 3 | 93.00 | 99.00 | 161.70 | 4133.3 | 113.18 | 1.132 % | 0 | 507904 | 165944 | 3872714 |

The median is about 74 µs plus about 1.5 µs per track (four stereo
connections and a meter each): about 76 µs with one track and about
98 µs with sixteen, about 1 % of the 10 ms budget. How the fixed part
splits between resampling, reading the input rings and the Master bus
was not measured. The spread between p95 and the maximum is scheduling, not work:
it is not reproducible from run to run. Not measured: a real device
backend, the mixer thread at its real priority, and taps.

### AAC encode cost per 10 ms block (ADR-0022)

AMD Ryzen 7 7800X3D, Windows 11 Pro 10.0.26300, rustc 1.100.1, release
build, 2026-12-12. Reproduce with
`cargo test --release -p openrecord-audio-codecs --test bench_aac -- --ignored --nocapture`.

The Media Foundation AAC-LC encoder (`MfAacEncoder`) encodes 60 s of
synthetic audio (a tone per channel plus low noise) fed in 480-frame
engine blocks, as a recording feeds it; each row times `feed` + `drain`
per block. The encoder emits a packet every 1024 samples, so about one
block in two does the coding work: the median is mostly buffering and
the p95 is the cost of a block that codes a frame. The last row runs
six stereo encoders one after the other on the same thread (a recording
runs each on its own thread). Three runs; the third as printed:

| setting | min µs | median µs | p95 µs | max µs | mean µs | % of real time | packets | bytes/s |
|---|---|---|---|---|---|---|---|---|
| 1 ch, 96 kbit/s | 1.8 | 2.6 | 58.2 | 1126.8 | 26.7 | 0.267 % | 2813 | 12004 |
| 2 ch, 160 kbit/s | 3.1 | 4.8 | 148.1 | 1229.9 | 65.0 | 0.650 % | 2813 | 20008 |
| 6 ch, 768 kbit/s | 8.6 | 12.0 | 367.8 | 1245.8 | 162.4 | 1.624 % | 2813 | 96025 |
| 6 × 2 ch, 160 kbit/s | 19.2 | 35.2 | 792.9 | 7304.1 | 332.9 | 3.329 % | 16878 | 120046 |

Across the three runs the share of real time was 0.263 to 0.269 % (mono),
0.649 to 0.664 % (stereo), 1.622 to 1.633 % (5.1) and 3.33 to 3.49 % (six
stereo tracks). The output rate matches the requested bitrate (20,008
bytes/s for 160 kbit/s). Not measured: the first-frame start-up cost of
an encoder (it is opened before the recording starts), other CPUs, and
the encoder under the load of a running capture.

### Audio with 1, 2, 6, 8 and 16 tracks: engine, taps, encoders, latency

Latency per path against the latency planners, the threaded engine,
effect chains, and encoding overhead and memory with one encoder thread
per track (Media Foundation's own memory included) are measured in
[`benchmarks/audio-tracks.md`](benchmarks/audio-tracks.md).

AMD Ryzen 7 7800X3D, Windows 11 Pro 10.0.26300, rustc 1.100.1, release
builds, 2026-12-22. Other builds and tests shared the machine: an
earlier run of the same benchmarks during heavy compilation was up to
1.8 times slower, so read these as upper figures.

**Engine.** `cargo test --release -p openrecord-audio --test bench_tracks -- --ignored --nocapture`.
Five sources on simulated devices (two 48 kHz, two 44.1 kHz microphones
drifting by +60 and -40 ppm with ±0.5 ms of timestamp jitter, one 48 kHz
source clicking every 1.0037 s), drift correction on; a Master bus and
N stereo tracks, each fed by every source; meters on every node; a tap
on the Master bus and on every track, drained after every block. 30,000
blocks (5 minutes) per run after 300 of warm-up, three runs per row;
ranges are over the three runs.

| tracks | `run_block` median µs | with `pump_taps` median µs | mean, % of real time | allocations in `run_block` | graph bytes | live heap after warm-up |
|---|---|---|---|---|---|---|
| 1 | 94.2 to 95.5 | 95.5 to 96.7 | 1.04 to 1.05 % | 0 | 54,884 | 6,252,306 |
| 2 | 96.7 to 97.5 | 98.6 to 99.6 | 1.08 to 1.10 % | 0 | 62,884 | 7,046,180 |
| 6 | 108.2 to 110.8 | 112.8 to 115.2 | 1.23 to 1.26 % | 0 | 94,884 | 10,219,708 |
| 8 | 111.7 to 111.9 | 117.5 to 117.7 | 1.29 to 1.30 % | 0 | 110,884 | 11,805,632 |
| 16 | 131.6 to 133.0 | 142.8 to 144.5 | 1.53 to 1.64 % | 0 | 174,884 | 18,154,416 |

About 92 µs plus 2.5 µs per track for the mix, and about 0.65 µs per
tap for the copy into frames. The engine preallocates 805,376 bytes
whatever the track count. Each tapped track adds about 0.79 MB of heap,
nearly all of it the tap's ring (200 blocks of stereo `f32`, 768,000
bytes). Latency, on 296 clicks per run that fall at every place in a
block: from a click's true capture time to the media-clock time its
block reached the tap of track 1, 30.08 to 40.00 ms, median 35.08 ms
(the configured 30 ms, plus the rest of the 10 ms block). The manual
driver does not move the clock while it renders, so compute time is
the columns above, not part of this. Every click landed at its capture
time to the sample. Not measured: real devices, the mixer thread at its
real priority, and the tap thread's 5 ms wake-up in the threaded engine.

**Encoders.** `cargo test --release -p openrecord-audio-codecs --test bench_tracks -- --ignored --nocapture`.
One stereo encoder per track fed 30 s of a tone per track plus low noise
in 480-frame blocks; each block times `feed` + `drain` of every track's
encoder one after the other on one thread, so this is the total CPU
work (a recording runs each track's encoder on its own thread). Mean
time per block as a share of real time, ranges over three runs:

| tracks | 16-bit PCM | 16-bit FLAC | AAC-LC 160 kbit/s (Media Foundation) |
|---|---|---|---|
| 1 | 0.036 to 0.061 % | 0.63 % | 0.64 to 0.74 % |
| 2 | 0.071 to 0.082 % | 1.27 to 1.37 % | 1.33 to 1.44 % |
| 6 | 0.21 to 0.22 % | 3.87 to 3.95 % | 4.15 to 4.27 % |
| 8 | 0.29 % | 5.12 to 5.47 % | 5.35 to 5.50 % |
| 16 | 0.58 to 0.64 % | 10.2 to 10.5 % | 10.8 to 11.3 % |

Per track that is about 3.5 to 4 µs per block for PCM (6 µs for the
first run of one track), 63 to 68 µs for FLAC and 64 to 74 µs for AAC. FLAC codes a 4096-sample frame at once, so its cost comes
in bursts: with 16 tracks on one thread the 95th percentile block took
8.2 to 8.4 ms and the slowest 11.1 to 13.0 ms, more than the 10 ms it
stands for. Encoder latency: PCM puts out its first packet after 1,440
input frames (30 ms), FLAC after 4,320 (90 ms) and AAC after 3,360
(70 ms); the AAC encoder's own round-trip measure of its priming gives
0 samples, as in `mf_aac_roundtrip`. Rust heap held per open encoder
with no packet alive: 10,152 bytes for PCM, 131,640 for FLAC and about
2,400 for AAC, whose codec memory is Media Foundation's and is not
counted. Output: 192,000, about 126,000 and 20,016 bytes/s per track.

## Encode hot path (ADR-0050)

Component and pipeline measurements of the GPU recording path with
synthetic sources, not scenario results.

- **Machine.** Windows 11 Pro 10.0.26300, AMD Ryzen 7 7800X3D (16
  logical processors), 64 GiB, NVIDIA RTX 3090 Ti, driver 621.40.
  rustc 1.100.1, release builds, 2026-12-13.
- **Bench.** `tests/tests/encode_hot_path_bench.rs` (module docs list
  its tests). Sources are 8 BGRA textures with gradients and moving
  16×16 blocks of noise, so every frame differs from the one before.
  `a_direct_encode` drives the Direct3D 11 compositor and NVENC directly
  on one thread: 600 frames paced at 60 fps, then back to back.
  `c_e2e` runs a synthetic 60 fps GPU capture for 10 s through
  `Recording::start` (canvas, compositor, NVENC, fragmented MP4 with a
  journal synced at every checkpoint). `d_depth` feeds up to 1, 2, 3 or
  5 frames before draining. "Thread CPU" comes from `GetThreadTimes`,
  whose resolution here is one scheduler tick (15.6 ms) over the run, so
  figures under 0.1 ms per frame are coarse.
- **Settings.** LL: `LatencyMode::LowLatency`, `QualityPreset::Balanced`
  (NVENC P4), CBR (12, 24 and 40 Mb/s at 1080p, 1440p and 2160p), no
  B-frames. HQ: HEVC, `LatencyMode::HighQuality`,
  `QualityPreset::HighQuality` (P6), constant quality 23, two B-frames.
  Keyframe every 120 frames.

### Before: `7af8869` with the bench

The bench was then not yet committed; `9b7b473` committed it after
these runs with one more printed note (approximate matching, below).
Three runs each, in this order:

```text
OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test encode_hot_path_bench a_direct_encode -- --ignored --nocapture --test-threads=1
OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test encode_hot_path_bench d_depth -- --ignored --nocapture --test-threads=1
OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test encode_hot_path_bench c_e2e -- --ignored --nocapture --test-threads=1
```

At the start of each run, nvidia-smi showed one NVENC session of
another application at 3 to 4 fps (two sessions at 16 fps before the
third `d_depth` run); the encoder utilization it printed (up to 100 %)
covers the second before, so it includes the end of the previous run.

`a_direct_encode`, back to back (fps per run) and allocations of
`feed` + `drain`:

| Case | Run 1 | Run 2 | Run 3 | Allocations per frame | Bytes per frame | Largest |
|------|-------|-------|-------|-----------------------|-----------------|---------|
| 1080p H.264 LL | 324.6 | 314.3 | 295.5 | 3.00 | 43,273 | 44,434 |
| 1080p HEVC LL | 234.4 | 228.9 | 262.3 | 3.00 | 30,993 | 32,733 |
| 1080p HEVC HQ | 162.4 | 162.0 | 163.1 | 3.00 | 38,738 | 77,439 |
| 1440p H.264 LL | 211.5 | 208.7 | 227.2 | 3.00 | 60,610 | 64,462 |
| 1440p HEVC LL | 145.1 | 144.0 | 146.4 | 3.00 | 56,402 | 71,270 |
| 1440p HEVC HQ | 97.7 | 96.4 | 95.2 | 3.00 | 47,190 | 104,908 |
| 2160p H.264 LL | 109.9 | 108.8 | 110.4 | 3.00 | 91,546 | 109,177 |
| 2160p HEVC LL | 59.5 | 59.4 | 60.3 | 3.00 | 92,064 | 121,854 |
| 2160p HEVC HQ | 44.8 | 45.0 | 45.3 | 3.00 | 71,715 | 145,293 |

(Bytes and largest allocation from run 1.) The `d_depth` figures are in
ADR-0050, section 5.

`c_e2e`, 1080p60 H.264 LL, 2 s fragments, runs 1 to 3: capture to
packet written by the muxer mean 25.2 / 23.5 / 22.0 ms, p99 40.2 / 27.7 /
26.2 ms; NVENC feed to packet mean 7.7 / 6.6 / 5.1 ms; 0 frames
superseded, 0 repeats; about 13.2 heap allocations per captured frame
in the whole process. With 500 ms fragments, runs 1 and 2 had 62 and 78
frames superseded with as many repeats (the phase anomaly of ADR-0050);
run 3 had none.

### After: interleaved pairs against `c747743`

**Conditions.** From 14:10, while the changes were measured, another
application on this machine encoded with NVENC (`nvidia-smi
encodersessions` listed an H.264 session at 1080p near 120 fps and an
HEVC session at 1440p; before each run nvidia-smi showed 2 to 4 sessions
averaging 43 to 67 fps and the encoder 21 to 69 % busy), and builds and
test suites of other work kept the CPU at up to 100 %. Absolute figures
are therefore lower than the "before" runs above and are not comparable
with them. Before and after were compared in interleaved pairs instead:
the bench binary of the before runs above (`7af8869` with the bench as
it was before `9b7b473` committed it with the note on approximate
matching, so its logs never print that note; its source was not kept
apart) and the one built at `c747743` were copied out of the target
folder and run one after the other, three rounds, alternating which
went first. Between `9b7b473` and `c747743` the bench only gained
printed fields (`git diff 9b7b473 c747743 --
tests/tests/encode_hot_path_bench.rs`). Each round ran:

```text
OPENRECORD_BENCH_RUNS=1 bench-before.exe a_direct_encode --ignored --nocapture --test-threads=1
OPENRECORD_BENCH_RUNS=1 bench-after.exe a_direct_encode --ignored --nocapture --test-threads=1
OPENRECORD_BENCH_RUNS=1 bench-before.exe c_e2e --ignored --nocapture --test-threads=1
OPENRECORD_BENCH_RUNS=1 bench-after.exe c_e2e --ignored --nocapture --test-threads=1
```

then, the same way, two rounds of `c_e2e` with
`OPENRECORD_BENCH_GRID_EXACT=1`, which stamps frames on an exact 60 fps
grid (as a display captured at its refresh rate is), so the bench's own
wake-up jitter does not reach the timestamps, and two rounds of
`d_depth`; and one `c_e2e` run with exact timestamps at `78e50d5`:

```text
OPENRECORD_BENCH_RUNS=1 OPENRECORD_BENCH_GRID_EXACT=1 cargo test --release -p openrecord-tests --test encode_hot_path_bench c_e2e -- --ignored --nocapture --test-threads=1
```

**Allocations.** After, `feed` + `drain` made 0.00 heap allocations per
frame in every case and round (3.00 before). `nvenc_alloc_live`
(`cargo test -p openrecord-tests --test nvenc_alloc_live -- --nocapture`,
300 frames after 60 of warm-up, 1080p, CBR 12 Mb/s):

| Case | Packets dropped after each frame | Last 64 packets held |
|------|----------------------------------|----------------------|
| H.264, no B-frames | 0 allocations | 1 (40 bytes) |
| H.264, 2 B-frames | 1 (40 bytes) | 1 (40 bytes) |
| HEVC, no B-frames | 0 | 0 |
| HEVC, 2 B-frames | 1 (40 bytes) | 3 (the largest 4 MiB, the size of an arena) |

In the whole process (`c_e2e`, every thread from 1 s after the start to
just before the stop), 1080p and 1440p LL recordings made 12.3 to 13.8
heap allocations per captured frame before and 7.6 to 8.7 after; 2160p
HEVC LL 8.3 to 8.9 before and 5.8 to 5.9 after.

**Throughput.** `a_direct_encode` back to back, fps:

| Case | Round 1 before / after | Round 2 after / before | Round 3 before / after | Median before / after |
|------|------|------|------|------|
| 1080p H.264 LL | 271.4 / 268.8 | 271.5 / 267.9 | 288.7 / 272.3 | 271.4 / 271.5 |
| 1080p HEVC LL | 192.9 / 190.8 | 192.7 / 192.4 | 193.7 / 194.1 | 192.9 / 192.7 |
| 1080p HEVC HQ | 128.3 / 126.6 | 121.5 / 127.8 | 128.6 / 126.9 | 128.3 / 126.6 |
| 1440p H.264 LL | 173.4 / 172.1 | 172.6 / 169.4 | 174.2 / 174.5 | 173.4 / 172.6 |
| 1440p HEVC LL | 113.0 / 112.2 | 108.5 / 110.9 | 107.4 / 113.6 | 110.9 / 112.2 |
| 1440p HEVC HQ | 74.4 / 73.7 | 74.4 / 73.7 | 74.3 / 74.0 | 74.3 / 74.0 |
| 2160p H.264 LL | 83.7 / 83.7 | 84.4 / 84.6 | 84.5 / 83.6 | 84.5 / 83.7 |
| 2160p HEVC LL | 45.3 / 45.2 | 45.7 / 44.4 | 45.7 / 45.8 | 45.3 / 45.7 |
| 2160p HEVC HQ | 33.9 / 33.1 | 34.1 / 33.8 | 34.3 / 34.2 | 33.9 / 34.1 |

The medians differ by 1.3 % at most, in both directions, while rounds of
one build varied by up to 8 % (1080p H.264 LL before: 267.9 to
288.7 fps). Only 1080p HEVC HQ was lower after in all three pairs (by
1.3, 4.9 and 1.3 %); 1440p and 2160p HQ went either way. The thread that
converts, feeds and drains used 0.078 to 0.495 ms of CPU per frame
before and 0.078 to 0.417 ms after (median 0.208 ms for both over its
27 case runs), at the resolution of `GetThreadTimes`. The throughput targets of
this work (370 fps at 1080p H.264 LL, 59.5 fps at 2160p HEVC LL) could
not be checked under this load: both builds reached about 270 and
45 fps. Under the lighter load of the before runs, `7af8869` reached
295.5 to 324.6 fps in `a_direct_encode`, 385.4 to 387.8 fps in two of
three `d_depth` runs with one frame in flight (the same convert, feed
and drain without the per-step timing), and 59.4 to 60.3 fps at 2160p
HEVC LL.

`d_depth` with one frame in flight (what recordings use), fps:

| Case | Round 1 before / after | Round 2 after / before |
|------|------------------------|------------------------|
| 1080p H.264 LL | 279.6 / 280.8 | 278.9 / 282.4 |
| 1080p HEVC HQ | 123.8 / 125.6 | 128.6 / 124.1 |
| 1440p HEVC HQ | 70.1 / 72.2 | 74.1 / 72.9 |
| 2160p HEVC LL | 45.5 / 40.8 | 45.1 / 44.3 |
| 2160p HEVC HQ | 33.8 / 34.0 | 34.0 / 33.5 |

Here 1080p HEVC HQ was faster after in both pairs, so its lower
`a_direct_encode` figures are not a consistent change. The 40.8 fps of
2160p HEVC LL is one low sample (45.4 fps with two frames in flight in
the same run).

**Latency and pacing.** `c_e2e` at 1080p60 H.264 LL; capture to packet
written by the muxer, mean / p95 / p99 in ms:

| Timestamps | Fragments | Round | Before | After |
|------------|-----------|-------|--------|-------|
| media clock | 2 s | 1 | 10.9 / 27.6 / 38.6 (a) | 7.8 / 16.2 / 29.8 (a) |
| media clock | 2 s | 2 | 23.3 / 30.9 / 41.8 | 4.8 / 7.2 / 9.8 |
| media clock | 2 s | 3 | 36.8 / 110.3 / 165.7 (a) | 10.1 / 21.3 / 27.5 |
| media clock | 500 ms | 1 | 19.8 / 55.9 / 90.5 (a) | 14.1 / 39.4 / 334.1 (a) |
| media clock | 500 ms | 2 | 22.9 / 27.1 / 33.5 | 5.0 / 6.0 / 6.4 |
| media clock | 500 ms | 3 | 28.0 / 41.5 / 52.6 (a) | 7.6 / 14.0 / 18.8 |
| exact grid | 2 s | 1 | 22.2 / 30.0 / 31.1 | 6.2 / 12.9 / 16.0 |
| exact grid | 2 s | 2 | 22.9 / 30.4 / 30.7 | 10.1 / 22.6 / 43.3 |
| exact grid | 500 ms | 1 | 29.6 / 40.3 / 40.9 | 6.6 / 11.9 / 12.9 |
| exact grid | 500 ms | 2 | 24.6 / 32.0 / 34.0 | 276.9 / 2019.1 / 2369.1 (a, b) |
| exact grid, `78e50d5` | 2 s | — | — | 9.1 / 19.9 / 20.3 |
| exact grid, `78e50d5` | 500 ms | — | — | 5.1 / 12.6 / 14.1 |

(a) The canvas did not present exactly one captured frame per slot
(repeats, superseded or late frames, skipped slots or dropped captures),
so matching packets to captures by slot index is approximate; for the
before build this is read from its counters, since its logs do not print
the note. (b) One fsync took 2.44 s, for a cause not established (other
builds and tests were running on the machine); 70 frames were dropped
at the capture queue behind it; the median was 5.1 ms.

- The canvas no longer holds a frame until its slot ends. In the runs
  where matching was exact, capture to muxer was 16.9 to 19.0 ms longer
  than NVENC's own feed to packet time before, and 0.2 to 2.4 ms longer
  after; its mean was 22.2 to 29.6 ms before and 4.8 to 10.1 ms after.
- Targets (1080p60 LL, capture to muxer): of the 11 after runs without
  the stall, 7 had a mean of 9 ms or less and 4 a p99 of 15 ms or less.
  In each of the 7 runs that missed the p99 target, NVENC's own feed to
  packet p99 was already above it (15.8 to 23.8 ms) under the other
  application's load.
- One frame per slot: with timestamps from the media clock, the bench's
  producer woke up late by 0.3 to 13.2 ms on average depending on the
  run (p95 0.5 to 37.2 ms), against the quarter slot (4.2 ms) the
  placement tolerates. Before, 1080p and 1440p runs lost 0 to 195
  frames in 10 s to supersession, with as many repeats, including runs
  whose producer was late by 1.1 ms (2 frames) and 4.1 ms (60 frames)
  on average. After, no 1080p or 1440p frame was superseded; late
  frames whose slot had already been presented were discarded, with as
  many repeats (lost frames all the same), only
  in the 4 of 9 runs whose producer was late by 4.5 to 9.3 ms on
  average (8 to 76 frames), and none in the 5 runs at 1.6 ms or less.
  At 1080p and 1440p with exact timestamps, neither build lost a frame
  to pacing.
- 2160p: HEVC LL kept about 45 fps under this load (the encoder alone
  did, above), so both builds dropped 143 to 180 frames at the capture
  queue and capture to muxer stayed about 0.3 s; HQ with two B-frames
  encoded 33 to 36 fps in both.
- `EncodeLoopReport` figures (after only): the histogram counted every
  encoded frame in all 30 after runs; frames over the one-frame budget
  at 1080p LL were 0 to 144 per run, following NVENC's feed to packet
  time under the other load. At 2160p HQ, 118 to 121 of about 350
  frames, one per group of three, were over budget with both
  definitions of the budget (one frame per drain at `c747743`, one per
  packet the drain returned at `78e50d5`): under this load that encoder
  took about 29 ms per picture, so each group exceeded even three
  frame durations.

## Mux and write path (ADR-0051)

Measurements of the fMP4 writer, the mux loop and its syncs, with real
NVENC packets and the synthetic capture of ADR-0050. Same machine and
settings as "Encode hot path" above.

- **Bench.** `tests/tests/encode_hot_path_bench.rs`, extended in
  `f44d3ac`: `b_mux_throughput` encodes 1200 NVENC packets (1080p60
  H.264 CQ 18, large packets, and 2160p60 HEVC CBR 40 Mb/s, both about
  41 Mb/s) and writes them with `Fmp4Writer` (2 s fragments) into
  memory, into a file, into a file synced after each fragment, then
  through `run_mux_loop` into a recording file and journal synced at
  every checkpoint, the packets queued up front (the mux thread's time
  per packet is the gap between two `write_packet` starts).
  `f_fragment_cadence` runs `c_e2e`'s 10 s recording at 1080p60 H.264 LL
  and 2160p60 HEVC LL with 2 s, 1 s and 500 ms fragments.
  `g_sync_while_writing` writes 128 KiB about every millisecond for 3 s
  through one handle while another handle syncs the file every 100 ms.
- **Allocations of the writers.** `tests/tests/fmp4_writer_allocations.rs`
  (not ignored; runs in the gate): 1440 packets, the last 1200 counted
  on the writing thread.

### Writers: allocations and write calls

`cargo test --release -p openrecord-tests --test fmp4_writer_allocations -- --nocapture`,
before at `f80e9cc` (the writer sources of that commit put back for the
run) and after at `e10ceba`:

| Writer | Allocations before | After | `write` calls before | After | Output |
|--------|--------------------|-------|----------------------|-------|--------|
| `Fmp4Writer`, 1440 length-prefixed H.264 packets | 150 (0.125 per packet) | 0 | 1465 | 1451 | same bytes (FNV-1a `78bd54540b685737`) |
| `Fmp4MultitrackWriter`, AV1 + AAC | 1520 (1.27 per video packet) | 0 | 2590 | 1462 | same bytes (FNV-1a `ee48e203bd49544d`) |

### Before: `b_mux_throughput`, 3 runs

`OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test encode_hot_path_bench -- --ignored --nocapture --test-threads=1 b_mux_throughput`
with the bench of `f44d3ac` on the sources of `0a335a0` (log
`p2-before-b-r1.log`). Ranges over the 3 runs:

| Case | 1080p60 H.264 CQ 18 | 2160p60 HEVC CBR 40 Mb/s |
|------|---------------------|--------------------------|
| Memory | 904 to 1093 MB/s | 605 to 688 MB/s |
| File, no sync | 789 to 968 MB/s | 451 to 554 MB/s |
| File, sync per fragment | 573 to 664 MB/s (syncs mean 3.2 to 5.5 ms) | 140 to 150 MB/s (syncs mean 50.1 to 53.9 ms) |
| Mux loop, synced at every checkpoint | 353 to 549 MB/s | 131 to 143 MB/s |
| Mux thread, longest time on one packet | 12.6 to 85.1 ms | 85.7 to 102.8 ms |
| Mux loop syncs, mean (max) | 4.1 to 11.5 ms (78.1) | 52.9 to 55.9 ms (97.3) |
| Journal records, mean | 2.0 to 2.7 ms | 1.0 to 3.1 ms |
| Allocations per packet | 3.13 (86,494 B) | 3.13 (85,990 B) |
| `write` calls per packet | 1.02 | 1.02 |

The longest packet on the mux thread is one sync plus one journal
record: the mux thread waited for both.

### Syncs through a second handle: `g_sync_while_writing`

`cargo test --release -p openrecord-tests --test encode_hot_path_bench -- --ignored --nocapture --test-threads=1 g_sync_while_writing`
(log `p2-g-sync-while-writing-r1.log`): 128 KiB written about every
millisecond for 3 s through one handle while another handle of the same
file syncs it every 100 ms.

| Sync through | MB written | Syncs | Writes started during a sync | Other writes |
|--------------|------------|-------|------------------------------|--------------|
| `File::try_clone` (a duplicate handle) | 250.1 | n=29, mean 4.330, max 5.698 ms | n=28, mean 3.696, p99 5.254, max 5.254 ms | n=1880, mean 0.050, max 0.321 ms |
| The file opened again by path | 259.8 | n=29, mean 5.331, max 16.051 ms | n=104, mean 0.056, p99 0.260, max 0.273 ms | n=1878, mean 0.049, max 0.281 ms |

Through a duplicate handle, a write that starts during a sync waits for
it; through a handle opened again, it did not in this run, with syncs
of a few milliseconds. `create_recording_file` therefore opens the file
a second time for its syncs (ADR-0051). With syncs of 200 ms or more,
writes were still held (see "Slow writes" below).

### After: interleaved pairs

Other builds and applications loaded the CPU (50 to 99 %) and the GPU
during these runs, so before and after were compared in interleaved
pairs, as for ADR-0050: `bench-before.exe` (built at 15:44 from the
bench sources that became `f44d3ac`, on the sources of `0a335a0`) and
`bench-after.exe` (built from `916402c`), both copied out of the target
folder and run alternately by a script with
`OPENRECORD_BENCH_RUNS=1 bench-<before|after>.exe <test> --ignored
--nocapture --test-threads=1`: two rounds of `b_mux_throughput` (which
always does at least 3 runs), `f_fragment_cadence` and
`g_sync_while_writing`, the order reversed in the second round, then
one pair of `a_direct_encode` and of `c_e2e`. Ranges over the 6 runs
of each build (two rounds of 3):

| 1080p60 H.264 CQ 18, 1200 packets | Before | After |
|-----------------------------------|--------|-------|
| Memory | 288 to 920 MB/s | 1008 to 6070 MB/s |
| Writer CPU into memory | 387 to 493 kcycles/packet | 58 to 106 kcycles/packet |
| File, no sync | 231 to 840 MB/s | 1142 to 2998 MB/s |
| File, sync per fragment (same thread) | 221 to 416 MB/s | 300 to 566 MB/s |
| Mux loop, whole run (with the wait for the last sync) | 207 to 406 MB/s | 432 to 976 MB/s |
| Mux loop, until `finish` is called | (the same: the mux thread synced) | 561 to 2527 MB/s |
| Mux thread CPU | 524 to 588 kcycles/packet | 124 to 157 kcycles/packet |
| Mux thread per packet, p99 | 0.182 to 0.291 ms | 0.002 ms |
| Mux thread per packet, max | 23.2 to 64.5 ms | 5.3 to 150.1 ms (see "Slow writes" below) |
| Syncs in the mux loop (of 11 checkpoints) | 11 | 2 to 8 (3 to 9 coalesced) |
| Allocations per packet | 3.13 (86,494 B) | 0.01 (16 B) |
| `write` calls per packet | 1.02 | 1.01 |

| 2160p60 HEVC CBR 40 Mb/s, 1200 packets | Before | After |
|----------------------------------------|--------|-------|
| Memory | 219 to 1094 MB/s | 841 to 3452 MB/s |
| Writer CPU into memory | 312 to 476 kcycles/packet | 58 to 104 kcycles/packet |
| File, no sync | 202 to 819 MB/s | 599 to 2021 MB/s |
| File, sync per fragment (same thread) | 192 to 271 MB/s | 492 to 1330 MB/s |
| Mux loop, whole run | 115 to 277 MB/s | 193 to 1841 MB/s |
| Mux loop, until `finish` is called | (the same) | 562 to 2210 MB/s |
| Mux thread CPU | 448 to 584 kcycles/packet | 129 to 148 kcycles/packet |
| Mux thread per packet, max | 35.0 to 456.6 ms | 8.8 to 73.6 ms |
| Syncs in the mux loop (of 11 checkpoints) | 11 | 1 to 7 (4 to 10 coalesced) |

The packets are queued up front, so the mux loop runs far faster than
real time and checkpoints pile up while a sync runs: they are coalesced,
and fewer syncs run after than before. The mux loop figures therefore
compare the same durability guarantee (the last checkpoint synced and
journaled) but not the same number of syncs. The writer CPU moved, in
part, to the NVENC readout, which now converts Annex B while it copies:
see `a_direct_encode` below.

### Slow writes: `bench-after2.exe`

The bench of `916402c` could not say what the longest packets after
were made of. `5683cff` adds to it: every `write` call of 1 ms or more
is noted with its time span and whether a sync of the same file
overlapped it, and `readout` (below). `bench-after2.exe`, built from
`5683cff`, ran twice with `OPENRECORD_BENCH_RUNS=1 bench-after2.exe
b_mux_throughput --ignored --nocapture --test-threads=1`, with one more
run of `bench-before.exe` between them (logs
`after2-b_mux_throughput-r1.log`, `ab-b_mux_throughput-before-r3.log`,
`after2-b_mux_throughput-r2.log`; all exited 0). The disk's syncs were
slow during the first and quick during the second. Ranges over the six
mux loop runs of each (three at 1080p, three at 2160p):

| Mux loop | After, run 1 | Before, run 3 | After, run 2 |
|----------|--------------|---------------|--------------|
| Syncs, mean (longest) | 59.2 to 592.0 ms (1582.2) | 4.1 to 25.6 ms (32.8) | 5.8 to 8.4 ms (18.0) |
| Syncs (of 11 checkpoints) | 3 to 4 | 11 | 5 to 8 |
| Longest `write` call | 4.7 to 192.8 ms | (not counted) | 3.3 to 6.2 ms |
| Mux thread per packet, max | 4.4 to 191.2 ms | 12.3 to 44.7 ms | 7.0 to 9.5 ms |
| Whole run | 58 to 436 MB/s | 229 to 589 MB/s | 1501 to 1924 MB/s |
| Until `finish` is called | 474 to 3433 MB/s | (the same) | 1929 to 2714 MB/s |
| Mux thread CPU | 113.0 to 131.1 kcycles/packet | 398.6 to 520.2 | 110.6 to 148.2 |

In run 1, five of the six runs had a `write` call of 172 to 193 ms, and
each overlapped a sync on the durability thread. In three it fell in a
packet, which then took the mux thread 175 to 191 ms; in two it fell in
`finish` (the last fragment), outside the per-packet times, which is
why their maximum per packet is 4.4 ms. In run 2, with syncs of 18 ms at
most, every `write` call of 1 ms or more overlapped a sync and the
longest took 3.3 to 6.2 ms. So a sync through the second handle can
still hold a write for most of its length when it is long. Why Windows
held those writes was not determined; writes that extend the file are
one candidate, not tested. The maxima of up to 150 ms in the pairs above
come from the build without this count, so their cause is not shown.

Without syncs, no `write` call into a file reached 1 ms in either run;
into memory, one call reached 1.2 ms (1080p, run 2). The longest packet
(3.6 to 6.0 ms into a file, 1.9 to 3.5 ms into memory; before, in run
3: 4.2 to 6.6 and 2.7 to 9.1 ms) is the one that ends a fragment and
writes its 10 MB in about 121 calls; the bench does not add up the time
spent inside those calls.

`f_fragment_cadence`, two pairs (capture to durable is in ADR-0051,
section 7; every after run reported `durability thread true` and 0
checkpoints coalesced):

| Capture to packet written by the muxer, max | Before | After |
|---------------------------------------------|--------|-------|
| 1080p60 H.264 LL, 2 s / 1 s / 500 ms fragments | 14.3 / 28.0 / 33.9 and 10.6 / 12.0 / 7.2 ms | 15.3 / 19.3 / 21.9 and 100.9 / 16.1 / 20.1 ms |
| 2160p60 HEVC LL, 2 s / 1 s / 500 ms fragments | 88.9 / 353.7 / 105.4 and 239.4 / 257.1 / 245.2 ms | 225.8 / 287.6 / 91.8 and 243.8 / 236.6 / 288.4 ms |
| Mean sync, 1080p | 2.5 to 11.1 ms | 4.0 to 12.1 ms |
| Mean sync, 2160p | 3.3 to 12.6 ms | 2.6 to 7.1 ms |

At 2160p the encoder fell behind in every run (125 to 271 frames over
budget), so capture to muxer is the encoder's backlog. At 1080p the
syncs of a real-time recording took a few milliseconds, inside the
run-to-run spread: these runs neither show nor rule out a lower maximum
from moving them off the mux thread.

`c_e2e`, one pair:

| Case | Capture to muxer mean / p99 / max, before | After | Allocations per captured frame (whole process), before | After |
|------|---------------------------------------------|-------|--------------------------------------------------------|-------|
| 1080p60 H.264 LL, 2 s | 4.06 / 7.45 / 11.23 ms | 3.76 / 7.75 / 9.97 ms | 8.21 | 5.15 |
| 1080p60 H.264 LL, 500 ms | 4.03 / 6.65 / 9.30 ms | 3.70 / 5.67 / 7.37 ms | 8.63 | 5.25 |
| 1440p60 H.264 LL, 2 s | 5.60 / 8.86 / 10.67 ms | 5.42 / 7.15 / 10.00 ms | 8.25 | 5.14 |
| 2160p60 HEVC LL, 2 s | 175.1 / 247.0 / 247.6 ms | 124.9 / 222.7 / 226.3 ms | 7.07 | 4.05 |
| 2160p60 HEVC HQ B2, 2 s | 383.8 / 455.2 / 460.9 ms | 297.3 / 418.6 / 432.2 ms | 4.84 | 2.80 |

The whole process makes about three fewer allocations per frame: the
muxer's 3.13 per packet. `write` calls per encoded frame went from 1.02
to 1.07 before to 1.00 to 1.04 after. The 2160p cases are encoder-bound
in both builds (214 to 242 frames over budget for HEVC LL).

`a_direct_encode`, one pair: `feed` + `drain` made 0.00 allocations per
frame in both builds in all 9 cases; back-to-back rates were within the
load's spread (after against before: 279.5 against 311.9 fps for 1080p
H.264 LL, 221.1 against 180.0 for 1080p HEVC LL, 55.0 against 55.9 for
2160p HEVC LL). The encode thread's CPU is read at a 15.6 ms timer
resolution, too coarse to see the readout's conversion; `readout` in
`b_mux_throughput` measures it below.

### NVENC readout: the copy with and without the conversion

`readout` in `b_mux_throughput` (from `5683cff`) rebuilds the 1200
packets as Annex B, then copies them five times as they are and five
times through `bitstream::annex_b_to_length_prefixed` into a `BytesMut`
reserved with `length_prefixed_bound`, as the readout does (here from
ordinary memory, not from a locked NVENC bitstream). Mean (median) per
packet of about 86 KB, in the two runs of `bench-after2.exe` above:

| Packets | Copy as it is | Copy converting to 4-byte lengths | Added by the conversion |
|---------|---------------|-----------------------------------|-------------------------|
| 1080p60 H.264 CQ 18 | 25.6 (26.1) and 27.9 (31.5) kcycles | 59.1 (64.8) and 66.9 (68.1) kcycles | 33.5 and 39.0 kcycles |
| 2160p60 HEVC CBR 40 Mb/s | 24.8 (25.8) and 25.7 (27.9) kcycles | 58.6 (66.4) and 52.5 (60.4) kcycles | 33.8 and 26.8 kcycles |

The encode thread spends 27 to 39 thousand more cycles per packet,
while the mux thread went from 481 to 588 thousand to 118 to 157 at
1080p and from 399 to 584 to 111 to 148 at 2160p. Readout and mux
thread together, over every run above (`bench-after.exe` and
`bench-after2.exe` after, `bench-before.exe` before): 177 to 224
kcycles per packet at 1080p after against 507 to 616 before, and 163 to
207 at 2160p against 424 to 610.

## Previews through memory and on the card (ADR-0355)

Three previews of 960×540 of a 3440×1440 BGRA capture, 30 pictures a
second for 10 s, on 2026-12-24. Windows 11, NVIDIA RTX 3090 Ti, release
build, synthetic pictures, no window. One run each, a process each. Memory
and processor were read from outside the process (`PrivateUsage`,
`WorkingSetSize`, `GetProcessTimes`), the last reading before it ended;
the processor figure covers its start and its last second at rest too.

```text
cargo test --release -p openrecord-compositor \
  --test previews_on_the_card_measure through_memory -- --ignored --nocapture
cargo test --release -p openrecord-compositor \
  --test previews_on_the_card_measure on_the_card -- --ignored --nocapture
```

| | Through memory | On the card |
|---|---|---|
| A picture in the three previews, mean | 20.93 ms | 2.41 ms |
| Slowest of 300 | 35.9 ms | 10.2 ms |
| Moved over the bus, a picture | 81.9 MiB | 6.0 MiB |
| Processor | 59 % of a core | 10 % of a core |
| Private memory | 274 MiB | 191 MiB |
| Working set | 202 MiB | 80 MiB |

"Through memory" is the path before ADR-0355: a device per preview, the
capture read back once and uploaded to each. This is not the memory of the
app, which was not measured again.

## Memory given back, and the Library's player (ADR-0357)

Measured on 2026-12-24. Windows 11, NVIDIA RTX 3090 Ti, release build
without link-time optimisation, no window. One run each.

**After a recording.** 240 pictures of 3440×1440 drawn on a 1080p canvas
and encoded by NVENC (H.264, 60 fps, two B-frames), twice in a row.

```text
cargo test --release -p openrecord-tests --test recording_memory_live \
  -- --ignored --nocapture
```

| Private memory | |
|---|---|
| Device alone | 53 MiB |
| Recording ended, before the trim | 234 to 255 MiB |
| After the trim | 71 to 75 MiB |

**Playing a 57 s 1080p60 H.264 recording**, five seconds of play. Set
`OPENRECORD_CLIP` to the file.

```text
cargo test --release -p openrecord-tests --test clip_player_live \
  -- --ignored --nocapture
```

| Size shown | | On the processor | On the card |
|---|---|---|---|
| 1200×675 | Pictures shown | 111 | 299 |
| | Processor | 136 % of a core | 34 % |
| | Private memory | 213 MiB | 195 MiB |
| 2400×1350 | Pictures shown | 214 | 260 |
| | Processor | 137 % of a core | 67 % |

**Converting a 1080p NV12 picture to BGRA**, mean of 200 in a row, `rustc
-O`: 7.15 ms before, 3.19 ms after. The test is
`video_file::yuv::tests::a_1080p_picture_takes`.

**The whole app while it records**, release build at `12b458b8` against
the one at `07074cbc`, on the same computer the same day. Studio mode, two
canvases in preview, a camera and a 3440×1440 display in the scene, a
1080p60 NVENC recording with six audio tracks. Read from outside the
process.

| | `07074cbc` | `12b458b8` |
|---|---|---|
| Recording, working set | 458 MiB | 388 MiB |
| Recording, private memory | 721 MiB | 640 MiB |
| Recording, processor | not read | 37 to 40 % of a core |
| Recording, dedicated graphics memory | not read | 318 MiB |
| Before recording, working set | not comparable | 213 MiB |
| Before recording, private memory | not comparable | 335 MiB |
| After, working set | 320 MiB | 243 MiB, window covered |
| After, private memory | 683 MiB | 364 MiB, window covered |

One run each, so read them as orders of size. The scenes were not quite
the same: the window source of the first run was closed in the second,
which had one capture less. After the second recording another window
covered the app, which then draws nothing. The recording of the second run
has 4,300 pictures in 71.68 s and decodes without an error.

## Metrics

- Process CPU percent (per-core and total), RSS / working set, GPU
  engine utilization and VRAM, frame time (p50 / p95 / p99), dropped
  frames, audio underruns, encode latency, upload bandwidth, disk write
  throughput.
- OS, hardware, driver version, codec, encoder preset and settings are
  recorded for every scenario.

## Reproducibility

The harness writes `bench-results/<UTC time>/<scenario>.json` (raw
samples, environment and summary) and `bench-results/<UTC
time>/summary.md`, or the folder `--out` names. The `bench-results`
directory is `.gitignore`d; publishable results are promoted to
`docs/benchmarks/<release or date>/` with a short README describing
the environment.

## Open questions

- Where are we allowed to publish anonymous telemetry comparisons? Only
  with user opt-in; see `SECURITY.md` and `TASK.md` section 13.
- How do we keep benchmark hardware comparable between contributors?
  Possibly a small set of `vtable` reference machines with documented
  specifications.
