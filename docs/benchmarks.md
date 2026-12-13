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
  the scenes rail once (`headless_smoke`): the rail asks for a redraw
  while it is drawn, and that request is served by the next frame; the
  next changes render it no more.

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
