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
| Processor, idle | 7.9 % (6.8–8.4) | 6.5 % (4.8–14.2) | overlap |
| Processor, recording | 13.1 % (10.7–14.8) | 6.2 % (5.7–13.5) | OBS |
| Video memory, idle | 88 MiB | 38 MiB | OBS |
| Video memory, recording | 210 MiB | 174 MiB | OBS |
| 3D engine, recording | 2.9 % (2.9–3.0) | 3.3 % (3.2–3.4) | Open Record |
| Encode engine, recording | 32.6 % (32.0–32.9) | 32.8 % (32.4–33.0) | same |
| Pictures equal to the one before | 79 of 11419 (0.69 %) | 2 of 11912 (0.02 %) | OBS |

## At once, 1080p60 (3 runs)

| | Open Record | OBS Studio |
|---|---|---|
| Working set, recording | 177 MiB | 242 MiB |
| Processor, recording | 12.0 % (11.9–12.5) | 5.5 % (4.8–6.9) |
| Stop key to file released | 95 ms (69–115) | 112 ms (105–127) |
| Pictures equal to the one before | 55 of 8035 (0.68 %) | 3 of 8038 (0.04 %) |

## Alone, 2160p60 at 40000 kb/s, the same clip scaled up (3 runs each)

| | Open Record | OBS Studio |
|---|---|---|
| Working set, recording | 209 MiB (209–214) | 329 MiB (328–329) |
| Private bytes, recording | 781 MiB (771–794) | 836 MiB (836–836) |
| Processor, recording | 12.7 % (12.3–12.8) | 10.6 % (4.9–12.8) |
| Video memory, recording | 610 MiB (598–626) | 659 MiB (659–659) |
| Stop key to file released | 87 ms (54–106) | 122 ms (111–123) |
| Pictures equal to the one before | 2 of 6802 | 0 of 7137 |

## What to take from it

- Open Record starts, starts a recording and closes sooner, and holds
  less memory.
- OBS uses about half the processor at 1080p60, and less video memory.
  Two runs without the Mobile canvas (`pc-only`) measured 12.3 %: the
  second preview is not the reason.
- **A defect of Open Record:** 14 to 25 pictures of each 48 s 1080p
  recording repeat the one before, although its log counts
  `repeated=0`. The cause is not known yet.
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
- The processor time of OBS falls in two groups, near 6 % and near 13 %,
  from run to run; why is not known.

## Again

`tools/bench/compare/compare.py` makes these runs; its first lines say
how. `results.jsonl` holds every run (`cpu` in percent of one core,
memory in MiB). The clip is the one of `owner-run.ps1 clip`, SHA-256
`266b2bcfb53d0cd84d93f88faaa5f802904c879206e1829a8a8a2af8889686dc`.
