# Audio with 1, 2, 6, 8 and 16 tracks: latency per path, CPU, memory and encoding

TASK 6.1v. Measured on 2026-12-22 by two benchmarks that print their
tables in Markdown and write them to Cargo's temporary directory for
test targets. Round 1's measurements of the same track counts (engine
without effect chains, encoders one after another on one thread) are in
[`../benchmarks.md`](../benchmarks.md#audio-with-1-2-6-8-and-16-tracks-engine-taps-encoders-latency);
they are not repeated here.

No real audio device, no hardware encoder and no other application took
part. These figures compare nothing with any other software.

## Machine and conditions

- AMD Ryzen 7 7800X3D (8 cores, 16 threads), Windows 11 Pro 10.0.26300,
  rustc 1.100.1, release builds.
- **The machine was not idle.** Other builds and tests shared it. Windows
  reported a CPU load of 80 % with 6 compiler processes before the
  runs, 41 % between them and 66 % after them. An earlier run under 91
  to 99 % load gave the same planned figures, landed every click at the
  same place, and had longer tails (threaded p95 up to 69 ms, up to 910
  late blocks in a run). Read times, CPU shares and tails as upper
  figures for this machine.
- Simulated devices only: the engine's fake device backend, fed in real
  time by a feeder thread for the threaded runs. The mixer thread ran at
  normal priority, not in MMCSS "Pro Audio" (`NoRealtimeThreads`).
- Built from `7449b77` on `v1/waves` in a checkout shared with other
  lanes, so their uncommitted edits were in the build.

## How to rerun

From the repository root, each alone on its test thread:

```text
cargo test --release -p openrecord-audio --test bench_track_paths -- --ignored --nocapture --test-threads=1
cargo test --release -p openrecord-audio-codecs --test bench_track_encoding -- --ignored --nocapture --test-threads=1
```

The first takes about six minutes (5 track counts × 3 runs × 17 s of
threaded engine, plus the manual runs), the second about ten seconds.
Each prints the path of the Markdown file it wrote. Without
`--ignored`, the same files run small checks that every test run keeps:
`every_path_lands_where_its_chains_put_it`,
`the_threaded_engine_delivers_every_path` and
`every_codec_encodes_on_its_own_thread`.

## The mix

Five sources on simulated devices: two 48 kHz loopbacks; two 44.1 kHz
microphones drifting by +60 and −40 ppm with ±0.5 ms of timestamp
jitter; a 48 kHz loopback that clicks every 253.7 ms on its right
channel. Drift correction on. A Master bus and a Monitor bus fed by
every source; track 1 records the Master bus; tracks 2 to N are each fed
by every source. Effect chains with a latency, as a streamer would set
them: the noise suppressor on the first microphone (512 samples), a
limiter with 5 ms of lookahead on the Master bus (240 samples), a
compressor and a limiter with 1 ms of lookahead on every odd track from
3 (48 samples). Meters on every node; a tap on the Monitor bus and on
every track, drained after every block.

The clicks travel four kinds of path: to the Monitor bus, to track 1
through the Master bus, to a dry track, and to a limited track.

## Latency per path

The chain latencies are the engine's own (`set_effect_chain` returns
them). From them:

- `plan_latency_compensation` (ADR-0156) gives each node's latency once
  every path into it is aligned, and `LatencyPlan::align` the latency
  the recorded tracks share. **The engine does not run these delays
  yet**: the "planned" columns are computed, not measured.
- `monitor_path_latencies` (ADR-0113) gives the worst delay from a sound
  to the Monitor bus, output buffer excluded, with 10 ms device periods
  and the default 30 ms engine latency.
- "Measured place" is where each click lands in its tap block against
  its true capture time: the chain latency on its route, what the engine
  adds today.
- "Manual latency" is from a click's capture time to the media-clock
  time its block reached the tap, with the manual driver (the clock
  stands still while a block renders): the engine's scheduling alone.
- "Threaded latency" is from a click's capture time to the moment a
  reader blocked on the tap channels received its frame, with the
  threaded engine on the system clock: device packet delivery, the
  configured 30 ms, the block, the mixer's wake-ups and the tap
  thread's 5 ms period. 15 s per run after 2 s of warm-up.

Clicks are pooled over three runs.

### Planned latency (computed, not run by the engine yet)

