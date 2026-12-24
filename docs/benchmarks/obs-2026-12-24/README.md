# Open Record and OBS Studio on one computer, 2026-12-24

The first runs of both applications side by side. They are not the
baseline of ADR-0326: OBS is 32.2.2, not the pinned 33.0.3, the runs are
short (40 s measured) and the computer was in use, 17 to 20 % of its
processor busy in every run. Compare the two columns with each other, not
with other pages.

- Open Record: release build of `12b458b8`. OBS Studio 32.2.2, a copy
  with settings of its own and first-party plugins only.
- Ryzen 7 7800X3D, GeForce RTX 3090 Ti (driver 621.40), Windows 11 26300.
- Both: display capture of the same clip, playing at 60 Hz at
  1920×1080; canvas 1920×1080 at 60 fps; NVENC H.264 P4, low latency, CBR
  12000 kb/s, 2 s keyframes, no B-frames, spatial AQ; fragmented MP4 with
  one silent AAC track at 160 kb/s; window 1080×900, in front.
- Runs alternate. Processor figures are a share of **one** core. Memory
  is that of the application and its child processes.

## Alone, 1080p60 (4 runs each; median, lowest to highest)

| | Open Record | OBS Studio | Better |
|---|---|---|---|
| Start to window shown (6 starts) | 325 ms (314–374) | 1272 ms (1248–1299) | Open Record |
| Start to window answering (6 starts) | 438 ms (425–479) | 1464 ms (1394–1501) | Open Record |
| Close to process gone (6 starts) | 105 ms (78–117) | 208 ms (185–219) | Open Record |
| Record key to file created | 29 ms (8–46) | 146 ms (52–173) | Open Record |
| Stop key to file released | 79 ms (61–104) | 111 ms (106–129) | Open Record |
| Time between the keys missing from the file | 36 ms (10–86) | 66 ms (53–85) | overlap |
| Working set, idle | 110 MiB (109–114) | 169 MiB (169–169) | Open Record |
| Working set, recording | 175 MiB (173–180) | 242 MiB (241–243) | Open Record |
| Private bytes, idle | 145 MiB (144–146) | 199 MiB (199–200) | Open Record |
| Private bytes, recording | 332 MiB (332–337) | 349 MiB (348–351) | Open Record |
| Video memory, idle | 88 MiB | 38 MiB | OBS |
| Video memory, recording | 210 MiB | 174 MiB | OBS |
| 3D engine, recording | 2.9 % (2.9–3.0) | 3.3 % (3.2–3.4) | Open Record |
| Encode engine, recording | 32.6 % (32.0–32.9) | 32.8 % (32.4–33.0) | same |
| Pictures equal to the one before | 79 of 11419 (0.69 %) | 2 of 11912 (0.02 %) | OBS |

## Processor, 1080p60, counted in cycles

This page first gave Open Record 13.1 % and OBS 6.2 % while recording.
**Those figures were wrong.** They came from the processor times of
Windows, which count whole ticks of 15.6 ms and miss or double loads this
small: they put OBS near 6 % or near 13 % from one run to the next. The
tool now reads the cycles each process used, and the runs were made again
the same evening, alternating with OBS. Share of one core; median, lowest
to highest.

| | Open Record before | Open Record after ([ADR-0358](../../adr/0358-less-processor-time-at-rest-and-while-recording.md)) | OBS Studio |
|---|---|---|---|
| Runs | 2 | 3 | 5 |
| Idle | 9.5 % (9.3–9.8) | 5.8 % (5.3–7.2) | 7.0 % (6.3–7.6) |
| Recording | 15.1 % (14.0–16.1) | 9.2 % (8.2–10.4) | 12.1 % (9.1–12.4) |

- Before is the build of the other tables. Its two runs were made after
  the three of the new build, not in turn with them, each set in turn with
  runs of OBS.
- The ranges of Open Record after and of OBS overlap: the two are close,
  and few runs were made. Counted thread by thread in an earlier single
  run each, recording took 9.0 % and 8.6 %, idle 4.9 % and 7.0 %.
