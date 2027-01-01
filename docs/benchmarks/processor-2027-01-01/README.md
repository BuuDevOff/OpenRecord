# Where the processor goes, at rest and while recording, 2027-01-01

The baseline of the processor work that led to ADR-0474, and the
breakdown that chose it. Ten runs of each application, one at a time.
`results.jsonl` holds every run (`tools/bench/compare/compare.py`).

- Open Record: release build of `34f30408` (`"app": "or"`), and of the
  older `46fda9fe` (`"app": "was"`), both with the version set to `1.0.0`;
  statistics, reports and usage off.
- OBS Studio 32.2.2, a copy with settings of its own, Display Capture.
- Ryzen 7 7800X3D, GeForce RTX 3090 Ti, Windows 11 26300.
- Same scene for both: one source, the display on which the clip plays at
  60 Hz and 1920×1080; canvas 1920×1080 at 60 fps; NVENC H.264, CBR
  12000 kb/s; window 1080×900, in front. `still`: the same display showing
  one picture that does not move.
- A run waited for less than 11 % of the computer busy elsewhere and was
  redone above 13 %, the clip's player left out: the protocol's 5 % cannot
  be reached on this computer, which rests at 6 to 11 %.
- Processor: cycles of the process, all threads added, as a share of one
  core. Median, P95, (least-most) of ten runs.

## Figures

| | Open Record `34f30408` | OBS Studio |
| --- | --- | --- |
| Still picture, processor % | 1.8, P95 2.0 (1.7-2.0) | 8.0, P95 8.2 (7.8-8.2) |
| Clip, at rest, processor % | 10.7, P95 10.8 (10.5-10.8) | 8.5, P95 8.6 (8.4-8.6) |
| Clip, recording 1080p60, processor % | 13.7, P95 14.1 (13.3-14.1) | 11.5, P95 12.0 (11.2-12.1) |
| At rest, context switches a second | 2676, P95 2706 (2602-2718) | 567, P95 589 (558-601) |
| Recording, context switches a second | 4091, P95 4149 (4041-4175) | 927, P95 944 (910-950) |
| At rest, GPU 3D % | 1.8, P95 1.9 (1.8-1.9) | 0.8, P95 0.9 (0.8-0.9) |
| Recording, GPU 3D % | 4.3, P95 5.2 (3.4-5.4) | 2.8, P95 3.2 (2.6-3.2) |
| Recording, GPU encode % | 19.5, P95 19.9 (19.2-19.9) | 21.9, P95 22.3 (21.2-22.4) |
| GPU copy %, every part | 0.0 | 0.0 |
| At rest, video memory MiB | 76.2 (76.2-76.2) | 37.6 (37.6-37.6) |
| Recording, video memory MiB | 191.2, P95 192.6 (188.3-193.3) | 173.9 (173.9-173.9) |
| At rest, shared GPU memory MiB | 3.9 | 1.3 |
| Recording, shared GPU memory MiB | 16.3 | 23.1 |
| dwm.exe beside it, at rest, processor % | 38.4, P95 39.1 (38.1-39.1) | 28.4, P95 29.5 (28.1-29.6) |
| dwm.exe beside it, recording, processor % | 43.2, P95 44.4 (42.0-44.8) | 30.2, P95 31.0 (28.7-31.1) |

`46fda9fe` reads the same as `34f30408` within the spread, video memory
while recording aside (226.5 MiB, before ADR-0473).

## Breakdown at rest

Cycles by thread over single runs of 15 to 30 s, and a sampling profile of
the window's thread. They place the costs; they are not ten-run medians.

| Where | Points of a core | What it does |
| --- | --- | --- |
| The window's thread | 4 to 5 | GPUI draws the whole window again for each preview picture, about 64 times a second, and makes, fills and frees a texture of its own for the picture |
| The two preview threads | about 2.4 | Draw the scene, then wait for its copy to the processor: 1.8 sleeps a picture |
| The graphics driver's worker thread | about 1.15 | The copies and the uploads above |
| Everything else | about 1.5 | What an empty scene costs: audio mixer and control, capture, timers |