| tracks | chain latency: mic, Master, limited track (samples) | recorded tracks aligned to | connection delays, samples | padding of the tracks, samples | delay lines (stereo f32) | Monitor worst: clicks, mic |
|---|---|---|---|---|---|---|
| 1 | 512, 240, - | 752 (15.67 ms) | 4096 | 0 | 32768 bytes | 40.00 ms, 50.67 ms |
| 2 | 512, 240, - | 752 (15.67 ms) | 6144 | 240 | 51072 bytes | 40.00 ms, 50.67 ms |
| 6 | 512, 240, 48 | 752 (15.67 ms) | 14336 | 1104 | 123520 bytes | 40.00 ms, 50.67 ms |
| 8 | 512, 240, 48 | 752 (15.67 ms) | 18432 | 1536 | 159744 bytes | 40.00 ms, 50.67 ms |
| 16 | 512, 240, 48 | 752 (15.67 ms) | 34816 | 3264 | 304640 bytes | 40.00 ms, 50.67 ms |

### Clicks on every path

| tracks | path | chains on the route, samples | measured place of the clicks, samples | planned once compensated, samples | planned padding to the recorded tracks | clicks (manual) | manual latency min / median / max ms | clicks (threaded) | threaded latency min / median / p95 / max ms |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 30.85 / 38.83 / 44.47 / 51.51 |
| 1 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.61 / 43.84 / 49.54 / 63.21 |
| 2 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.26 / 39.33 / 49.50 / 65.77 |
| 2 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.11 / 44.22 / 53.92 / 68.42 |
| 2 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.27 / 39.33 / 49.53 / 65.90 |
| 6 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 173 | 31.23 / 38.32 / 52.89 / 68.02 |
| 6 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 173 | 36.23 / 44.13 / 57.24 / 80.33 |
| 6 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 4356 | 30.08 / 35.08 / 40.00 | 519 | 31.24 / 38.32 / 56.15 / 68.03 |
| 6 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 2904 | 31.08 / 36.08 / 41.00 | 346 | 32.24 / 39.76 / 56.15 / 68.03 |
| 8 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.24 / 38.39 / 43.84 / 45.49 |
| 8 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.26 / 43.67 / 48.25 / 50.15 |
| 8 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 5808 | 30.08 / 35.08 / 40.00 | 708 | 31.25 / 38.40 / 43.97 / 45.50 |
| 8 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 4356 | 31.08 / 36.08 / 41.00 | 531 | 32.87 / 39.44 / 45.02 / 50.15 |
| 16 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.00 / 37.62 / 43.75 / 45.63 |
| 16 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.40 / 43.04 / 48.45 / 50.57 |
| 16 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 11616 | 30.08 / 35.08 / 40.00 | 1416 | 31.00 / 37.63 / 43.89 / 45.65 |
| 16 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 10164 | 31.08 / 36.08 / 41.00 | 1239 | 32.20 / 38.94 / 44.68 / 46.07 |

What this shows:

- **Every click landed exactly where the chains on its route put it**:
  0, 48 or 240 samples late, in every run, whatever the track count.
  The engine adds today the chain latency of the route a sound takes,
  and nothing per track.
- **The manual figures match the Monitor planner.** A click waits the
  configured 30 ms plus the rest of its 10 ms block: 30.08 to 40.00 ms,
  the planner's 40 ms worst case for a source with no chain, plus the
  chains on the route (35.08 to 45.00 ms through the Master limiter).
- **The threaded engine adds about 2.5 to 4.3 ms at the median** (37.6
  to 39.3 ms on the Monitor bus and dry tracks, against 35.08) and its
  tail follows the load: p95 43.8 to 57.2 ms, worst 45.5 to 80.3 ms
  across paths. The extra is device packet delivery, the tap thread's
  5 ms period and the mixer's wake-ups; the tails come with the late
  blocks of the cost table below. The Monitor bus is heard through its
  output device, not through a tap, so its threaded rows include the
  tap thread's period, which the monitor does not wait for, and leave
  out its output buffer, which it does (neither measured here). The
  track count does not move the median.
- **Once compensated, the recorded tracks share 752 samples (15.67 ms)**:
  the noise-suppressed microphone (512) through the Master limiter
  (240). Dry tracks are padded by 240 samples, limited tracks by 192.
  The compensation delays grow by 2,048 samples per track (four inputs
  each wait 512 samples for the microphone), about 18 KB of stereo
  delay line per track with the padding: 304,640 bytes at 16 tracks.
