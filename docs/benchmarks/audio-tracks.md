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
- **The machine was not idle.** Other builds and tests shared it. For
  the runs below Windows reported a CPU load of 97 % with 12 compiler
  processes before the encoder benchmark, 43 % with 7 between the two
  and 90 % with 5 after the engine benchmark. Two earlier runs of the
  engine benchmark (one at 91 to 99 % load, one at 41 to 66 %) gave the
  same planned figures and landed every click at the same place; their
  times differed with the load (see "CPU and memory of the engine").
  Read times, CPU shares and tails as upper figures for this machine.
  Windows counts process CPU time in 15.6 ms ticks; every CPU share
  below spans at least ten of them.
- Simulated devices only: the engine's fake device backend, fed in real
  time by a feeder thread for the threaded runs. The mixer thread ran at
  normal priority, not in MMCSS "Pro Audio" (`NoRealtimeThreads`).
- Built from `46050ab` on `v1/waves` in a checkout shared with other
  lanes, so their uncommitted edits were in the build.

- **Since these runs the engine compensates the latency** (ADR-0200): the
  "planned" columns below are now what it does, and
  `every_path_lands_where_its_chains_put_it` checks on every test run that
  each click lands there. The CPU and memory figures were not measured
  again, so they leave the delay lines out.

## How to rerun

From the repository root, each alone on its test thread:

```text
cargo test --release -p openrecord-audio --test bench_track_paths -- --ignored --nocapture --test-threads=1
cargo test --release -p openrecord-audio-codecs --test bench_track_encoding -- --ignored --nocapture --test-threads=1
```

The first takes about six minutes (5 track counts × 3 runs × 17 s of
threaded engine, plus the manual runs), the second about two and a half
minutes (300 s of audio per track and run).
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
| 1 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 171 | 31.46 / 38.94 / 94.60 / 138.82 |
| 1 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 171 | 36.44 / 44.85 / 94.61 / 138.82 |
| 2 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.82 / 38.41 / 43.87 / 44.80 |
| 2 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.59 / 43.65 / 48.92 / 57.71 |
| 2 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.83 / 38.41 / 43.87 / 44.80 |
| 6 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.14 / 39.08 / 61.77 / 101.88 |
| 6 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.54 / 43.98 / 62.96 / 101.89 |
| 6 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 4356 | 30.08 / 35.08 / 40.00 | 531 | 31.14 / 39.08 / 62.69 / 101.89 |
| 6 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 2904 | 31.08 / 36.08 / 41.00 | 354 | 32.65 / 40.14 / 62.97 / 101.90 |
| 8 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 31.00 / 38.20 / 43.19 / 45.21 |
| 8 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.05 / 43.04 / 48.45 / 50.53 |
| 8 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 5808 | 30.08 / 35.08 / 40.00 | 708 | 31.00 / 38.21 / 43.29 / 45.22 |
| 8 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 4356 | 31.08 / 36.08 / 41.00 | 531 | 32.46 / 39.38 / 45.04 / 46.12 |
| 16 | Monitor bus | 0 | -0.0 to 0.0 | 512 | not aligned | 1452 | 30.08 / 35.08 / 40.00 | 177 | 30.92 / 38.97 / 49.45 / 72.29 |
| 16 | track 1 (Master bus, limiter 5 ms) | 240 | 240.0 to 240.0 | 752 | 0 | 1452 | 35.08 / 40.08 / 45.00 | 177 | 36.22 / 44.34 / 51.12 / 72.30 |
| 16 | dry track | 0 | -0.0 to 0.0 | 512 | 240 | 11616 | 30.08 / 35.08 / 40.00 | 1416 | 30.93 / 38.99 / 49.76 / 72.74 |
| 16 | track with compressor + limiter 1 ms | 48 | 48.0 to 48.0 | 560 | 192 | 10164 | 31.08 / 36.08 / 41.00 | 1239 | 32.70 / 40.07 / 49.76 / 72.74 |

What this shows:

- **Every click landed exactly where the chains on its route put it**:
  0, 48 or 240 samples late, in every run, whatever the track count.
  The engine adds today the chain latency of the route a sound takes,
  and nothing per track.
- **The manual figures match the Monitor planner.** A click waits the
  configured 30 ms plus the rest of its 10 ms block: 30.08 to 40.00 ms,
  the planner's 40 ms worst case for a source with no chain, plus the
  chains on the route (35.08 to 45.00 ms through the Master limiter).
- **The threaded engine adds about 3.1 to 4.0 ms at the median** (38.2
  to 39.1 ms on the Monitor bus and dry tracks, against 35.08) and its
  tail follows the load: p95 43.2 to 94.6 ms, worst 44.8 to 138.8 ms
  across paths, the longest in the one-track runs, which had up to 385
  late blocks. The extra is device packet delivery, the tap thread's
  5 ms period and the mixer's wake-ups. The Monitor bus is heard through
  its output device, not through a tap, so its threaded rows include
  the tap thread's period, which the monitor does not wait for, and
  leave out its output buffer, which it does (neither measured here).
  The track count does not move the median.
