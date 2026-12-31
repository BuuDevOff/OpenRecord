# Open Record before and after ADR-0474, and OBS Studio, 2026-12-31

Ten runs of each, one application at a time, each starting a pass in its
turn. `results.jsonl` holds every run, those left out included (`busy`).
The tables of `docs/benchmarks.md` are made from it by
`tools/bench/charts.py`.

- Open Record before: release build of `d4074d2e` (`"app": "was"`). After:
  release build of `a747f05a` (`"app": "or"`). Both built with the version
  set to `1.0.0`, because a beta build does not open before the question
  about statistics is answered; statistics, reports and usage were off.
- OBS Studio 32.2.2, a copy with settings of its own and first-party plugins
  only, Display Capture with its default method.
- Ryzen 7 7800X3D, GeForce RTX 3090 Ti, Windows 11 26300.
- Both: one source, the display on which the clip plays at 60 Hz and
  1920×1080 (sha256 of the clip `5ed9ef2b…20993`); canvas 1920×1080 at
  60 fps; NVENC H.264, CBR 12000 kb/s; window 1080×900, in front.
- `video`: the application open for 12 s, then 30 s measured. `1080p`: a
  recording measured for 40 s; three files a run.
- Processor: cycles of the process, as a share of one core. Video memory:
  dedicated bytes of the process, as Windows counts them.

## Against the protocol

`docs/benchmarks/protocol.md` redoes a run when more than 5 % of the
computer was busy elsewhere. This computer rests at about 7 %, so a run
waited for less than 11 % and was redone above 13 %, the player of the clip
(11 to 13 % of the computer) left out of both. Four runs were redone. The
streaming scenario was not run: the tool has no sink for it. The scene
without a moving picture was not run either: the wallpaper of the display
moves.

## What bounds the figures

Single runs or pairs, on the build before unless said, window 1080×900.
They place the costs; they are not the ten-run medians above.

**Video memory at rest, 76 MiB against 38 MiB.**

| State | Open Record | OBS Studio |
|---|---|---|
| Empty scene, minimised | 30.8 MiB | – |
| Empty scene, window 1080×900 | 44.1 MiB | – |
| Empty scene, window 1080×1800 | 60.5 MiB | – |
| One display, window 1080×900 | 77.8 MiB | 37.6 MiB |
| One display, window 1080×1800 (after) | 91.9 MiB | 42.9 MiB |

- The window costs 16 bytes a pixel: the interface library (GPUI, used as
  published) keeps three buffers of the window and a depth buffer, 14.8 MiB
  at 1080×900 and more as the window grows. OBS grows by 5 bytes a pixel.
  Changing that means carrying a patched copy of the library.
- A 1920×1080 display adds 34 MiB: Windows.Graphics.Capture draws into four
  buffers of 8 MiB, three of which may be lent at once (ADR-0439,
  ADR-0359). With three buffers and two lent the application took 83.5 and
  85.1 MiB against 76.2: the frames that could not be lent were copied, and
  the copies cost more than the buffer saved.
- The previews draw on a device of their own, about 13 MiB with their
  targets, of which ADR-0474 took 1.6.
- A recording adds its own device, a second capture of the display (four
  more buffers, 33 MiB) and the encoder. One capture cannot serve both: the
  textures of one device are not read by the other (ADR-0355).

So less than 35 MiB cannot be reached with a display in the scene: the
empty application is at 31 to 44 MiB before the first source.

**Processor at rest, 9.7 % of a core against 7.4 %.** By thread, after:
main 4.2 %, 64 unnamed threads (the graphics driver and Windows) 2.8 %,
the two previews 1.9 %, everything else under 0.3 % each. OBS: its graphics
thread 5.5 %, unnamed threads 1.6 %.

- Each preview picture makes the interface draw the window once, 62 times a
  second (counted). The time is spread over the layout and the painting of
  the interface library; no part of ours stands out in the profile.
- The cost follows the pictures drawn: with the window neither active nor
  under the pointer the previews draw 30 a second (ADR-0431) and the
  application takes 6.8 % of a core (main 2.8 %, unnamed 2.0 %, previews
  1.2 %). OBS was not measured in that state.
- OBS draws its preview on the graphics card into its own window. Open
  Record reads each preview picture back and hands it to the interface
  library, which has no way in for a texture on Windows.

**Not verified.** The bytes of a scene of one layer were compared with those
of the canvas on a GeForce RTX 3090 Ti and on the software adapter of
Windows; Intel and AMD cards were not tried.
