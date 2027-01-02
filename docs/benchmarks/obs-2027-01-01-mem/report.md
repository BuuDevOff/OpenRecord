# System memory, launch time and stop time: report of 2027-01-01

Branch `w-mem`, on origin/main d7de76ab. Targets (recording 1080p60,
medians of ten passes): working set 153 → ≤ 140 MiB, private bytes 237 →
≤ 210 MiB, launch to window 331 → ≤ 300 ms, stop key to file ready 77 →
≤ 65 ms.

**No target is shown met, because nothing could be measured beside OBS:**
the owner's Open Record and OBS Studio were open for the whole session and
the harness, rightly, does not run beside them. The changes below are
kept on what was read and on their tests; each still needs its passes,
and the commands are in the [README](README.md). A change that shows no
gain then is to be reverted: each is one commit.

## Where the memory is

One reading of 6f49e8a5 (`attribution/`), MiB, private bytes committed /
of which in RAM:

| | At rest | Recording | After the stop |
|---|---|---|---|
| Whole process | 109.7 / 110.3 | 236.9 / 156.0 | 157.1 / 134.4 |
| Neither heap, stack nor file ("other") | 64.6 / 28.5 | 190.3 / 69.1 | |
| Written pages of libraries | 34.6 / 55.8 | 34.6 / 58.6 | |
| of which `nvwgf2umx.dll` (NVIDIA's Direct3D driver) | 25.7 / 9.9 | 25.7 / 11.5 | |
| `openrecord.exe` itself | 0.2 / 13.4 | 0.2 / 14.6 | |
| Process heap as the reader follows it | 7.3 / 7.0 | 7.6 / 7.4 | |
| Stacks (88, 124, 111 threads) | 3.0 / 1.6 | 4.1 / 2.2 | |

What it says:

- **Private bytes are the graphics driver's, not the program's.** Of the
  127 MiB a recording adds, 96 MiB are two new allocations of 32 MiB and
  one grown to 31.8 MiB, all mapped write-combined (protection `0x404`),
  which only a driver does, and 11 MiB of them are in RAM. Another grows
  from 12.1 to 28.1 MiB with 0.9 MiB in RAM. They come with a Direct3D
  device and an encoder session; how many devices exist is the `vram`
  job's ground (`crates/gpu`). Nothing in `tools/memory` can make them
  smaller, and touching the counters is not done.
- **Threads are not memory.** 88 at rest, 58 of them without a name
  (Windows' pools and the driver's), 30 the program's own, each named.
  All their stacks together touch 1.65 MiB. Fewer threads would change
  the count, not the figures.
- **Three buffers of exactly 3 194 880 bytes, all of it in RAM, appear
  with a recording**: the output buffers of the NVENC encoder, which the
  driver commits whole and writes. The encoder asked for `1 + B-frames +
  2`; see the change below, where the count is shown to follow that
  number.
- **One Direct3D device with one encoder is 135 MiB of private bytes by
  itself**, in a process that does nothing else (`nvenc-buffers/`): 91 MiB
  of driver regions (31.7, 24.0, 18.9 MiB and smaller), 16 MiB of them in
  RAM, and the driver's libraries. The private bytes of Open Record follow
  the number of devices and sessions it holds far more than anything the
  program allocates.
- **What each device and session costs, read step by step** in a test
  process without a window (`device-phases/`, one run each, MiB private /
  working set / threads):

  | Step | Private | Working set | Threads |
  |---|---|---|---|
  | nothing yet | 1.3 | 8.9 | 8 |
  | one device on the NVIDIA card | 53.0 | 40.6 | 15 |
  | NVENC probed and described | 53.5 | 41.7 | 15 |
  | one 1920×1080 H.264 encoder open, 30 pictures | 137.4 | 62.1 | 15 |
  | encoder closed | 129.9 | 55.8 | 16 |
  | device dropped | 65.3 | 30.7 | 8 |

  A second and a third empty device each add 13.5 MiB private, 3.3 MiB of
  working set and 9 threads. Dropping one gives back 2 MiB the first
  time: the driver keeps one device's worth (about 12 MiB private, 2 to
  4 MiB in RAM) for as long as the process lives, once, however many are
  made and dropped after. So: an encoder session, with the two
  1920×1080 pictures the test feeds it (about 16 MiB of them), is 84 MiB
  of private bytes and 20 MiB of working set, the driver's; closing it gives
  back 7.5 MiB and the rest stays with the device; and every device held
  at the same time is 13.5 MiB and nine threads. These are the levers on
  private bytes, and they are in `crates/gpu` and in how many devices the
  program holds, the `vram` job's ground. This job's part of it is the
  encoder probe of the start, which makes a device and drops it: if it is
  the only device ever dropped in a session it costs those 12 MiB; the
  status probe of Record makes and drops one too, so it probably costs
  nothing more. Not shown either way.
