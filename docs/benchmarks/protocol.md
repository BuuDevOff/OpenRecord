# Benchmark protocol

How Open Record is compared with OBS Studio, the scenarios still to run and
the budgets. The results are in [`../benchmarks.md`](../benchmarks.md).

No scenario below (S-00 to S-10) has been run as specified, and no run of
the pinned OBS version exists: that needs an idle machine, its GPU and its
owner, and takes [one command per run](#the-owners-runs-adr-0326). The
methodology is explicit before such numbers are published, so that
comparisons are reproducible and honest.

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
  33.0.3 has been made yet. Runs beside OBS 32.2.2, driven by
  `tools/bench/compare/compare.py`, are in
  [obs-2026-12-24](obs-2026-12-24/README.md) and
  [obs-2026-12-31](obs-2026-12-31/README.md), with where each
  application does better; [the campaign](#the-campaign) runs every
  scenario of that comparison by one command.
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

Quality: SSIM, PSNR and VMAF at the same bitrate
([how](harness.md#quality-at-equal-bitrates-adr-0326)).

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

None of these runs has been made yet with `gpu_recording_live`. The runs
beside OBS Studio 32.2.2 used `tools/bench/compare/compare.py` instead
([obs-2026-12-24](obs-2026-12-24/README.md)).

## The campaign

`tools/bench/campaign.ps1` runs every scenario below for Open Record and
OBS Studio 32.2.2 by one command, with `tools/bench/compare/compare.py`,
and `tools/bench/summarise.py` writes the tables
([how to run it, and what each scenario is](campaign/README.md)). It is
what the runs of [2026-12-31](obs-2026-12-31/README.md) used, with the
scenarios those runs had no tool for.

| # | Step | Stands for |
|---|---|---|
| 1 | `still`: at rest, one picture shown once on the captured display | S-01 |
| 2 | `video`: at rest, the clip playing | S-01 |
| 3, 4, 5 | `solo`, `qhd`, `uhd`: recording at 1080p, 1440p and 2160p | S-02, S-05, S-06 |
| 6 | `stream`: a stream to a receiver on loopback and its recording, one encoder | S-03 |
| 7 | `canvases`: PC and Mobile recorded at once; Open Record only | S-04 |
| 8 | `clips`: the last 30 s kept ready, one clip saved | – |
| 9 | `soak`: one recording of 2 h, growth an hour | S-08 |
| 10 | `cycles`: 100 recordings in one session, every file read back | – |
| 11 | `launch`, `cold`: launch and stop, warm and cold | – |

What it holds to, beside the non-negotiables above:

- **Passes.** Ten of each scenario and application, after a pass 0 that is
  written and left out. The tables give the median, the 95th percentile,
  the lowest, the highest and the spread. The long recording and the
  cycles are made once each by default and leave their own beginning out
  instead; ten long recordings of each are 40 hours, and are asked for with
  `-SoakRuns`.
- **The gate.** A pass starts when no game and no compiler runs, no other
  Open Record or OBS Studio is open and the processor is under 6 % busy;
  it is made again when the rest of the computer took more than 5 %
  during it. Both values, and what was seen, are written in every pass
  (`gate`). A computer that rests above them is measured with the values
  of 2026-12-31 at most (11 and 13), and the published runs say so.
- **The counters are never touched.** No working set is trimmed, no file
  cache emptied, before or during a pass. That is why a cold start is one
  pass a restart of the computer, left to the owner (`-Steps cold`).
- **The same for both.** Scene, clip, encoder, rate control and bit rate
  are written into each application's settings by the tool, at 12000,
  24000 and 40000 kb/s for the three sizes and 6000 kb/s for the stream.
  `compare.py` used 20000 kb/s at 1440p until 2027-01-01; it now uses the
  24000 this page always named, so earlier 1440p passes are not mixed
  with new ones.
- **Measured and told are kept apart.** Processor time (process and
  children, as a share of one core), working set, private bytes, dedicated
  and shared GPU memory, the 3D, Copy and Video Encode engines, thread
  wake-ups, and the frames lost and repeated in the file are measured from
  outside, the same way for both. Encode latency and frame times are what
  each application writes in its own log, where it writes any: they are
  marked as told, and [what neither gives](campaign/README.md#what-is-missing)
  is listed, not estimated.

## Scenarios (all TBD until measured)

None of these has been run as specified (the application with its
window, on the hardware it names). The harness runs a stand-in for
each on the CPU and WARP, listed by `bench list` with the ID it stands
for ([Benchmark harness](harness.md#benchmark-harness-adr-0221)).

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
| S-09 | Instant Delay: B1 to B13, step by step in [`benchmarks/instant-delay.md`](instant-delay.md) | 1920×1080  | 60  | per scenario |
| S-10 | Mobile canvas only, recording              | 1080×1920  | 60  | 300 s    |

## Goals and budgets (ADR-0326)

The goals of `TASK.md` 15.7, what shows each today, and its number. The
numbers are in [`benchmarks/budgets.json`](budgets.json) and
`bench check DIR` applies them to the results of a run:

```text
cargo run --release -p openrecord-tests --example bench -- check bench-results/owner/harness [--baseline DIR]
```

| Goal | Budget | Shown today by | Left |
|---|---|---|---|
| Stable 1080p60 (and 1440p60, 2160p60, Mobile, both canvases) | 59.9 frames a second into the encoder, feed to packet p95 under 16.7 ms, the canvas p99 under 8.3 ms | 1080p60 NVENC recordings at 59.1 to 60.0 fps, 0 dropped, p95 under 10 ms ([2026-12-12](components.md#1080p60-screen-recording-gpu-and-cpu-paths-adr-0017-adr-0018)); the paced 2160p bench ([hot path](components.md#encode-hot-path-adr-0050)) | `owner-run.ps1 harness` |
| No unbounded memory growth | 16 MiB of working set over the measured window | `soak`: recording and two destinations, memory and handles bounded, 15 s in every CI run, 5 min by hand (+0.8 MiB over 500 start and stop cycles); `recording_soak` and `rav1e_memory` ([memory with rav1e](harness.md#memory-while-recording-with-rav1e)) | the 30 min and 4 h runs (`docs/testing/hardware-test-plan.md`, section 8) |
| No avoidable frame copies | none from the screen to the encoder; one of each packet to the file | counted per device: `d3d11_transfers` and `d3d11_zero_copy` on WARP; [one packet copy](components.md#mux-and-write-path-adr-0051) (`fmp4_writer_allocations`) | – |
| No audio drift audible in long sessions | under 1 ms from the picture | three simulated hours (`long_session`) and one with two drifting clocks (`drift_two_clocks`), `openrecord-audio` | an hour with real devices, by ear |
| No audio underrun | 0 blocks | – (12 blocks on a saturated machine, [round 11](harness.md#results-2026-12-22-round-11-cpu-and-warp-busy-machine)) | `owner-run.ps1 harness` |
| Recovery of committed segments under tested faults | every committed fragment, byte for byte | `faults`, `killed_multitrack`, `salvage`, `repair` and `checksums`, `openrecord-recovery`: full disk, lost permission, removed device, power cut, killed process | – |
| No regression against the first idle run | 1.2 times its process CPU and private bytes | – | the run that becomes the baseline, then `--baseline` |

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
