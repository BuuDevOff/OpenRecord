# Benchmarks

Open Record next to OBS Studio on the same computer, at rest and recording
1080p60. Last measured on 2026-12-31, ten runs of each.

## TL;DR

- **Memory:** Open Record uses less. At rest 109 MiB against 169 MiB of
  working set; recording, 153 MiB against 244 MiB, and 237 MiB against
  350 MiB of private bytes.
- **Launch:** its window is up in 0.33 s, OBS's in 1.28 s.
- **Processor:** OBS uses less, 7.4 % of a core against 9.7 % at rest and
  10.4 % against 14.0 % recording. The three runs of 2026-12-24 had it the
  other way round; ten runs do not confirm them.
- **Video memory:** OBS uses less, 38 MiB against 76 MiB at rest and
  174 MiB against 191 MiB recording. The gap while recording was 53 MiB
  before [ADR-0473](adr/0473-a-scene-of-one-layer-has-no-canvas.md).

One computer, one graphics card, one scene of one source. Games, streaming
and picture quality were not compared. What is being worked on: the
processor at rest and the video memory, see
[the folder of the runs](benchmarks/obs-2026-12-31/README.md).

## Open Record vs OBS Studio

<!-- generated:obs-chart -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/benchmarks/obs-comparison-dark.svg" />
    <img src="assets/benchmarks/obs-comparison-light.svg" width="640" alt="Open Record against OBS Studio 32.2.2, 1080p60 recording: processor 14.0 % against 10.4 %; memory (working set) 153 MiB against 244 MiB; memory (private bytes) 237 MiB against 350 MiB; video memory 191 MiB against 174 MiB; GPU, 3D engine 4.2 % against 2.8 %; launch to window shown 331 ms against 1283 ms; stop key to file ready 77 ms against 113 ms." />
  </picture>
</p>
<!-- end:obs-chart -->

<!-- generated:obs-table -->
| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Processor, of one core | 14.0 % (13.8–14.4) | 10.4 % (10.0–11.5) | 3.6 points more (34 % more) |
| Memory (working set) | 153 MiB (152–154) | 244 MiB (241–246) | 37 % less |
| Memory (private bytes) | 237 MiB (233–240) | 350 MiB (348–352) | 32 % less |
| Video memory | 191 MiB (188–194) | 174 MiB (174–174) | 10 % more |
| GPU, 3D engine | 4.2 % (3.1–4.8) | 2.8 % (2.5–3.0) | 1.4 points more |
| GPU, encode engine | 19.5 % (19.2–19.7) | 21.9 % (21.4–22.3) | 2.3 points less (11 % less) |
| Launch to window shown | 331 ms (317–375) | 1283 ms (1234–1300) | 74 % less |
| Stop key to file ready | 77 ms (68–93) | 113 ms (105–133) | 32 % less |
<!-- end:obs-table -->

Medians, with the lowest and highest run in brackets. Lower is better in every
row. Windows 11, Ryzen 7 7800X3D, RTX 3090 Ti, NVENC H.264 at 12000 kb/s,
OBS Studio 32.2.2, 2026-12-31. Open Record is the build of `a747f05a`, which
is the published 1.0.0-beta.1.1 with ADR-0473; the published files
themselves take 36 MiB more video memory while recording, as
[the passes of 2026-12-31](#passes-of-2026-12-31) show.

Each application had one source, the display on which a 1080p60 clip plays,
a 1920×1080 canvas at 60 fps and a window of 1080×900 in front. Ten runs of
each, one application at a time, 40 s measured in each. The builds, the
settings, the runs left out and what was not run are in
[the folder of the runs](benchmarks/obs-2026-12-31/README.md). Differences
take OBS Studio as the baseline, before rounding.

## What to know before quoting these numbers

- They come from ten runs of 40 s on one computer. A run waited until less
  than 11 % of the computer was busy elsewhere and was redone above 13 %;
  the protocol asks for 5 %, which this computer does not reach at rest. The
  planned comparison (three runs of 300 s, OBS Studio 33.0.3) has not been
  made.
- The build measured was made with the version set to `1.0.0`, and with
  statistics, reports and usage off.
- Streaming was not run, nor a scene without a moving picture.
- Nothing here covers Linux, macOS, or AMD and Intel graphics.
- On 2026-12-24 the build then in the table recorded 25 to 44 of about 2870 pictures twice, OBS 0
  to 2. The next build repeats 1 or 2, and uses more video memory: 258 MiB in
  2 runs, without OBS beside it.
- At 2160p an earlier build used less video memory than OBS.

<details>
<summary><strong>Not covered, and known inconsistencies</strong></summary>

Not covered: streaming, real sound (its meters draw the window more often),
several sources, filters, software encoding, long runs, screens at other
rates, and picture quality (the recordings are not aligned with the clip).

Inconsistencies found when this page was checked against the raw files:

- Three builds of Open Record were measured on 2026-12-24. Private bytes
  while recording are lower than OBS's in the first two (332 and 338 MiB
  against 349 and 351) and higher in the last (363 MiB, without OBS beside
  it). Video memory rose from 210 to 234, then 258 MiB.