- 4 clicks of 177 were lost in the threaded runs with 6 tracks, during
  the runs that had 73 to 134 late blocks; none with the manual driver.

## CPU and memory of the engine

`run_block` is the mixer thread's work, timed alone; "with `pump_taps`"
adds the tap thread's copy into frames. A counting allocator checks
that `run_block` allocates nothing and reads the live Rust heap after
warm-up. The threaded columns are the whole test process: its CPU time
over the 15 s window as a share of one core, less the feeder thread
measured alone (1.56 % of one core), and its private bytes. Ranges are
over three runs; 12,000 blocks per manual run.

| tracks | taps | `run_block` median µs | `run_block` p95 µs | with `pump_taps` median µs | mean, % of real time | allocations in `run_block` | preallocated bytes | graph bytes | live heap after warm-up | heap growth | threaded: process CPU, % of one core | threaded: net of the feeder | threaded: private bytes | late blocks | tap overflows |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 2 | 220.1 to 223.4 | 269.0 to 271.8 | 222.7 to 226.0 | 2.13 to 2.20 % | 0 | 805376 | 62708 | 8287661 to 8706357 | 3968 | 3.33 to 4.06 | 1.77 to 2.50 | 10383360 to 10514432 | 8 of 1700 (worst 31315 µs); 1 of 1700 (worst 11292 µs); 21 of 1700 (worst 18694 µs) | 0 |
| 2 | 3 | 232.8 to 255.0 | 294.2 to 357.3 | 236.3 to 258.5 | 2.63 to 3.76 % | 0 | 805376 | 70708 | 9167291 to 9603011 | 3968 | 3.34 to 4.69 | 1.77 to 3.13 | 11513856 to 11952128 | 34 of 1700 (worst 30582 µs); 60 of 1700 (worst 31243 µs); 100 of 1700 (worst 33314 µs) | 0 |
| 6 | 7 | 292.7 to 313.9 | 351.7 to 413.5 | 300.6 to 322.1 | 2.91 to 3.82 % | 0 | 805376 | 102708 | 12536867 to 13040883 | 3968 | 3.86 to 5.53 | 2.29 to 3.96 | 15237120 to 15249408 | 134 of 1699 (worst 24305 µs); 73 of 1700 (worst 30800 µs); 0 of 1700 (worst 623 µs) | 0 |
| 8 | 9 | 326.9 to 331.8 | 377.8 to 379.8 | 338.2 to 342.1 | 3.20 to 3.28 % | 0 | 805376 | 118708 | 14447999 to 14986063 | 3968 | 4.06 to 5.94 | 2.50 to 4.38 | 17457152 to 17481728 | 0 of 1700 (worst 1513 µs); 0 of 1700 (worst 1439 µs); 0 of 1700 (worst 7419 µs) | 0 |
| 16 | 17 | 444.2 to 460.0 | 532.3 to 542.6 | 462.3 to 478.3 | 4.46 to 4.50 % | 0 | 805376 | 182708 | 21326191 to 22000847 | 3968 | 5.31 to 6.15 | 3.75 to 4.59 | 25239552 to 26017792 | 0 of 1700 (worst 973 µs); 0 of 1700 (worst 610 µs); 0 of 1700 (worst 1434 µs) | 0 |

What this shows:

- **No allocation in `run_block`** in any run. The heap grows by 3,968
  bytes over a run whatever the track count: the simulated clicking
  device's record of its clicks, not the engine.
- **CPU.** With one track the mixer takes about 220 µs per 10 ms block
  (2.2 % of real time), against about 94 µs in round 1's mix without
  effect chains; the difference is the noise suppressor and the Master
  limiter, not measured apart. Each added track then costs about 15 µs
  per block in this mix, where every other track runs a compressor and
  a limiter (from 8 to 16 tracks, four dry and four limited tracks add
  about 120 µs; round 1 measured about 2.5 µs per dry track). At 16
  tracks: about 450 µs, 4.5 % of real time on the mixer thread. The
  tap copy adds about 1 to 1.3 µs per tap. The threaded engine's process CPU,
  net of the feeder, rose from 1.8 to 2.5 % of one core with one track
  to 3.8 to 4.6 % with sixteen, in line with the manual mean.