With nothing to show (an empty scene) the process takes 1.5. The clip adds
about 9, all of it on the way from the card to the window. OBS Studio takes
8.5 with the same clip and 8.0 with a still picture: it draws its preview
at the canvas rate whatever the picture does.

## Breakdown while recording

Recording adds 3.0 points to Open Record (10.7 to 13.7) and 3.0 to OBS
Studio (8.5 to 11.5). The distance between the two while recording is the
distance at rest: the preview. A per-thread profile of the recording path
against OBS Studio's was not taken.

## What follows from it

The preview is the whole distance to OBS Studio, at rest and while
recording, and the window's thread is half of it. ADR-0474 presents the
preview from the card, with no copy and no redraw of the window for each
picture. Its own figures are added here once measured under the same
gate.

## Measured with no window

Taken while the computer was in use, so that no window could be opened:
loops that do what one thread of the application does, its cycles and its
context switches read by thread over 5 s. They place costs; they are not
ten-run medians, and the figures of the application itself come with the
campaign.

Two previews drawn at 60 pictures a second from a 1920x1080 picture, at
716x403 and 224x400, each by its thread, on the GeForce RTX 3090 Ti (two
rounds):

| What each picture does | Processor, % of a core | The two preview threads | The driver's thread | Wake-ups a second, each preview thread |
| --- | --- | --- | --- | --- |
| Drawn, then read back to the processor (before ADR-0474) | 3.4 to 3.5 | 2.7 to 2.8 | 0.66 | 203 to 271 |
| Drawn and presented to its surface (ADR-0474) | 2.8 to 2.9 | 0.86 to 0.98 | 1.88 to 1.93 | 61 to 85 |
| Drawn and sent to the card, not presented (scratch) | 1.7 | 1.0 | 0.65 | 121 to 145 |
| Drawn, never sent (scratch) | 0.7 | 0.55 | 0.05 | 61 to 80 |

Three readings for the first two lines, two for the others.

On its own side the surface takes 0.6 point less than the read-back: the
preview threads no longer wait for the copy (1.8 points less), and the
driver's thread presents two surfaces (1.25 more, 0.6 a preview at 60
pictures a second). A picture on screen takes one present, so that part
has no way down short of one surface for both previews, which was not
tried. What the surface removes beyond this is on the window's thread,
which no longer draws the window again for each picture: that is not in
these loops, and is measured with the campaign.

The wait between two pictures, alone, at 60 a second (three readings
each, a debug build):

| | Wake-ups a second | Processor, % of a core |
| --- | --- | --- |
| Before: heard on channels until 16 ms before the tick, then slept | 124 to 129 | 0.29 to 0.30 |
| After: slept whole when the part heard would last under 2 ms | 60 to 62 | 0.13 to 0.16 |

Three threads wait this way while recording: the program canvas and the
two previews.

A recording of 15 s with no window (`gpu_nvenc_h264_motion` of
`tests/tests/gpu_recording_live.rs`: frames of noise, the Direct3D 11
compositor, NVENC H.264 at 1920x1080, 60 a second, 12000 kb/s, fragmented
MP4; 900 frames encoded, none lost), one reading of 8 s by thread:

| Thread | Processor, % of a core | Wake-ups a second |
| --- | --- | --- |
| Encode | 1.18 | 120 |
| Mux | 0.24 | 65 |
| Canvas | 3.29 | 122 |
| Threads with no name (drivers, pools) | 0.72 | 162 |

The canvas line is not the application's: this test hands it frames held
by the processor, and 41 % of its samples are their upload to the card,
16 % a checksum, where the application gets textures from the capture.
The encode thread waits for the encoder inside the driver for nearly all
of its samples. This is the recording service of the tests, not the
program canvas the application records through: the application's own
threads while recording, beside OBS Studio's, are still to be read, and
need its window.

Two other ways to present were tried on the loop above and change
nothing: the swap effect that discards, and a present that waits for the
display (2.8 to 3.1 % of a core for the three).
