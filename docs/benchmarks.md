# Open Record — benchmarks

**Status:** component measurements and one whole-pipeline measurement
(1080p60 screen recording) exist. No scenario below (S-00 to S-08) and
no comparison with OBS or any other application has been run. The
purpose of this document is to make the methodology explicit before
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

- OBS Studio version: TBD (pinned when benchmarks start).
- Open Record version: pinned per release tag.

## Scenarios (all TBD until measured)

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

## Metrics

- Process CPU percent (per-core and total), RSS / working set, GPU
  engine utilization and VRAM, frame time (p50 / p95 / p99), dropped
  frames, audio underruns, encode latency, upload bandwidth, disk write
  throughput.
- OS, hardware, driver version, codec, encoder preset and settings are
  recorded for every scenario.

## Reproducibility

Each run writes a JSON summary to `bench-results/<date>/<scenario>.json`
and a human-readable report to `bench-results/<date>/<scenario>.md`.
The `bench-results` directory is `.gitignore`d by default; publishable
results are promoted to `docs/benchmarks/<release>/` with a short
README describing the environment.

## Open questions

- Which OBS version is the reference? Pin and document before alpha.
- Where are we allowed to publish anonymous telemetry comparisons? Only
  with user opt-in; see `SECURITY.md` and `TASK.md` section 13.
- How do we keep benchmark hardware comparable between contributors?
  Possibly a small set of `vtable` reference machines with documented
  specifications.