- The counts of repeated pictures were printed by the tool and copied by
  hand. The raw files hold only four of them, all of Open Record (23, 28, 2
  and 1).
- Asked for the same 12000 kb/s, Open Record's files come out near 11.9 Mb/s
  and OBS's near 12.5, sound included.
- The page of the runs says the computer was 17 to 20 % busy. That holds for
  its first file; the runs counted in cycles reached 24 %.
- The same page gives 794 MiB as Open Record's highest private bytes at 2160p.
  The raw file has 793.49. The other figures checked agree, rounding aside.
- Until this revision this page said that no comparison with OBS had been
  made, while the README and the page of the runs published one.

</details>

## Detailed results

<details>
<summary><strong>Recording, the runs of 2026-12-24</strong></summary>

Three runs of an earlier build, which the chart showed until 2026-12-31.
Their processor figures are not confirmed by the ten runs above.

<!-- generated:obs-recording-24 -->
3 runs of Open Record, 5 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Processor, of one core | 9.2 % (8.2–10.4) | 12.1 % (9.1–12.4) | 2.8 points less (23 % less); ranges overlap |
| Memory (working set) | 169 MiB (166–171) | 243 MiB (236–243) | 30 % less |
| Memory (private bytes) | 338 MiB (338–346) | 351 MiB (348–354) | 4 % less |
| Video memory | 234 MiB (225–234) | 174 MiB (174–174) | 35 % more |
| GPU, 3D engine | 2.9 % (2.6–3.0) | 3.6 % (3.2–4.8) | 0.7 points less |
| GPU, encode engine | 32.4 % (30.6–32.4) | 31.4 % (30.1–33.8) | 1.0 points more (3 % more); ranges overlap |
| Stop key to file ready | 92 ms (74–110) | 150 ms (111–179) | 39 % less |
<!-- end:obs-recording-24 -->

| | |
|---|---|
| Computer | AMD Ryzen 7 7800X3D, 64 GiB of memory, NVIDIA GeForce RTX 3090 Ti (driver 621.40) |
| System | Windows 11 Pro, build 26300 |
| Open Record | Release build with [ADR-0358](adr/0358-less-processor-time-at-rest-and-while-recording.md) (`eaf3547b`); launch: `12b458b8` |
| OBS Studio | 32.2.2, own settings, first-party plugins only |
| Recording | 1920×1080 at 60 fps, NVENC H.264 P4 low latency, CBR 12000 kb/s, fragmented MP4 |
| Source | The same 1080p60 clip, full screen on a 60 Hz display |
| Runs | Recording: 3 of Open Record, 5 of OBS, 40 s measured in each. Launch: 6 each |
| Date | 2026-12-24 |

- Both record with a 2 s keyframe interval, no B-frames, spatial AQ on and
  one silent AAC track at 160 kb/s. Both windows are 1080×900, in front.
- **Capture differs:** each application captured the way it chose itself,
  Windows Graphics Capture for Open Record and desktop duplication for OBS.
- **The computer was in use:** 17 to 24 % of its processor was busy while
  recording, both applications included.
- Processor figures are a share of one core, from the cycles each process
  used. Memory is that of the application and its child processes. GPU
  figures are the Windows counters of the process.