- **The rest of what a recording puts in RAM is not named yet**: about
  18 MiB in three allocations that grow (6.7 → 15.1, 5.9 → 12.9, 11.1 →
  13.4 MiB). Their shape (a hundred small regions each) is that of the
  heap of Windows 11, which the reader cannot follow from outside. The
  `heap-sites` build names every block of them by its call site; it was
  built and tested, and not run, for the same reason as everything else.
- **After the stop 47 MiB of private bytes and 23 threads stay**: the
  driver's regions (31.7 and 24.8 MiB) keep their size. Whether a second
  recording adds to them is what the `cycles` step says; not run.

## Kept, to be measured

| Commit | Change | Why | What it should move | What else could move |
|---|---|---|---|---|
| daac2e5e | a start says its times (`OPENRECORD_STARTUP_TRACE`), the `heap-sites` build, `tools/memory` | nothing said where a start or the memory went | nothing: one atomic load a mark | nothing |
| 98490675, 5e0d25fc | a stop logs when each stage ended; the hundred-recordings test | what a stop waits for was guessed | nothing | nothing |
| e90ecac4 | the stop looks every 1 ms, not 5 ms twice (10 ms on a pipeline of its own) | a finished stage was seen up to 5 ms late, twice in a row | stop: about 5 ms less on average (half a period, twice) | the stopping thread wakes every millisecond for some tens of milliseconds |
| 6fc29398 | the mixer wakes the thread of the taps after each block | a mixed block waited up to 10 ms for that thread's next look; the stop waits for the last block | stop: about 5 ms less on average; blocks reach the encoders sooner all the time | one wake-up a block from the mixer thread (an unpark: no lock, no allocation); the taps thread woke itself as often before |
| 827e6280, be853541 | the encoder probe for streams waits for the window's first picture, 10 s at most | it made a second Direct3D device and opened the driver's encoder while the interface made its own | launch to window: unknown; the probe may only move behind the window, so `answers_ms` and the first recording's start must be read with it | a stream profile edited in the first second is checked against the catalog a little longer |
| 8f0bd7dc | an NVENC encoder keeps one spare output buffer, not two | every caller of `feed` reads right after it (the encode loop, the slate, the tests): a second spare was never used | **measured alone, without a window** (`nvenc-buffers/`): one process holding one 1920×1080 H.264 encoder open, private bytes 138.2 → 135.1 MiB, working set 61.8 → 58.6 MiB; three regions of 3 194 880 bytes become two. Also one NV12 copy texture less of video memory, not measured | `skipped_busy` must stay 0 in the passes. With two B-frames, 300 pictures and one fed twice before a read, every picture comes out on the card (`b_frames_never_run_out_of_output_buffers`). `crates/nvenc` was not touched by the `vram` or `perf` branches when this was written |

Tests: `a_block_reaches_its_tap_without_waiting_for_the_pumps_period`
fails on the old engine (30 s, "block 0 did not reach the tap") and passes
in 0.2 s; the latch has three; the heap-sites allocator three; NVENC's
model of its buffers (`a_still_screen_never_runs_out_of_copies_whatever_the_b_frames`)
and its three live tests pass with one spare. The recordings read back in
`sound_tests.rs` (sound cut at the last picture to the sample, durations,
journal) pass unchanged.

## What a stop is made of