- Without sound. The meters of a real one draw the window more often.
- Pictures equal to the one before: 32 and 80 of about 2870 before, 25, 28
  and 44 after, 0 to 2 for OBS. ADR-0359 removed them, see below.
- Starts took 0.33 to 0.92 s in these runs, with the old build as with the
  new one, and OBS 1.2 to 3.5 s: the computer was busier.

## At once, 1080p60 (3 runs)

| | Open Record | OBS Studio |
|---|---|---|
| Working set, recording | 177 MiB | 242 MiB |
| Stop key to file released | 95 ms (69–115) | 112 ms (105–127) |
| Pictures equal to the one before | 55 of 8035 (0.68 %) | 3 of 8038 (0.04 %) |

## Alone, 2160p60 at 40000 kb/s, the same clip scaled up (3 runs each)

| | Open Record | OBS Studio |
|---|---|---|
| Working set, recording | 209 MiB (209–214) | 329 MiB (328–329) |
| Private bytes, recording | 781 MiB (771–794) | 836 MiB (836–836) |
| Video memory, recording | 610 MiB (598–626) | 659 MiB (659–659) |
| Stop key to file released | 87 ms (54–106) | 122 ms (111–123) |
| Pictures equal to the one before | 2 of 6802 | 0 of 7137 |

## Repeated pictures, before and after ADR-0359

The display of the clip refreshes at 60 Hz and the main one at 100 Hz.
Same clip and settings, 48 s each, the builds in turn.

| | Before | After | OBS Studio |
|---|---|---|---|
| Pictures equal to the one before, of about 2870 | 23, 24, 28 | 1, 1, 2 | 2, 2 |
| Processor, recording (2 runs in turn) | 9.3 % | 9.7 % | not in these runs |
| Processor, idle | 5.0 % | 5.4 % | not in these runs |
| Private bytes, recording | 345 MiB | 363 MiB | not in these runs |
| Video memory, recording | 232 MiB | 258 MiB | not in these runs |

The first run of each build and those of OBS come from two series of
which only the first recordings count: the clip was missing from the
others, for both applications, so they were left out. The four runs in turn are in
`results-repeats.jsonl`. Not measured again: 2160p, both at once, and
screens at other rates.

## What to take from it

- Open Record starts, starts a recording and closes sooner, and holds
  less memory.
- Open Record used more of the processor than OBS until ADR-0358. Since
  then it uses about as much while recording, and a little less idle.
- OBS uses less video memory.
- Until ADR-0359, 14 to 44 pictures of each 48 s 1080p recording of Open
  Record repeated the one before, although its log counted `repeated=0`.
  Since then it is 1 or 2, as for OBS.
- Every recording decodes without an error, and no log of Open Record
  counts a skipped picture. OBS's logs name no lagged or skipped frame.

## What it does not show

- Streaming, real sound, several sources, filters, software encoding,
  other graphics cards, long runs, and picture quality (no VMAF: the
  recordings are not aligned with the clip).
- Each application captured the way it chose itself: Windows Graphics
  Capture for Open Record, desktop duplication for OBS.
- Open Record also previews its Mobile canvas, except in `pc-only`, and
  its replay memory cannot be turned off: it was set to 1 s and 1 MiB.
- Starts are warm: the first one is left out. A key press is seen by
  polling, every 40 ms in Open Record and 25 ms in OBS.
- The `cpu` of `results.jsonl` comes from the processor times of Windows
  and is not to be used. That of `results-cycles.jsonl` comes from cycles.

## Again

`tools/bench/compare/compare.py` makes these runs; its first lines say
how. `results.jsonl` holds every run (`cpu` in percent of one core,
memory in MiB). The clip is the one of `owner-run.ps1 clip`, SHA-256
`266b2bcfb53d0cd84d93f88faaa5f802904c879206e1829a8a8a2af8889686dc`.