- **Memory per track.** The live Rust heap grows by about 0.87 MB per
  tapped track (8.29 MB with one track, 21.33 MB with sixteen, lowest
  runs), nearly all of it the tap's ring (200 blocks of stereo `f32`,
  768,000 bytes); the compiled graph by 8,000 bytes per track; the
  threaded process's private bytes by about 0.99 MB per track (10.38 MB
  to 25.24 MB). The engine preallocates 805,376 bytes whatever the track
  count.
- **Scheduling.** Late blocks (rendered after their deadline, caught up
  back to back) came in bursts of up to 134 per 17 s run, worst 33 ms
  late, and none in the 8- and 16-track runs. No tap overflowed.

## Encoding overhead and memory per track

The software encoders that exist: 16-bit PCM, 16-bit FLAC and the Media
Foundation AAC-LC encoder (a software transform) at 160 kbit/s.
**There is no Opus encoder in the tree** (ADR-0022 defers it), so Opus
is not measured.

One thread per track, as a recording runs them. Each thread opens its
encoder, feeds it 100 warm-up blocks, then, once every thread is ready,
30 s of stereo (a tone of its own plus low noise) in 480-frame blocks as
fast as it can. CPU per track is the process's CPU time over that window
(Media Foundation's own threads included) divided by the audio encoded,
as a share of one core in real time. Memory per track is read after
warm-up with every packet dropped: private bytes (what Media Foundation
allocates for itself, but also the encoder thread's committed stack and
bookkeeping: the PCM rows show that floor) and the live Rust heap (less
the benchmark's own packet vector). Ranges are over three runs.

| codec | tracks | process CPU, % of one core per track | all tracks, % of one core | per block per track: median µs | p95 µs | max µs | wall time for 30 s of audio, s | private bytes per track | Rust heap per track | output bytes/s per track |
|---|---|---|---|---|---|---|---|---|---|---|
| PCM 16-bit | 1 | 0.052 % | 0.05 % | 3.4 to 6.0 | 6.4 to 6.7 | 29 to 156 | 0.01 to 0.02 | 45056 | 10312 | 192102 |
| PCM 16-bit | 2 | 0.026 to 0.052 % | 0.05 to 0.10 % | 5.9 to 6.0 | 6.6 to 6.7 | 22 to 447 | 0.02 | 45056 | 10312 | 192102 |
| PCM 16-bit | 6 | 0.043 to 0.069 % | 0.26 to 0.42 % | 6.0 to 6.4 | 6.8 to 7.0 | 124 to 890 | 0.02 | 44373 to 45056 | 10312 | 192102 |
| PCM 16-bit | 8 | 0.046 % | 0.36 % | 6.5 to 6.6 | 6.9 to 7.0 | 190 to 2127 | 0.02 | 45056 to 56832 | 10312 | 192102 |
| PCM 16-bit | 16 | 0.049 to 0.075 % | 0.78 to 1.20 % | 6.5 to 6.6 | 6.9 to 7.1 | 16125 to 19356 | 0.04 to 0.05 | 45056 to 49664 | 10312 | 192102 |
| FLAC 16-bit | 1 | 0.781 % | 0.78 % | 5.4 to 5.5 | 663.0 to 673.9 | 866 to 1704 | 0.24 to 0.25 | 45056 to 176128 | 131800 | 126037 |
| FLAC 16-bit | 2 | 0.729 to 0.833 % | 1.46 to 1.67 % | 5.4 to 5.5 | 664.1 to 687.2 | 884 to 990 | 0.24 to 0.25 | 45056 to 442368 | 131800 | 126037 to 127462 |
| FLAC 16-bit | 6 | 0.842 to 0.877 % | 5.05 to 5.26 % | 5.6 to 5.7 | 728.2 to 759.0 | 968 to 1781 | 0.26 to 0.27 | 90795 to 248491 | 131800 | 126037 to 130598 |
| FLAC 16-bit | 8 | 0.866 to 0.911 % | 6.93 to 7.29 % | 5.7 | 759.7 to 765.1 | 1690 to 6496 | 0.28 to 0.29 | 102912 to 182272 | 131800 | 126037 to 130993 |
| FLAC 16-bit | 16 | 0.934 to 0.967 % | 14.95 to 15.47 % | 5.8 to 5.9 | 781.6 to 785.4 | 16821 to 20443 | 0.39 to 0.43 | 129536 to 179456 | 131800 | 126037 to 132123 |
| AAC-LC 160 kbit/s (Media Foundation) | 1 | 0.833 to 0.885 % | 0.83 to 0.89 % | 7.4 to 8.1 | 200.6 to 221.5 | 295 to 311 | 0.26 to 0.28 | 8888320 to 9498624 | 2586 to 2670 | 20012 |
| AAC-LC 160 kbit/s (Media Foundation) | 2 | 0.859 to 0.885 % | 1.72 to 1.77 % | 7.7 to 8.1 | 203.9 to 209.9 | 391 to 528 | 0.26 to 0.27 | 9140224 to 9572352 | 2586 | 20011 to 20012 |
| AAC-LC 160 kbit/s (Media Foundation) | 6 | 0.938 to 0.964 % | 5.62 to 5.78 % | 8.0 to 8.3 | 213.3 to 224.2 | 1003 to 2567 | 0.28 to 0.30 | 9411243 to 9889792 | 2586 | 20010 to 20012 |
| AAC-LC 160 kbit/s (Media Foundation) | 8 | 0.898 to 0.977 % | 7.19 to 7.81 % | 8.2 to 8.3 | 232.6 to 235.5 | 5740 to 14742 | 0.33 | 9448448 to 9861120 | 2586 | 20010 to 20012 |
| AAC-LC 160 kbit/s (Media Foundation) | 16 | 0.944 to 0.990 % | 15.10 to 15.83 % | 8.1 to 8.2 | 218.3 to 226.5 | 18289 to 21562 | 0.44 to 0.45 | 9405184 to 9874176 | 2586 | 20009 to 20012 |

What this shows:

- **CPU per track**: about 0.05 % of one core for PCM, 0.73 to 0.97 % for
  FLAC and 0.83 to 0.99 % for AAC, nearly flat from 1 to 16 tracks; 16
  AAC tracks take 15.1 to 15.8 % of one core in all. This is higher than
  round 1's 0.64 to 0.74 % per AAC track, measured as the time of the
  calls on one thread rather than the process's CPU time with one
  thread per track on a loaded machine.
- **Memory per track**: each open Media Foundation AAC encoder adds about
  8.9 to 9.9 MB of private bytes, nearly all of it Media Foundation's
  own (its Rust side holds 2,586 bytes). That is about 150 MB for 16
  AAC tracks, against about 0.7 MB for 16 PCM and 2.1 MB of Rust heap
  for 16 FLAC encoders. The PCM rows show the floor of a thread and its
  encoder, about 45 KB of private bytes. FLAC's private bytes swing with
  what the allocator reuses between runs; its 131,800 bytes of Rust heap
  are the steadier figure.
- **Time per block**: FLAC codes a 4096-sample frame at once, so its p95
  block takes 0.66 to 0.79 ms and the others almost nothing; AAC codes a
  1024-sample frame about every other block (p95 0.20 to 0.24 ms). The
  maxima of 16 to 22 ms with 16 threads are preemptions on a machine
  whose cores the other builds were using, not encoder work.
- Output rates match the settings: 192,000 bytes/s for PCM, about
  126,000 to 132,000 for FLAC, 20,009 to 20,012 for AAC at 160 kbit/s.

## Latency budget of a recorded track

Measured separately, not end to end: from a sound's capture to its
first encoded packet, a recorded track waits the engine's path (above:
30 to 40 ms plus the chains on its route with the manual driver, about
3 to 4 ms more at the median on the threaded engine), then its encoder's
buffering, measured in round 1 as the input taken before the first
packet: 30 ms for PCM, 70 ms for AAC and 90 ms for FLAC. Once the
compensation delays run, every recorded track of this mix will also
carry the common 15.67 ms. None of this moves audio against video: blocks
and packets keep their capture timestamps (ADR-0020).

## Not measured

- Real devices (no microphone or speaker stream was opened), the mixer
  thread in MMCSS "Pro Audio", and an idle machine.
- Opus: no encoder exists in the tree. Hardware encoders. Linux and
  macOS (the process figures read "n/a" there).
- The compensation delays running in the engine: the planned columns are
  computed by the planner from the engine's chain latencies.
- The program pipeline encoding the tracks of a recording or a stream
  end to end, and the encoders under the load of a running capture.