Read in the code, to be checked against the new log lines: the sound of a
recording ends at its last picture; the engine mixes a 10 ms block once
its end is 30 ms old. So a stop waits for 0 to 16.7 ms of picture, 0 to
10 ms of block, 30 ms of the engine's wait, then the periods removed
above, then the muxer's last sync and the file finished in place (about
12 ms, durability, not touched). **About 50 to 55 ms are the sound's own
wait**: the ≤ 50 ms of the optimal target is out of reach without
shortening the engine's 30 ms, which would take from the margin the
devices have, so it was not tried.

## The stop, without a window

A hundred recordings with sound in one process (WARP, Microsoft's
software H.264, simulated devices, the engine's own 30 ms), each stop
timed, each file read back (`headless-stops/`). It is not the NVENC path
of the targets and the owner was at the computer, so it ranks, it does not
give the figure:

| Code | Median | P95 | Lowest to highest |
|---|---|---|---|
| before (5e0d25fc), computer busy | 96.2, 111.9 ms | 180.8, 321.1 | 63.6 to 897.5 |
| before (5e0d25fc), back to back with the next | 84.8, 91.0 ms | 102.0, 136.5 | 60.7 to 167.0 |
| after (the stop changes and the rest) | 81.6, 79.6 ms | 95.8, 90.7 | 56.5 to 102.2 |

Run in the order after, before, after, before. Both runs after are under
both runs before, by 3 to 11 ms at the median, but the two runs of the
same code before differ by 6 ms: it points the right way and proves
nothing. The two changes were not told apart here. All 600 files read
back with their sound up to the last picture. The floor of private bytes
between the second and the last fifth of a run moved by −5.9 to +0.7 MiB:
flat.

**Handles are not flat, before as after.** The lowest count of each
fifth of a run (twenty recordings):

| Run | 1st | 2nd | 3rd | 4th | 5th |
|---|---|---|---|---|---|
| before | 441 | 443 | 445 | 445 | 447 |
| before | 441 | 443 | 445 | 447 | 449 |
| after | 440 | 441 | 442 | 443 | 444 |
| after | 441 | 441 | 443 | 445 | 447 |

One handle for every ten to twenty recordings, steadily. The test allows
four from the second fifth to the last and failed on it in one run before
(+6) and one run after (+6); it is left as strict as it was. This is not
from this work and its source was not looked for: it may be this test's
own stand-ins (WARP, the simulated devices) as well as the recorder. The
`cycles` step of the harness on the real path is what tells.

## Tried and not kept

- Reading the memory after each recording by its middle value: private
  bytes are at 41 MiB after some stops and at 52 to 66 after others
  (probably the device kept for the next output, ADR-0440; not checked).
  The test compares floors instead.
- Timing the stop without a window while the computer was in use: the
  same code gave medians of 96.2 and 111.9 ms. Only the back-to-back runs
  above are read.

## Second round: branch `w-mem-2`, on origin/w-opt 8b1d791e

Still without a window: the owner's programs were open. The branch is
`w-mem` replayed on the combined processor and video-memory work; the two
conflicts were the list of ADRs and the changelog, both sides kept. The
`vram` job's choosing runs found no gain of video memory from 8f0bd7dc:
it is kept for its 3 MiB of RAM alone.

### The handle that rose, and the memory that rose with it

`tools/memory/handles.py` (new) counts the handles of a process by type
from outside. Over the hundred recordings two types rose together, Thread
and Event, one of each every fifteen to twenty recordings, and over four
hundred they kept rising (447 → 459 handles, +5.4 MiB private): a leak,
not a warm-up. The threads behind those handles still run, were started
by Windows' own thread pool and wait idle in it. The same rise without
sound; none with the program running and no recording (`handles/`).

| Cause | Where | Fix | Measured |
|---|---|---|---|
| Media Foundation was shut down whole at the end of each recording and started again for the next; Windows leaves a pool thread's handle and an event behind about once in thirty rounds | `crates/encoding/src/media_foundation/com.rs`, `crates/audio-codecs/src/mf.rs` | it stays started once it was (cc46677c); a test in each crate fails before | handles, lowest of each fifth of 400 recordings: 442, 448, 451, 456, 460 before; 494, 501, 499, 498, 501 after. The 55 more from the start are Media Foundation's own, held all along instead of during each recording; the working set at rest after a first recording is 4 MiB higher, nothing changes while recording |
| The hub of shared audio encoders kept an entry for every stream ever made, and a recording names its streams after itself: seven entries and 18 KiB a recording | `crates/application/src/services/audio_encode_hub.rs` | ended streams are forgotten when one is added; `the_streams_that_ended_are_forgotten` fails before (21 remembered after twenty) | found by call site (`heap-headless/`): 1.61 MiB in 1246 blocks after ninety recordings. Floor of private bytes over 400 recordings: +5.43 MiB before, +0.07 MiB after both fixes |

Both were there before this work. The first is on the path of every
recording with AAC sound, whatever the video encoder; the second on every
recording with sound.

### The stop, stage by stage

The headless test now reads the stop's own log (`headless-stops/`,
`handles/after-400.txt`; WARP, software H.264, seven tracks, medians of
400 stops):