- Open Record also previews its Mobile canvas, and its replay memory was set
  to its smallest size (1 s, 1 MiB), as it cannot be turned off.
- Launches are warm: the first of each series is left out.
- The clip is a zoom into the Mandelbrot set made by
  `tools/bench/owner-run.ps1 clip`. Its SHA-256 is in the
  [page of the runs](benchmarks/obs-2026-12-24/README.md#again).

The launch figures come from a separate test of an earlier build the same day.
Differences take OBS Studio as the baseline, before rounding.

</details>

<details>
<summary><strong>Launching and closing, 2026-12-24</strong></summary>

<!-- generated:obs-start -->
6 runs of Open Record, 6 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Launch to window shown | 325 ms (314–374) | 1272 ms (1248–1299) | 74 % less |
| Launch to window answering | 438 ms (425–479) | 1464 ms (1394–1501) | 70 % less |
| Close to process gone | 105 ms (78–117) | 208 ms (185–219) | 50 % less |
<!-- end:obs-start -->

Build `12b458b8`, a test of launches alone. In the recording runs, made later
on a busier computer, the window took 0.33 to 0.92 s to show in Open Record
and 1.2 to 3.5 s in OBS.

</details>

<details>
<summary><strong>Idle use, and the delays around a recording</strong></summary>

<!-- generated:obs-idle -->
3 runs of Open Record, 5 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Processor, idle, of one core | 5.8 % (5.3–7.2) | 7.0 % (6.3–7.6) | 1.1 points less (16 % less); ranges overlap |
| Memory (working set), idle | 109 MiB (109–111) | 169 MiB (163–169) | 35 % less |
| Memory (private bytes), idle | 153 MiB (153–163) | 201 MiB (200–202) | 24 % less |
| Video memory, idle | 103 MiB (96–104) | 38 MiB (38–38) | 173 % more |
| Record key to file created | 34 ms (14–48) | 184 ms (56–216) | 82 % less |
| Stop key to file ready | 92 ms (74–110) | 150 ms (111–179) | 39 % less |
| Recording time lost between the keys | 48 ms (20–95) | 65 ms (51–87) | 26 % less; ranges overlap |
<!-- end:obs-idle -->

The same runs as the main table.

</details>

<details>
<summary><strong>1080p60, the first runs of the day</strong></summary>

<!-- generated:obs-earlier -->
4 runs of Open Record, 4 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Memory (working set) | 175 MiB (173–180) | 242 MiB (241–243) | 28 % less |
| Memory (private bytes) | 332 MiB (332–337) | 349 MiB (348–351) | 5 % less |
| Video memory | 210 MiB (210–210) | 174 MiB (174–174) | 21 % more |
| GPU, 3D engine | 2.9 % (2.9–3.0) | 3.3 % (3.2–3.4) | 0.4 points less |
| GPU, encode engine | 32.6 % (32.0–32.9) | 32.8 % (32.4–33.0) | 0.3 points less (1 % less); ranges overlap |
| Memory (working set), idle | 110 MiB (109–114) | 169 MiB (169–169) | 35 % less |
| Memory (private bytes), idle | 145 MiB (144–146) | 199 MiB (199–200) | 27 % less |
| Video memory, idle | 88 MiB (88–88) | 38 MiB (38–38) | 133 % more |
| Record key to file created | 29 ms (8–46) | 146 ms (52–173) | 80 % less |
| Stop key to file ready | 79 ms (61–104) | 111 ms (106–129) | 29 % less |
| Recording time lost between the keys | 36 ms (10–86) | 66 ms (53–85) | 46 % less; ranges overlap |
<!-- end:obs-earlier -->

Build `12b458b8`. The processor is left out: these runs read it from the tick
times of Windows, which miss or double loads this small. Counted in cycles,
a build from before ADR-0358 took 15.1 % of a core while recording (2 runs)
and 9.5 % idle.

</details>

<details>
<summary><strong>1080p60, both applications recording at once</strong></summary>

<!-- generated:obs-both -->
3 runs of Open Record, 3 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Memory (working set) | 177 MiB (174–177) | 242 MiB (241–243) | 27 % less |
| Memory (private bytes) | 331 MiB (331–338) | 351 MiB (351–354) | 6 % less |
| Video memory | 210 MiB (210–210) | 174 MiB (174–174) | 21 % more |
| GPU, 3D engine | 2.8 % (2.4–2.9) | 2.7 % (2.1–2.8) | 0.1 points more; ranges overlap |
| GPU, encode engine | 24.7 % (24.7–25.2) | 25.2 % (25.0–25.5) | 0.5 points less (2 % less); ranges overlap |
| Record key to file created | 34 ms (21–47) | 149 ms (137–168) | 77 % less |
| Stop key to file ready | 95 ms (69–115) | 112 ms (105–127) | 15 % less; ranges overlap |
| Recording time lost between the keys | 56 ms (20–90) | 62 ms (51–73) | 10 % less; ranges overlap |
<!-- end:obs-both -->

Build `12b458b8`, processor left out as above.

</details>

<details>
<summary><strong>2160p60 at 40000 kb/s</strong></summary>

<!-- generated:obs-2160p -->
3 runs of Open Record, 3 of OBS Studio.

| Metric | Open Record | OBS Studio | Difference |
|---|---|---|---|
| Memory (working set) | 209 MiB (209–214) | 329 MiB (328–329) | 36 % less |
| Memory (private bytes) | 781 MiB (771–793) | 836 MiB (836–836) | 7 % less |
| Video memory | 610 MiB (598–626) | 659 MiB (659–659) | 7 % less |
| GPU, 3D engine | 4.0 % (3.7–4.1) | 3.8 % (3.7–3.8) | 0.2 points more; ranges overlap |
| GPU, encode engine | 64.0 % (63.9–64.1) | 63.9 % (63.8–63.9) | 0.2 points more; ranges overlap |
| Record key to file created | 40 ms (36–50) | 153 ms (149–161) | 74 % less |
| Stop key to file ready | 87 ms (54–106) | 122 ms (111–123) | 29 % less |
| Recording time lost between the keys | 78 ms (68–84) | 62 ms (54–63) | 26 % more |
<!-- end:obs-2160p -->

Build `12b458b8`, the same clip scaled up, 30 s measured in each run, processor
left out as above.

</details>

<details>
<summary><strong>Repeated pictures and dropped frames</strong></summary>

Until [ADR-0359](adr/0359-every-picture-of-the-screen-has-its-slot.md), Open
Record recorded some pictures of the screen twice. Pictures equal to the one
before, of about 2870 in each 48 s recording:

| Open Record before | Open Record after | OBS Studio |
|---|---|---|
| 23, 24, 28 | 1, 1, 2 | 2, 2 |

The build of the main table is one of those before: its three recordings
repeated 25, 28 and 44, and those of OBS beside them 0 to 2.

The fix has a cost, read in two runs of each build in turn, without OBS:

| Recording | Before | After |
|---|---|---|
| Processor, of one core | 9.3 % | 9.7 % |
| Memory (private bytes) | 345 MiB | 363 MiB |
| Video memory | 232 MiB | 258 MiB |

In the first runs of the day, 0.69 % of Open Record's pictures were repeats
(79 of 11419) and 0.02 % of OBS's (2 of 11912). No log of Open Record counts
a skipped picture, and none of OBS names a lagged or skipped frame. Every
recording decodes without an error.

</details>

<details>
<summary><strong>Open Record on its own: recording, encoding, preview, audio, interface</strong></summary>

No OBS figure exists for these. Each line links to its method and tables.

| Subject | Main result | Conditions |
|---|---|---|
| [1080p60 screen recording](benchmarks/components.md#1080p60-screen-recording-gpu-and-cpu-paths-adr-0017-adr-0018) | NVENC: 59.1 to 60.0 fps, 0 frames dropped, latency p95 under 10 ms. Software AV1 (rav1e): under 4 fps, over 500 frames dropped a run | Screen mostly still, 15 s runs |
| [Encode hot path](benchmarks/components.md#encode-hot-path-adr-0050) | Capture to file, mean: 22.2 to 29.6 ms before the change, 4.8 to 10.1 after | Synthetic source, runs matched exactly |
| [Mux and write path](benchmarks/components.md#mux-and-write-path-adr-0051) | Allocations per packet: 3.13 before, 0.01 after | Synthetic source |
| [Quality of the software encoder](benchmarks/harness.md#quality-at-equal-bitrates-adr-0326) | Against x264 at equal bitrates: ahead on scrolling text, 1 to 2 VMAF points behind on hard motion from 3 Mb/s | Two synthetic 720p clips |
| [Memory with the software encoder](benchmarks/harness.md#memory-while-recording-with-rav1e) | Stops rising steeply within the first minute | Busy computer |
| [Program preview](benchmarks/components.md#program-preview-on-the-gpu-adr-0030) | 1080p preview through the service: 43 ms a frame on the processor, 5.9 ms on the GPU | Synthetic 3440×1440 source |
| [Three previews at once](benchmarks/components.md#previews-through-memory-and-on-the-card-adr-0355) | 20.9 ms before the change, 2.4 ms after | One run each |
| [Whole app with two canvases and a camera](benchmarks/components.md#memory-given-back-and-the-librarys-player-adr-0357) | 388 MiB of working set, 37 to 40 % of a core | One run |
| [Audio mixing](benchmarks/components.md#audio-mix-cost-per-10-ms-block-adr-0021) and [up to 16 tracks](benchmarks/audio-tracks.md) | About 1 % of real time | Simulated devices |
| [Interface rendering](benchmarks/components.md#ui-rendering-adr-0040) | Nothing drawn at rest | Headless, debug build |
| [Filters](benchmarks/filters.md), [Instant Delay storage](benchmarks/delay-ring-io.md) | See the page | See the page |

</details>

## Passes of 2026-12-31

Open Record before and after ADR-0473 (a scene of one layer has no canvas),
and OBS Studio 32.2.2, each in its turn, ten runs each. Median, lowest and
highest. The builds, the settings and what bounds these figures are in
[the folder of the runs](benchmarks/obs-2026-12-31/README.md).

At rest, the clip playing in the one source of the scene, window in front:

<!-- generated:passes-rest -->
10 runs of Open Record before, 10 runs of Open Record after, 10 runs of OBS Studio.

| Metric | Open Record before | Open Record after | OBS Studio |
|---|---|---|---|
| Processor, % of one core | 9.9 (9.7–10.1) | 9.7 (9.5–10.2) | 7.4 (6.9–8.0) |
| Memory (working set), MiB | 107.9 (107.6–108.6) | 108.7 (108.1–109.3) | 168.8 (168.2–169.6) |
| Memory (private bytes), MiB | 111.9 (111.4–113.6) | 110.7 (110.2–111.9) | 199.7 (198.2–202.1) |
| Video memory, MiB | 77.8 (77.8–78.8) | 76.2 (76.2–76.2) | 37.6 (37.6–37.6) |
| GPU, 3D engine, % | 1.9 (1.8–1.9) | 1.8 (1.8–1.9) | 0.8 (0.8–0.9) |
<!-- end:passes-rest -->

Recording 1080p60, NVENC H.264:

<!-- generated:passes-recording -->
10 runs of Open Record before, 10 runs of Open Record after, 10 runs of OBS Studio.

| Metric | Open Record before | Open Record after | OBS Studio |
|---|---|---|---|
| Processor, % of one core | 13.9 (13.5–14.3) | 14.0 (13.8–14.4) | 10.4 (10.0–11.5) |
| Memory (working set), MiB | 152.3 (151.8–153.3) | 153.2 (152.0–153.8) | 243.7 (241.3–245.6) |
| Memory (private bytes), MiB | 271.9 (270.2–274.8) | 237.4 (233.0–239.6) | 350.1 (348.1–352.1) |
| Video memory, MiB | 226.7 (224.7–228.5) | 191.0 (188.5–193.8) | 173.9 (173.9–173.9) |
| GPU, 3D engine, % | 4.9 (4.3–5.5) | 4.2 (3.1–4.8) | 2.8 (2.5–3.0) |
| GPU, encode engine, % | 18.3 (17.9–18.6) | 19.5 (19.2–19.7) | 21.9 (21.4–22.3) |
<!-- end:passes-recording -->

The change took 36 MiB of video memory and 35 MiB of private bytes off a
recording, and 1.6 MiB of video memory off the application at rest. It
left the processor where it was. The encode engine reads 1.2 points higher
after it; the files are the same size and rate, and the cause was not
found.

## Methodology and reproduction

<details>
<summary><strong>How the numbers are made, and the rules for publishing them</strong></summary>

- Runs of the two applications alternate, one application at a time, except
  in the series that records with both at once.
- The tables show the median of the runs. Delays around a recording take
  every recording of every run, three per run at 1080p.
- (OBS − Open Record) / OBS gives the percentages. Shares are compared in
  points, and a percentage is left out when OBS is under 5 %.
- With 3 to 6 runs no significance test is made. "Ranges overlap" says that
  the best run of the application behind equals or beats the worst run of the
  one ahead.
- The raw files are published, with the same hardware, driver, codec,
  bitrate and clip for both applications. The full list is in the
  [protocol](benchmarks/protocol.md#non-negotiables).

</details>

<details>
<summary><strong>Run the comparison again</strong></summary>

`tools/bench/compare/compare.py` starts both applications with settings of
their own, plays the clip, records and reads the counters from outside both.
Its first lines list what it needs.

```text
python tools/bench/compare/compare.py --work DIR --openrecord openrecord.exe --obs OBSDIR --clip CLIP --display DISPLAY3 --slots=X,Y/X,Y solo start both uhd
python tools/bench/compare/compare.py --work DIR table
python tools/bench/compare/compare.py --work DIR verify
```

The longer comparison, against a pinned OBS version, is
[one command per run](benchmarks/protocol.md#the-owners-runs-adr-0326).

</details>

<details>
<summary><strong>Draw the charts and tables again</strong></summary>

The charts and the tables beside OBS above are generated from the raw files.
Python alone is enough:

```text
python tools/bench/charts.py
python tools/bench/charts.py --check
python -m unittest discover -s tools/bench
```

The first writes the pictures and the tables here and in the README, the
second says whether they are up to date. For new runs, set `RUNS` and
`SERIES` in the script.

</details>

<details>
<summary><strong>Raw measurements</strong></summary>

- Beside OBS Studio: [`results-cycles.jsonl`](benchmarks/obs-2026-12-24/results-cycles.jsonl)
  (main table), [`results.jsonl`](benchmarks/obs-2026-12-24/results.jsonl)
  (launches, first runs, both at once, 2160p),
  [`results-repeats.jsonl`](benchmarks/obs-2026-12-24/results-repeats.jsonl)
  (before and after ADR-0359), and [their page](benchmarks/obs-2026-12-24/README.md).
- Harness, on a busy computer: [first run](benchmarks/cpu-harness-2026-12-22/README.md)
  and [round 11](benchmarks/harness-2026-12-22-round11/README.md).
- [Encoder quality](benchmarks/quality-2026-12-22/README.md), with pictures.
- [Instant Delay storage](benchmarks/delay-ring-io.md).

</details>

## More measurements

- [Component measurements](benchmarks/components.md), 2026-12-12 to
  2026-12-24.
- [Benchmark harness and encoder quality](benchmarks/harness.md), 2026-12-22.
- [Protocol, scenarios and budgets](benchmarks/protocol.md), and the
  [Instant Delay plan](benchmarks/instant-delay.md).

<details>
<summary><strong>Where the former sections of this page are</strong></summary>

Older documents name sections of this page. They kept their titles.

| Section | Now in |
|---|---|
| Non-negotiables, Reference application, The owner's runs, OBS baseline protocol, Comparing an encoder run with OBS, Scenarios, Goals and budgets, Metrics, Reproducibility, Open questions | [protocol.md](benchmarks/protocol.md) |
| Benchmark harness, Memory while recording with rav1e, Quality: PSNR and SSIM, Quality at equal bitrates | [harness.md](benchmarks/harness.md) |
| Component measurements so far, Program preview, UI rendering, The Production workspace with cached views, Program preview on the GPU, 1080p60 screen recording, Audio mix cost, AAC encode cost, Audio with 1 to 16 tracks, Encode hot path, Mux and write path, Previews through memory and on the card, Memory given back, Instant Delay: encoders and systems, Instant Delay: content at another speed | [components.md](benchmarks/components.md) |

</details>
