# The campaign: every scenario beside OBS Studio, by one command

What `tools/bench/campaign.ps1` measures, how to run it and how to read
what it writes. It holds no result: the passes and their tables land in
the work folder, and what is published is copied to
`docs/benchmarks/<date>/` with a README, as
[obs-2026-12-31](../obs-2026-12-31/README.md) was. The method is that of
[the protocol](../protocol.md#the-campaign); this page is the manual.

## The command

```powershell
tools\bench\campaign.ps1 -OpenRecord C:\b\openrecord.exe -Obs C:\b\obs `
    -Clip C:\b\clip.mkv -Display DISPLAY3 -Slots '-1080,-237/-1080,700' -Build <commit>
```

About 9 hours with nobody at the computer: 4 h for the nine scenarios of
ten passes, 20 min for the cycles, 4 h 20 for the two long recordings
(2 h each, and their files read back). Waiting at the gate and passes made
again come on top. Stopped, it goes on where it was when the same command
is given again. `-Runs 1 -SoakSeconds 300 -Cycles 10` is a trial of
everything in about 40 min.

It needs, and checks none of it for you:

- **Open Record**: a release build whose version in `Cargo.toml` has no
  `-alpha` or `-beta` part. A beta opens only once the question about
  statistics is answered (ADR-0380), and the campaign answers no to all
  three; with a beta the shortcuts then do nothing. Build it for this, do
  not publish it: set `version = "1.0.0"` in the root `Cargo.toml`, run
  `cargo build --release -p openrecord-desktop`, copy `openrecord.exe`
  out, and put `Cargo.toml` and `Cargo.lock` back.
- **OBS Studio 32.2.2**: a copy of its folder (`bin`, `data`,
  `obs-plugins`) made for this, third-party plugins taken out. Its
  `config` folder is rewritten at every scenario; an installed OBS and its
  settings are never read or written.
- **The clip**: 1920×1080 at 60 fps, on a 60 Hz display of that size that
  both capture. `tools\bench\owner-run.ps1 clip` makes one from a formula.
- **The slots**: the corners of the two windows (1080×900 each), on
  another display than the clip's.
- Python with `psutil` and `numpy`; `ffmpeg`, `ffplay` and `ffprobe` on
  the PATH. Nothing is downloaded.

Each step can be asked for alone: `-Steps solo,stream`. The tables are
written again at the end of every command (`summary.md` in the work
folder), by `python tools/bench/summarise.py WORK\results.jsonl`.

## The scenarios

Both applications: one scene, one source (the display the clip plays on,
1920×1080), canvas at 60 fps, NVENC H.264, CBR, preset P4, low latency,
2 s between keyframes, no B-frames, fragmented MP4, no sound device. One
application at a time, each starting a pass in its turn, window 1080×900
in front. Ten passes after a pass 0 that is written and left out.

| # | Step (tag) | What a pass is | Canvas, bit rate |
|---|---|---|---|
| 1 | `still` | open for 12 s, then 30 s measured, nothing moving: the first picture of the clip covers the display, shown once by `ffplay` (asked to loop one picture it took 64 % of a core; shown once, 0.5 %). The wallpaper of this computer moves, so the display is never left bare | 1920×1080 |
| 2 | `video` | the same, the clip playing | 1920×1080 |
| 3 | `solo` (`1080p`) | a recording measured for 40 s after 8 s, then two of 5 s | 1920×1080, 12000 kb/s |
| 4 | `qhd` (`1440p`) | a recording measured for 30 s | 2560×1440, 24000 kb/s |
| 5 | `uhd` (`2160p`) | a recording measured for 30 s | 3840×2160, 40000 kb/s |
| 6 | `stream` | a stream to a receiver on this computer, then a recording of it measured for 40 s; one encoder for both in both applications (`recording_codec: usual`; `RecEncoder=none`) | 1920×1080, 6000 kb/s |
| 7 | `canvases` | one recording of the PC and the Mobile canvas (1080×1920) at once, two files, measured for 30 s. Open Record only | 1920×1080 and 1080×1920, 12000 kb/s |
| 8 | `clips` | the last 30 s kept ready (256 MiB at most) with nothing recorded, 30 s measured, then one clip saved by its key | 1920×1080, 12000 kb/s |
| 9 | `soak` | one recording of `-SoakSeconds` (7200), a point every 10 s | 1920×1080, 12000 kb/s |
| 10 | `cycles` | `-Cycles` (100) recordings of 3 s in one session, memory and handles read 1.5 s after each | 1920×1080, 12000 kb/s |
| 11 | `launch` | launch, a recording of 5 s, stop | 1920×1080, 12000 kb/s |

The display is 1920×1080 in every scenario: at 1440p and 2160p both
applications scale it up to the canvas, which is what a recording above
the size of one's display is.

**The receiver (6).** `ffmpeg -listen 1 -i rtmp://127.0.0.1:19351/live/bench
-c copy -f null -`, started for each pass, the listener the tests of
`openrecord-streaming` use. It takes one stream, counts its pictures and
throws them away; nothing leaves the computer. What it took of the
processor is left out of "busy elsewhere", as the player of the clip is.
Open Record gets a destination of its own in `destinations.json`, with no
account and no key kept by Windows; OBS a custom service in its profile.

**Going live (6).** OBS has a key for it. Open Record has none, so its
Go Live and End Live buttons, and the answer to "End the stream?", are
pressed by name through Windows' UI Automation, as a screen reader would;
its interface is set to English for this scenario so that the names hold
on any computer. Two things follow, and both are reasons for the key
named under [what is missing](#what-is-missing):

- `live_ms` (press to 60 pictures received) is not comparable between the
  two: Open Record's holds the start of PowerShell and of UI Automation;
  OBS's is a key.
- a program that reads the interface as a screen reader makes Open Record
  keep its description of the interface up to date for the rest of that
  session. What that costs during the stream was not measured apart; OBS
  is not read that way.

**A second canvas (7).** OBS Studio 32.2.2 draws one canvas; a second one
takes a third-party plugin, which the copy must not hold. The scenario has
no OBS column, and no stand-in is measured in its place.

**Clips (8).** Open Record: `clipping` on, 30 s, and `clips.game` off so
that the scene is kept and not the window that fills a display, which
would be the player of the clip. OBS: its Replay Buffer, 30 s and 256 MB,
started with the application (`--startreplaybuffer`), on the recording's
encoder. Both therefore encode the whole time.

**Stability (9).** Growth is the slope, by least squares, of the 10 s means
after the first tenth of the recording (a minute at least), told per hour,
for the working set, the private bytes, the dedicated and the shared GPU
memory, the handles and the threads. One pass of each application by
default (`-SoakRuns`): ten would take 40 hours. There is no pass 0; the
beginning left out stands for it.

**Cycles (10).** Every file is read back by `ffprobe` (`unreadable` counts
those that are not). Growth is the slope per cycle after the first five,
and the difference between the last and the fifth point (`total`). One
pass of each by default (`-CycleRuns`).

**Launch (11), warm and cold.** `launch` is warm: its pass 0 has read the
files once. Launch to window shown is the first visible top-level window
of the process larger than 600×400; to interface answering, the first time
that window answers a message within 20 ms. Stop key to file ready is
until the file can be opened with no sharing, that is once the
application has closed it; it is then read back by `ffprobe`
(`readable`).

A cold start is the first since the computer started: nothing else is
cold. The file cache cannot be emptied without administrator rights and a
tool that trims memory, which is the very thing never done here. So it is
left to the owner, one pass a restart:

```powershell
# first thing after a restart, once the computer has settled
tools\bench\campaign.ps1 ... -Steps cold
```

Each such command adds one pass of each application under the tag
`launch-cold`, with the seconds since the computer started. A pass that is
not the first start of that file since the restart is written but left out
of the table (`first_since_boot` is missing).

## What a pass holds

Added to `results.jsonl`, one line a pass, in the format of
[obs-2026-12-31](../obs-2026-12-31/results.jsonl). The keys that were
there are unchanged; the new ones are `gate`, `build` (now written by the
tool), `counts`, `series`, `growth`, `stream`, `live_ms`, `clips`,
`unreadable`, and in a file `readable`, `lost_frames`, `dup_frames`,
`decoded`, `decode_errors`, `canvas`.

Measured from outside the process, the same way for both (`idle` at rest,
`rec` while recording; means of one sample a second):

| Key | What |
|---|---|
| `cpu` | processor time of the process and of every process it started, all threads summed, as a share of one core; from cycle counts, not from the 15.6 ms ticks |
| `busiest` | the same for its busiest thread |
| `switches` | times a second a thread of the process gave the processor up by itself (voluntary context switches): the wake-ups |
| `ws`, `private` | working set and private bytes, MiB, as Windows counts them. Nothing is trimmed, before or during a pass |
| `vram`, `gpu_shared` | dedicated and shared GPU memory of the process, MiB (`GPU Process Memory`) |
| `gpu_3d`, `gpu_copy`, `gpu_encode` | the 3D, Copy and Video Encode engines, percent, for the process (`GPU Engine`) |
| `threads`, `handles` | their counts |

Measured beside the process over the same seconds (`idle_sys`, `rec_sys`),
for every application and for an Open Record given with `-Against` alike:

| Key | What |
|---|---|
| `cpu`, `player` | the whole computer busy, percent, and what the clip's player takes of it |
| `dwm_cpu` | processor time of dwm.exe, the desktop's compositor, every one of them, as a share of one core |
| `dwm_3d`, `dwm_copy` | its 3D and Copy engines, percent |
| `dwm_vram`, `dwm_shared` | its dedicated and shared GPU memory, MiB |

Open Record presents its preview beneath its window from the graphics
card (ADR-0474), and dwm.exe composes it: a gain in the process counts
only if these do not rise by as much. The tables show them under each
application.

Counted in the first file of a pass, after the pass:

| Key | What |
|---|---|
| `lost_frames` | pictures missing: the gaps between the time stamps of its packets, in sixtieths of a second |
| `dup_frames` | pictures equal to the one before, by decoding the file at 480×270 in grey (mean difference under 0.02 of 255). A capture of a display gives some even when nothing is wrong, in both applications: compare the two, not with zero |
| `decoded`, `decode_errors` | pictures decoded, and errors the decoder wrote |

Told by the application in its own log (`counts`), never measured here,
and shown apart in the tables:

| Figure | Open Record | OBS Studio |
|---|---|---|
| Encode latency | P50, P95 and P99 (`program pipeline stopped`); P50 and P99 only when the recording has a pipeline of its own | none; the time to hand a picture to the encoder instead (`encode_submit_ms`) |
| Frame time | none | shortest, median and longest time between two pictures and the share of them within 2 % of a sixtieth of a second; median and P99 of the time to render one (its profiler). No P95 or P99 of the time between two |
| Pictures repeated, late, not encoded | `repeated`, `late`, `slots_skipped`, `skipped_busy` | `lagged`, `skipped` |
| Preview pictures drawn and not presented | `presents_not_taken` of `preview counts` (written when a pipeline stops) and of `recording pipeline counts`, since launch; `late_reads` beside it | none |
| Stream | `stream destination counts` | `dropped` |

## The gate

A pass starts only when no game (`fivem`, `gta5`, `valorant`, `cs2`) and
no compiler runs, no other Open Record or OBS Studio is open, and the
whole processor has been under `-Calm` percent for 3 s. A pass during
which the rest of the computer (everything but the application, the
player of the clip and the receiver) took more than `-Busy` percent is
written with `busy`, left out of the tables and made again, twice at
most. The values used and what was seen at the gate are in every pass
(`"gate": {"calm": …, "busy": …, "seen": …}`).

The defaults are the protocol's (6 and 5). A computer that rests above
them never starts: on the one of 2026-12-31, which rests at about 7 %,
`-Calm 11 -Busy 13` was used and said so. Never more than that, and the
README of the published runs says which.

A pass is also thrown away and made again when the window of the
application was not the one in front at its place, at nine points of it,
at the start or at the end of what was measured (`covered`): a covered
window stops drawing its previews, and one such pass read 1.7 % of a core.
The same is asked of the player on the display of the clip, so that
another measurement's player over it is not what gets captured.

The clip plays only while a pass runs. Several measurements waiting on
the same computer therefore see it calm between two passes and take
turns; the shortcuts (Ctrl+Shift+F20 to F24) are the computer's, which is
why a pass is thrown away when another Open Record or OBS Studio opens
during it. Only processes the tool started are ever stopped: their
process ids are kept in `pids.jsonl`, and each is put in a job of Windows
that ends it when the tool ends, by itself, by Ctrl+C or killed, so that
no player stays over a display. A run refuses to start while a process of
an earlier run still lives, and names it.

The tool takes no picture of the screen, of a region or of a window. The
applications capture the display of the clip, as the scene says; the
player covers that display during a pass, and the recordings are deleted
once read back, those of a pass that was thrown away included, unless
`-KeepFiles` is given.

## What is missing

| Missing | Why | What would give it |
|---|---|---|
| Frame time P95 and P99 of Open Record | shown in its Stats panel only; no log line, no file | two fields (`frame_p95_us`, `frame_p99_us`) in `program pipeline stopped` and `recording pipeline counts` |
| Frame time P95 and P99 of OBS | its profiler logs the shortest, the median and the longest time between two pictures, and a share within 2 % | nothing short of a plugin |
| Encode latency of OBS | not logged | nothing short of a plugin |
| Encode latency P95 when Open Record records on a pipeline of its own | `recording pipeline counts` has P50, P99 and the maximum | `encode_p95_us` in that line |
| Allocations per frame | Open Record counts them in test builds only; OBS does not | a counting allocator switched on by an environment variable in a release build, its total and the pictures drawn written when a pipeline stops |
| A key for going live in Open Record | `production::ToggleRecord` and `SaveClip` can be background shortcuts; no action starts or ends a stream | a `production::ToggleLive` action allowed in `background_hotkeys` |
| Multi-Canvas in OBS | one canvas | – |
| Cold start without a restart | see above | – |

## Impact on a game's frame rate

Not measured by the campaign, and no game is started by it. What it takes:
a scene the graphics card cannot draw as fast as asked, with a counter of
its pictures, run alone and then beside each application while it records
the display the scene is on; the loss of pictures a second, and of the
lowest 1 %, is the impact.

`tools/bench/fps_impact.py` does that with nothing downloaded: a fractal
drawn with WebGL by the Microsoft Edge of Windows, its frame rate set free
of the display, each picture read back so that one counted is one drawn.

```powershell
python tools\bench\fps_impact.py --work W --at 720,-1080 --label alone
# start a recording in Open Record, then:
python tools\bench\fps_impact.py --work W --at 720,-1080 --label open-record
# the same with OBS Studio, then:
python tools\bench\fps_impact.py --work W table
```

Raise `--load` until the 3D engine of the card is above 95 % alone. It
shows the cost on the graphics card: composition, copies, the encoder
sharing the card. It has no processor load of its own, so it does not show
what sharing the processor costs a game that is bound by it; for that, a
real game and PresentMon (a download), which stays the owner's to run.