| Stage | Median | P95 |
|---|---|---|
| the picture ends (capture, canvas, encoder flushed) | 2.1 ms | 2.1 |
| the sound reaches the end of the last picture | 52.3 ms | 59.2 |
| the outputs have everything | 57.1 ms | 63.9 |
| the file is finished in place (two writes to disk, one after the other so that a cut leaves a file that reads) | +8.4 ms | +9.9 |
| the whole stop | 64.9 ms | 72.0 |

Without sound the whole stop is 11 ms. The sound's 52 ms are: the end of
the last picture lies 17.7 ms after the key at the median (24.7 at P95),
the engine mixes a block once its end is 30 ms old, and a block is 10 ms.
Nothing in it is a wait that could be told sooner any more. With Media
Foundation kept started the whole stop went from 72 to 65 ms at the median
and from 91 to 72 at P95 (same test, same day; the shutdown was inside
the stop).

What is left is design, and was not done: ending a recording on the last
picture already shown at the key rather than on the one waiting for its
turn (about 17 ms, and the file then ends at the key, not after it); or
the engine's wait, 30 ms with a floor of 20 in its settings (10 ms,
against sound that arrives late from a slow device). Either brings the
headless stop near 50 ms; each changes what a recording holds at its end
or how late a device may be, so each needs its ADR and the owner's ear.

### Memory and launch

What a recording adds to the program's own heap in the headless test is
6.3 MiB, of which 5.1 are the rings of the seven recorded tracks
(0.73 MiB each, two seconds of sound; one track by default in the app).
No site of the program's own reaches 1 MiB besides. The rest of the
private bytes of a recording is the driver's, per device and per encoder
session as measured above: nothing more to take from this side without
the application's window, and nothing was changed on guesses.

The launch cannot be run without a window: nothing was measured, and
827e6280 (the probe after the window) is still unmeasured. Merge it only
once the harness shows a gain.

### The Opus test

`opus_tracks_are_recorded_in_mp4_matroska_and_webm`: thirty runs alone on
the tip with 6fc29398, thirty passes.

## Third round: branch `w-final-2`, on origin/w-final 96d65efa

Without a window, on 2027-01-02. The measure is the headless test of the
second round with `OPENRECORD_STOP_ROUTING=starting`: the routing a new
profile starts with, which is what the decision runs record. It opens
**two taps**, not one: Track 1, and the Master mix a stream would carry,
whose encoder rests while nothing streams (ADR-0358). Each figure is one
recording of 20 s read from outside for 12 s (`tools/memory/thread_cost.py`):
context switches and cycles of each thread, cycles as a share of one core.
The picture is 640×360 at 30 a second on WARP and Microsoft's software
encoder, so only the sound's threads say something about the application.
Raw output in `tap-rings/`.

### The threads of a recording, one track

Median of three runs (`tap-rings/threads-starting-routing.txt`):

| Thread | Wakes /s | % of a core | Wakes for |
|---|---|---|---|
| `openrecord-audio-encode-…-track-1` | 100 | 0.91 | each block of 10 ms; the AAC encoder itself is 0.75 % (`bench_aac`) |
| `openrecord-audio-mixer` | 100 | 0.46 | each block; the resampler that follows a device's clock is most of it (`bench_mix`: 18 µs an input) |
| `openrecord-audio-gate` | 130 | 0.17 | each block, and each picture (30 here): sound is let through up to the picture |
| `openrecord-audio-taps` | 100 | 0.16 | each block (after c2f50a27) |
| `openrecord-fanout`, `openrecord-mux` | 77 each | 0.10, 0.07 | each packet: 30 pictures and 47 of sound |
| `openrecord-audio-control` | 21 | 0.04 | its period of 50 ms |
| `openrecord-audio-encode-…-track-2` | 0 | 0 | rests |
| `openrecord-canvas` (two), `openrecord-encode` | 94, 60 | 0.22, 0.27 | the picture: the `perf` job's |