- **Once compensated, the recorded tracks share 752 samples (15.67 ms)**:
  the noise-suppressed microphone (512) through the Master limiter
  (240). Dry tracks are padded by 240 samples, limited tracks by 192.
  The compensation delays grow by 2,048 samples per track (four inputs
  each wait 512 samples for the microphone), about 18 KB of stereo
  delay line per track with the padding: 304,640 bytes at 16 tracks.
- In the threaded runs with one track, 171 of 177 clicks were found on
  both taps; the 6 others were missing on every tap alike, so they were
  lost before the mix. The cause is not established (per-run counts are
  not printed). Every other row found all of them, and the manual
  driver found every click in every run.

## CPU and memory of the engine

`run_block` is the mixer thread's work, timed alone; "with `pump_taps`"
adds the tap thread's copy into frames. A counting allocator checks
that `run_block` allocates nothing and reads the Rust heap the engine,
its taps and its simulated devices hold after warm-up, against a
baseline taken before the engine is built (the benchmark's own records
are allocated before it). The threaded columns are the whole test
process: its CPU time over the 15 s window as a share of one core, less
the feeder thread measured alone (0.78 % of one core in this run, 1.41
to 1.56 % in earlier ones), and its private bytes. Ranges are over three
runs; 12,000 blocks per manual run.

| tracks | taps | `run_block` median µs | `run_block` p95 µs | with `pump_taps` median µs | mean, % of real time | allocations in `run_block` | preallocated bytes | graph bytes | engine heap after warm-up | heap growth | threaded: process CPU, % of one core | threaded: net of the feeder | threaded: private bytes | late blocks | tap overflows |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 2 | 239.0 to 242.4 | 392.6 to 567.3 | 241.8 to 245.2 | 3.46 to 5.17 % | 0 | 805376 | 62708 | 8060250 | 3968 | 2.71 to 4.17 | 1.93 to 3.39 | 10260480 to 10559488 | 385 of 1701 (worst 77234 µs); 25 of 1700 (worst 32015 µs); 5 of 1700 (worst 15353 µs) | 0 |
| 2 | 3 | 205.6 to 230.5 | 286.5 to 297.1 | 209.0 to 234.2 | 2.14 to 2.29 % | 0 | 805376 | 70708 | 8853588 | 3968 | 3.13 to 4.79 | 2.35 to 4.01 | 11497472 to 12283904 | 2 of 1700 (worst 16599 µs); 0 of 1700 (worst 4126 µs); 0 of 1700 (worst 3107 µs) | 0 |
| 6 | 7 | 200.1 to 283.8 | 333.8 to 375.2 | 206.0 to 291.8 | 2.38 to 3.00 % | 0 | 805376 | 102708 | 12057536 | 3968 | 4.58 to 5.11 | 3.80 to 4.32 | 15630336 to 15691776 | 1 of 1700 (worst 11768 µs); 244 of 1700 (worst 55560 µs); 3 of 1700 (worst 28425 µs) | 0 |
| 8 | 9 | 214.6 to 219.3 | 347.0 to 370.8 | 221.3 to 226.1 | 2.41 to 2.58 % | 0 | 805376 | 118708 | 13659764 | 3968 | 4.90 to 5.21 | 4.12 to 4.43 | 17297408 to 17371136 | 0 of 1700 (worst 4853 µs); 0 of 1700 (worst 996 µs); 0 of 1700 (worst 1503 µs) | 0 |
| 16 | 17 | 455.7 to 482.2 | 529.9 to 623.5 | 473.7 to 501.5 | 4.53 to 5.56 % | 0 | 805376 | 182708 | 20068044 | 3968 | 6.46 to 8.04 | 5.68 to 7.25 | 24834048 to 24969216 | 0 of 1700 (worst 7665 µs); 2 of 1700 (worst 11756 µs); 23 of 1700 (worst 107437 µs) | 0 |

What this shows:

- **No allocation in `run_block`** in any run. The heap grows by 3,968
  bytes over a run whatever the track count: the simulated clicking
  device's record of its clicks, not the engine.