The sound is 1.7 % of a core here; the decision runs give the whole
application 9.6 % (cycles against a counter timed the same way, but
another session and the real picture: the two are not one measure).
The other threads of the process are the test's: four of `mfh264enc.dll`
(4.2 %), nineteen pool threads (1.5 %, not named: WARP and the software encoder
use the pool),
and the unnamed one that feeds the simulated devices (479 wakes).

- **No thread of ours polls faster than its work comes**, but the control
  thread, which is a period: 21 wakes a second, 0.04 % of a core. The 177
  wakes a second that the `perf` job saw on it are not there with
  simulated devices. Of a device's property changes only that of its
  format is passed on to it. Not explained without a window.
- The six-track routing: each track that is fed costs one more encode
  thread at 100 wakes; tracks 3 to 6, which nothing feeds, take far less
  processor than tracks 1 and 2 (read in 15 ms ticks only: 1 against 14
  ms a second).

### Kept

| Commit | Change | Measured alone |
|---|---|---|
| ad6eb9a6 | a tap keeps its 2 s of room in a ring it writes only while its reader is late (ADR-0484) | working set 78.4 → 77.1 MiB with one track (two taps), 96.3 → 91.5 MiB with six (seven taps): 0.67 MiB a tap. Private bytes unchanged (70.0, 87.0): the room is still asked for. Cycles unchanged. Sixty recordings while every core was kept busy (`loaded-sixty.txt`): 57 blocks at most went to the long ring of a tap, none lost; during a workspace build, 9 at most, none lost |
| a5f81d9c | the taps thread makes a frame with one allocation, not two | that thread: 0.188 and 0.171 % of a core before, 0.147 and 0.137 % after (three runs each, twice); wakes unchanged. Tip against the start of the branch (`tip-against-start.txt`): 0.163 and 0.162 %, then 0.155 and 0.147 %; the other sound threads move by more than that from one run to the next (gate 0.15 to 0.21 %), so 0.01 to 0.04 % of a core is all that can be said |

Together, tip against start, one track: working set 78.4 and 78.1 MiB,
then 77.0 and 76.9 MiB; private bytes 70.0; wakes of our threads 763 a
second before and after; their cycles within the spread of the runs (2.61
to 3.04 % of a core on both sides).

The stop, a hundred quiet recordings each (`stops-start-and-tip.txt`),
start of the branch then tip: 75.2 then 74.2 ms with one track (P95 83.0,
82.7), 68.4 then 67.1 ms with six (P95 75.5, 75.3). The two commits do
not move it. Two things do, and neither is explained:

- the one-track routing stops 7 ms later than the six-track one, at the
  start of the branch as at the tip (the sound's stage: 66 against
  56 ms);
- a wait of 0 to 10 ms before each recording, tried and not kept
  (`stops-each-start-its-own-moment.txt`), takes 4 ms off both (70.3 and
  63.8 ms).

So the headless stop compares two builds run the same way and says
nothing else; the 64.9 ms of the second round was the six-track routing
on another base.

Under load the test was run three times with sixty recordings. During a
workspace build it failed its own check of growth once, at the tip
(private +4.65 MiB between fifths, handles 461 → 495: the first
recordings were still making what is made once; 495 is where quiet runs
stay). With every core kept busy by a loop it passed at the start of the
branch and at the tip (private +0.31 and +0.09 MiB, handles 495 → 496 and
497 → 496).

GPU: nothing here touches a graphics device; no figure of it can move.

### Found, not changed