- **Times in this run follow the load, not the track count** (the
  8-track runs were faster than the 1-track runs). The previous run, on
  the same engine code at `7449b77` under 41 to 66 % load, was steadier:

  | tracks | `run_block` median µs | `run_block` p95 µs | mean, % of real time | threaded: net of the feeder, % of one core |
  |---|---|---|---|---|
  | 1 | 220.1 to 223.4 | 269.0 to 271.8 | 2.13 to 2.20 % | 1.77 to 2.50 |
  | 2 | 232.8 to 255.0 | 294.2 to 357.3 | 2.63 to 3.76 % | 1.77 to 3.13 |
  | 6 | 292.7 to 313.9 | 351.7 to 413.5 | 2.91 to 3.82 % | 2.29 to 3.96 |
  | 8 | 326.9 to 331.8 | 377.8 to 379.8 | 3.20 to 3.28 % | 2.50 to 4.38 |
  | 16 | 444.2 to 460.0 | 532.3 to 542.6 | 4.46 to 4.50 % | 3.75 to 4.59 |

- **CPU.** With one track the mixer takes about 220 µs per 10 ms block
  (2.2 % of real time), against about 94 µs in round 1's mix. This mix
  adds a noise suppressor on a microphone, a limiter on the Master bus
  and a Monitor bus fed by every source; their shares were not measured
  apart. Each added track then costs about 15 µs per block in this mix,
  where every other track runs a compressor and a limiter (from 8 to 16
  tracks, four dry and four limited tracks add about 120 µs; round 1
  measured about 2.5 µs per dry track). At 16 tracks: about 450 µs, 4.5 %
  of real time on the mixer thread. The tap copy adds about 1 µs per
  tap. The threaded engine's process CPU, net of the feeder, rose with
  the track count to 3.8 to 7.3 % of one core at sixteen across both
  runs, in line with the manual mean.
- **Memory per track.** The engine's Rust heap grows by about 0.80 MB
  per tapped track (8,060,250 bytes with one track, 20,068,044 with
  sixteen, the same in every run), nearly all of it the tap's ring (200
  blocks of stereo `f32`, 768,000 bytes); the compiled graph by 8,000
  bytes per track; the threaded process's private bytes by about
  0.97 MB per track (10.26 MB to 24.83 MB). The engine preallocates
  805,376 bytes whatever the track count.
- **Scheduling.** Late blocks (rendered after their deadline, caught up
  back to back) came in bursts of up to 385 per 17 s run, worst 107 ms
  late; several runs had none. No tap overflowed.

## Encoding overhead and memory per track

The software encoders that existed when this ran: 16-bit PCM, 16-bit
FLAC and the Media Foundation AAC-LC encoder (a software transform) at
160 kbit/s. **The Opus encoder came later** (ADR-0310) and is not
measured here.