- **The mix a stream would carry, in a program that only records.** With
  it left out of the plan (a probe, not committed; `resting-mix-*.txt`,
  build before the two rings): private bytes 70.0 → 68.75 MiB, working
  set 78.3 → 73.4 MiB, and 0.06 % of a core less (gate 0.17 → 0.15, taps
  0.157 → 0.140, mixer 0.457 → 0.438). 0.7 MiB of that working set is the
  ring, now given back; the rest is a second AAC encoder and its thread.
  Opening them only when a stream starts changes ADR-0358 and ADR-0090:
  the track's codec record is read when the program starts, and Go Live
  in the middle of a recording must find its sound at once. What the
  first use would cost: a second AAC encoder opens in 1.7 to 2.0 ms once
  the process has opened one (14.7 ms for the first), and gives its
  first packet at its seventh block, as now (timed alone, five
  encoders, not committed). Against the targets: the rings give 1.3 MiB
  of working set and this would give about 4.2 more, of the 5.4 that
  are missing; 1.3 MiB of the 3 of private bytes. It is the one lever
  found that reaches the working-set target, and it is a change of
  design, to be checked with a real stream started during a recording.
- **The ring of each sound source** (device to mixer) is 0.73 MiB for a
  stereo device, all in memory two seconds after the engine starts, at
  rest too (`ring_pair`, 1.47 MiB for two devices). The same two rings
  would keep 0.67 MiB of each out of memory, but the mixer reads it as
  one stream next to the marks that carry the device's clock: a change
  in the code that keeps sound and picture together. Not done.
- **A shorter tap ring**, with the wait of a full track moved to the
  pump's queue, would give 0.55 MiB a tap back to the private bytes too.
  Refused (ADR-0484): with every core kept busy the pump was up to
  730 ms late (57 blocks behind the 16 of the short ring); a ring of
  half a second would have lost sound there.
- **A graphics device made without the driver's own threads**
  (`D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS`), one
  run of the device test of the first round, not committed, `crates/gpu`
  being the `vram` job's: 16 threads → 13, working set with one NVENC
  encoder open 61.6 → 58.0 MiB, private bytes unchanged (137.2 → 137.1),
  wakes unchanged. What it does to the time of a draw is not known.
- **The 18 MiB that grow while the application records are not the
  sound's.** Headless, a recording of seven taps adds 6.3 MiB to our
  heap, 5.1 of it the rings; everything else the sound asks for is under
  1.2 MiB (`heap-headless/`). That test says nothing of what grows with
  the picture: it records a flat colour at 640×360 and 30 a second
  through the software encoder. Not excluded: the queues between
  encoder, fan-out and file at 1080p60 and a real bitrate, the packets
  kept for clips or a delay, the copies of NVENC's output, capture,
  previews, the interface, the driver. The `heap-sites` build has to be
  read with the window open.
- **At launch**, the sound engine holds 3.4 MiB of heap before any
  recording (two devices): the two source rings above, 0.76 MiB of
  parameter, meter and command tables sized for the largest graph, and
  the resamplers. None belongs to a feature that is off. What the
  interface allocates at launch cannot be read without a window.

## Fourth round: branch `w-final-3`, on `w-final-2` f9dfd2bd

Without a window, on 2027-01-02, other builds running on the computer now
and then; the runs of the builds compared alternate. Ten passes each.
Medians (lowest to highest); raw output in `third-branch/`.

### The mix a stream would carry opens with the stream (ADR-0485)

One recording of 20 s with the routing a profile starts with, as in the
third round:

| | Before | The late mix | The late mix and the gate (below) |
|---|---|---|---|
| Working set, MiB | 74.6 (72.2–77.2) | 72.3 (71.9–73.0) | 72.7 (71.4–76.5) |
| Private bytes, MiB | 69.1 (68.5–70.0) | 68.2 (67.5–68.9) | 67.7 (66.4–68.6) |
| Our threads, % of a core | 2.50 (2.14–3.46) | 2.29 (2.05–3.48) | 2.34 (2.03–3.20) |

Pass against pass, the late mix is 2.3 MiB of working set less (nine of ten
passes; −5.1 to +0.2) and 0.95 MiB of private bytes less (nine of ten). The
probe of the third round said 4.2 and 1.3 before the two rings, which had
already given 0.7 back; the rest of the difference is not explained. The
processor does not tell them apart.

A stream started 0.7 s into a recording, with the app's engine, its AAC
encoder and a receiver in the process: the first sound is 0.14 s before the
first picture, every packet follows the one before, and the sound is 0.01
sample from the recording's own, compared by the phase of a tone (known to
a third of its cycle, 36 samples).

### The gate is woken by a picture only while sound waits for it

Same runs: the gate's thread wakes 100 times a second instead of 130 (the
picture is at 30 a second here; 60 fewer are expected at 60) and takes 0.129
instead of 0.153 % of a core. Nothing else moves.

### A device without the driver's own threads

`OPENRECORD_GPU_NO_DRIVER_THREADS=1`, GeForce RTX 3090 Ti, ten passes each
way:

| | With | Without |
|---|---|---|
| Two previews presented at 60 a second: processor, % of a core | 2.39 (2.21–3.43) | 1.73 (1.68–2.88) |
| the same: working set, private bytes, MiB | 62.0, 93.8 | 58.3, 88.9 |
| the same: switches a second, threads | 426, 32 | 263, 16 |
| the same: one draw and present of the PC preview, median, P95, µs | 58, 194 | 175, 296 |
| NVENC recording 1080p60: processor, % of a core | 4.21 (4.09–4.72) | 4.33 (4.19–9.40) |
| the same: working set, private bytes, MiB | 152.6, 245.5 | 146.0, 238.8 |
| the same: feed to packet, mean, P95, ms | 6.79, 10.66 | 6.72, 10.17 |

The driver's work moves to the thread that draws: three times as long a
draw, 1 % of the time of a picture, and less processor in all for the
previews. The slowest draw of one pass was 16 ms, against 3 ms at most with
the threads. It stays off until the application was measured with it: the
previews and the recording share one context, and no AMD or Intel card was
tried. GPU engines were not read.

### To be measured with the window

The window at rest (ADR-0486) and the driver loaded beside the start
(ADR-0487): nothing of them can be read without one.

### What grows while recording: candidates, from the code

Read, not measured; the `heap-sites` build has to confirm each. 12 Mb/s, a
keyframe every 2 s:

1. The packets of one fragment, kept until it is written (2 s: 2.9 MiB),
   in buffers of 1 MiB (`Arenas` in `crates/nvenc/src/encoder.rs`): 4 to 5
   MiB in use. Buffers of 256 KiB would pin about 1 MiB less.
2. Fragments of one second: about 1.5 MiB less, and half as much lost in a
   cut; but every other fragment would not start at a keyframe, and there
   would be twice as many writes to disk.
3. The tap and the AAC encoder of the recorded track, about 2 MiB by the
   difference above for one of them: needed.
4. The output buffers of NVENC, two of 3.0 MiB: the least for its calls.

Together 1 and 2 are 2.5 of the 18 MiB. The rest is not named.

## Not verified

- Every figure against the targets and against OBS: ten passes of
  `launch` and `solo`, base d7de76ab against the last commit.
- Each kept change alone (six passes of the build before and after it).
- The hundred cycles and the ten-minute growth run (`cycles`, `soak
  --soak-seconds 600`); the two-hour run is the same command without the
  option.
- The trace of a start and the lists of the heap: tools tested on their
  own, never run on the application in a calm session.
- Cold launch: one pass a restart (`-Steps cold` of the campaign).
- GPU 3D, copy, encode and shared GPU memory beside each change: the
  harness reads them in every pass; none was made.
- Linux and macOS: nothing platform-specific changed outside
  `cfg(windows)` blocks, but no build was made there.
- Tests of `openrecord-desktop` that fail now and then while the computer
  is in use. In five full parallel runs with the audio change,
  `opus_tracks_are_recorded_in_mp4_matroska_and_webm` failed once (tone
  too weak in the WebM track) and
  `an_error_is_sent_once_with_the_log_and_only_while_allowed` once (a
  wait of the reports, which this work does not touch); three full runs
  of the commit before it passed. Then the sound tests alone, eight runs
  with the change and eight without:
  `a_recording_its_encoder_does_not_keep_up_with_is_told_and_keeps_its_sound`
  failed once on each side, the Opus one on neither. So the sound tests
  do fail under load without the change, at the same rate in what was
  run; the Opus failure was seen once, with the change only, and sixteen
  runs did not bring it back. It is to be run again on a calm computer
  before the audio change is merged.