One thread per track, as a recording runs them. Each thread opens its
encoder, feeds it 100 warm-up blocks, then, once every thread is ready,
300 s of stereo (a tone of its own plus low noise) in 480-frame blocks
as fast as it can. CPU per track is the process's CPU time over that
window (Media Foundation's own threads included) divided by the audio
encoded, as a share of one core in real time. Memory per track is read
after warm-up with every packet dropped: private bytes (what Media
Foundation allocates for itself, but also the encoder thread's committed
stack and bookkeeping: the PCM rows show that floor) and the live Rust
heap (less the benchmark's own packet vector). Ranges are over three
runs.

| codec | tracks | process CPU, % of one core per track | all tracks, % of one core | per block per track: median µs | p95 µs | max µs | wall time for 300 s of audio, s | private bytes per track | Rust heap per track | output bytes/s per track |
|---|---|---|---|---|---|---|---|---|---|---|
| PCM 16-bit | 1 | 0.057 to 0.078 % | 0.06 to 0.08 % | 6.2 | 7.3 to 7.5 | 3975 to 24375 | 0.23 to 0.28 | 45056 | 10312 | 192007 |
| PCM 16-bit | 2 | 0.062 to 0.065 % | 0.12 to 0.13 % | 6.2 to 6.4 | 7.0 to 7.4 | 9836 to 23026 | 0.26 to 0.32 | 45056 to 59392 | 10312 | 192007 |
| PCM 16-bit | 6 | 0.062 to 0.066 % | 0.38 to 0.40 % | 6.2 to 6.3 | 7.0 to 7.2 | 36136 to 64539 | 0.41 to 0.42 | 44373 to 66219 | 10312 | 192007 |
| PCM 16-bit | 8 | 0.059 to 0.065 % | 0.47 to 0.52 % | 6.0 to 6.3 | 7.0 to 7.1 | 34007 to 43970 | 0.38 to 0.49 | 45056 to 59904 | 10312 | 192007 |
| PCM 16-bit | 16 | 0.065 to 0.068 % | 1.05 to 1.09 % | 6.5 to 6.6 | 7.0 to 7.1 | 55437 to 82756 | 0.56 to 0.65 | 44800 to 72704 | 10312 | 192007 |
| FLAC 16-bit | 1 | 0.812 to 0.844 % | 0.81 to 0.84 % | 5.5 to 5.7 | 678.5 to 696.0 | 11178 to 60290 | 2.87 to 4.03 | 45056 to 278528 | 131800 | 125902 |
| FLAC 16-bit | 2 | 0.846 to 0.865 % | 1.69 to 1.73 % | 5.6 to 5.9 | 689.1 to 728.9 | 30711 to 39140 | 3.20 to 4.94 | 45056 to 413696 | 131800 | 125902 to 127325 |
| FLAC 16-bit | 6 | 0.867 to 0.884 % | 5.20 to 5.30 % | 5.7 to 5.8 | 740.4 to 755.2 | 19990 to 46239 | 3.12 to 4.50 | 45056 to 248491 | 131800 | 125902 to 130462 |
| FLAC 16-bit | 8 | 0.872 to 0.915 % | 6.98 to 7.32 % | 5.7 to 6.0 | 771.1 to 772.9 | 12738 to 69111 | 3.11 to 7.11 | 45056 to 247808 | 131800 | 125902 to 130854 |
| FLAC 16-bit | 16 | 0.914 to 0.933 % | 14.62 to 14.93 % | 5.9 to 6.0 | 772.0 to 775.9 | 58401 to 66787 | 8.23 to 9.36 | 79616 to 186624 | 131800 | 125902 to 131981 |
| AAC-LC 160 kbit/s (Media Foundation) | 1 | 0.927 to 0.984 % | 0.93 to 0.98 % | 7.8 to 8.0 | 219.6 to 230.1 | 19051 to 36716 | 3.38 to 4.52 | 9101312 to 10043392 | 2586 to 2670 | 20001 |
| AAC-LC 160 kbit/s (Media Foundation) | 2 | 0.948 to 0.982 % | 1.90 to 1.96 % | 7.8 to 8.0 | 227.5 to 247.2 | 21452 to 33817 | 3.76 to 4.36 | 8951808 to 9568256 | 2586 | 20001 |
| AAC-LC 160 kbit/s (Media Foundation) | 6 | 0.895 to 0.970 % | 5.37 to 5.82 % | 8.0 to 8.2 | 212.7 to 235.1 | 4094 to 30320 | 2.82 to 4.47 | 9299285 to 9598293 | 2586 | 20001 |
| AAC-LC 160 kbit/s (Media Foundation) | 8 | 0.956 to 0.962 % | 7.65 to 7.70 % | 8.0 to 8.1 | 226.9 to 233.3 | 27300 to 38296 | 4.00 to 4.92 | 9325568 to 9948672 | 2586 | 20001 |
| AAC-LC 160 kbit/s (Media Foundation) | 16 | 0.962 to 0.987 % | 15.40 to 15.80 % | 8.1 to 8.3 | 228.5 to 249.9 | 25960 to 38016 | 4.67 to 5.35 | 9337088 to 9895936 | 2586 | 20001 |

What this shows:

- **CPU per track**: 0.057 to 0.078 % of one core for PCM, 0.81 to
  0.93 % for FLAC and 0.90 to 0.99 % for AAC, nearly flat from 1 to 16
  tracks; 16 AAC tracks take 15.4 to 15.8 % of one core in all, 16 FLAC
  tracks 14.6 to 14.9 %, 16 PCM tracks about 1.1 %. This is higher than
  round 1's 0.64 to 0.74 % per AAC track, measured as the time of the
  calls on one thread rather than the process's CPU time with one
  thread per track on a loaded machine.
- **Memory per track**: each open Media Foundation AAC encoder adds about
  9 to 10 MB of private bytes (8.95 to 10.04 MB), nearly all of it Media
  Foundation's own (its Rust side holds 2,586 bytes). That is about
  150 MB for 16 AAC tracks, against about 0.7 MB for 16 PCM and 2.1 MB
  of Rust heap for 16 FLAC encoders. The PCM rows show the floor of a
  thread and its encoder, about 45 KB of private bytes. FLAC's private
  bytes swing with what the allocator reuses between runs; its 131,800
  bytes of Rust heap are the steadier figure.
- **Time per block**: FLAC codes a 4096-sample frame at once, so its p95
  block takes 0.68 to 0.78 ms and the others almost nothing; AAC codes a
  1024-sample frame about every other block (p95 0.21 to 0.25 ms). The
  maxima, 4 to 83 ms, are preemptions on a machine whose cores the
  other builds were using (97 % load when the run started), not encoder
  work.
- Output rates match the settings: 192,007 bytes/s for PCM, about
  126,000 to 132,000 for FLAC, 20,001 for AAC at 160 kbit/s.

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
- Opus, whose encoder came after these runs. Hardware encoders. Linux and
  macOS (the process figures read "n/a" there).
- The compensation delays running in the engine: the planned columns are
  computed by the planner from the engine's chain latencies.
- The program pipeline encoding the tracks of a recording or a stream
  end to end, and the encoders under the load of a running capture.
