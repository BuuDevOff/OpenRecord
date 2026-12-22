# ADR-0050: Encode hot path: present-on-arrival pacing, allocation-free NVENC readout and encode metrics

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3a, 13.1e.1, 13.2a and 15.3a; ADR-0007 (encode
  loop), ADR-0012 (constant-rate canvas; amended here), ADR-0017 (shared
  Direct3D 11 device and texture pools), ADR-0018 (NVENC; amended here).
- **Supersedes / superseded by:** none

## Context

The owner asked for the most optimized encoder and media output
possible. Before changing the hot path, a permanent benchmark was added,
`tests/tests/encode_hot_path_bench.rs` (commit `9b7b473`): per-frame
convert, `feed` and `drain` times at a paced 60 fps and back to back,
heap allocations counted per thread, a synthetic 60 fps GPU capture
through `Recording` (capture to packet in the muxer), and throughput
with 1, 2, 3 or 5 frames in flight. Its first runs (three runs, release,
Windows 11, RTX 3090 Ti; raw figures in `docs/benchmarks.md`) showed:

- **Allocations.** Every NVENC `feed` + `drain` made 3 heap allocations:
  the boxed parameters of `nvEncEncodePicture` and `nvEncLockBitstream`,
  and a `Vec` as large as the packet (1080p H.264 at 12 Mb/s: 43 KB per
  frame, largest single allocation 44 KB). The timeline kept pictures in
  flight in a `BTreeMap`. The whole process made about 13.2 allocations
  per captured frame in a 1080p60 recording.
- **Latency.** At 1080p60 H.264 `LowLatency`, NVENC returned a packet
  5.1 to 7.7 ms (mean) after `feed`, but capture to packet in the muxer
  took 22.0 to 25.2 ms (mean). The difference is mostly the canvas
  (ADR-0012), which holds each frame until a frame of a later slot
  arrives, one slot (16.7 ms) on a 60 fps source.
- **A pacing anomaly.** In some runs a 60 fps source on the 60 fps grid
  lost frames in pairs: 62 and 78 frames superseded with as many slots
  repeated in 10 s. Frames that sit near the middle between two grid
  points are rounded to the same slot whenever jitter moves two of them
  to the same side of the boundary: one is superseded and the next slot
  is filled with a repeat. A unit test reproduced it: frames at 47.5 % of
  a slot with ±0.5 ms of jitter, 79 of 1000 superseded and 79 repeats.
- **No figures.** The encode loop reported counts, not how long frames
  took.

## Decision

### 1. Slot placement keeps one frame per slot at any phase (ADR-0012 amended)

A frame still goes to its nearest slot, except when it arrives one slot
after the previous frame received, give or take a quarter slot, and lies
at most three quarters of a slot from the slot after the last one
filled: then it goes to that slot. A source at the canvas rate thus
fills one slot per frame wherever its phase sits. Frames of a faster
source arrive less than a slot apart and keep the nearest slot, so "the
newest frame of a slot wins" is unchanged for them. A frame is never
placed more than three quarters of a slot from its capture time, either
way (half a slot with the nearest slot alone); a slot already presented
is never chosen. The tolerance is a quarter slot (4.2 ms at 60 fps): a
source whose timestamps jitter more than that still loses frames near
slot boundaries.

Locking the grid's phase to the first frame was the other candidate and
was not taken: it only fixes the starting phase (a source whose clock
drifts against the media clock still crosses a slot boundary later),
and slot times would no longer be whole ticks of the rate's time base,
which ADR-0012 relies on for exact 30000/1001 timestamps. The grid stays
on ADR-0012's origin.

### 2. Present on arrival for low-latency encoders

`PacingConfig` gains a `PacingMode`:

- `NewestInSlot` (default): today's behaviour, one frame of latency, the
  newest frame of a slot wins.
- `OnArrival`: a frame whose slot has not been presented is presented in
  the `on_frame` call that delivers it, gap repeats first. A later frame
  of the same slot is discarded and counted in `frames_late` and, apart,
  in `frames_late_same_slot`; the desktop no longer counts those as lost
  frames, since the screen simply changed faster than the canvas.

`Recording` picks the mode from the encoder's latency setting:
`ZeroLatency` and `LowLatency` present on arrival, `Balanced` and
`HighQuality` keep `NewestInSlot`. Timestamps stay slot times, so the
audio gate and the muxer see the same grid as before. The canvas thread
reuses one decision list and keeps its last frame in place, so it no
longer allocates a list or clones the source identifier for each frame
(the conversion still allocates once per frame).

### 3. NVENC copies each packet once and allocates nothing per frame (ADR-0018 amended)

- The session allocates the `nvEncEncodePicture` and
  `nvEncLockBitstream` parameter structures once, with their guard
  bytes, and fills them again for every call.
- `Session::read` hands the locked payload to a closure. The encoder
  copies it into one of two 4 MiB arenas (`BytesMut`) used in turn; a
  packet is a frozen slice of the arena. An arena whose packets were all
  dropped is reused from its start (`try_reclaim`); a new one is
  allocated only when the other arena still holds live packets and has
  no room. The encoder still copies each payload once, out of the locked
  bitstream, but no longer allocates a buffer for it; the muxer still
  converts it to a length-prefixed sample, as before.
- The timeline keeps pictures in flight in vectors sized for 16 pictures
  instead of a `BTreeMap`.
- The inputs of pictures read by `drain` are unmapped at the start of
  the next guard section (`feed` or `flush`). Each frame now takes the
  context guard once and `drain` never waits for it. Textures are
  released after the guard, as before. A session dropped without a
  flush unmaps every input it still holds under the guard, then
  unregisters and destroys; the textures of those inputs are dropped
  after that.

### 4. The encode loop times each frame

`EncodeLoopReport` gains `feed_to_packet`, a `LatencyHistogram` of the
time from the start of `feed` to the end of the `drain` (or `flush`)
that returned the input's packet, and `frames_over_budget`, the accepted
inputs whose `feed` and `drain` took longer than a frame budget times the
packets that drain returned (at least one, so a drain that releases a
B-frame group has a budget per picture). The histogram has 21 fixed
buckets from 0.25 ms to 250 ms; mean and maximum are exact, p50/p95/p99
are bucket bounds capped by the maximum. A session opts in by naming an
input's timestamp (`EncodeSession::input_pts`); the video sessions and
the audio origin probe do. Matching uses a queue of 32 inputs sized up
front. `Recording` passes one canvas frame as the budget and the desktop
logs p50, p99 and the maximum with the pipeline counts.

### 5. NVENC stays synchronous with one frame in flight

The bench's `d_depth` test fed up to 1, 2, 3 or 5 frames before
draining, which is what an asynchronous session or a separate output
thread would buy. Three runs at `7af8869`:

| Case | 1 in flight (fps) | 5 in flight (fps) |
|------|-------------------|-------------------|
| 1080p H.264 P4 `LowLatency` | 387.8, 296.2, 385.4 | 426.9, 421.5, 427.7 |
| 1080p HEVC P6 `HighQuality`, 2 B-frames | 169.2, 166.3, 169.9 | 174.5, 172.8, 174.7 |
| 1440p HEVC P6 `HighQuality`, 2 B-frames | 98.0, 96.3, 98.5 | 100.2, 100.0, 100.2 |
| 2160p HEVC P4 `LowLatency` | 60.0, 59.7, 60.0 | 59.4, 61.7, 61.7 |
| 2160p HEVC P6 `HighQuality`, 2 B-frames | 43.9, 45.3, 45.2 | 45.8, 45.0, 44.4 |

Where the encoder limits a 60 fps recording (2160p), more frames in
flight gain 0 to 3 %; at 1080p the gain is about 10 % of a rate already
six times real time. Each extra frame in flight adds a frame of latency.
Asynchronous mode (Windows completion events, a second thread per
session) is therefore not adopted; ADR-0018's deferral becomes a
rejection until a measurement shows a recording the synchronous session
cannot keep.

## Options considered

### Option A: first-frame phase lock instead of placement hysteresis

- Pros: simple; the first frame sits at a slot's centre.
- Cons: does not hold once the source drifts; inexact slot timestamps
  for fractional rates.
- Verdict: rejected (section 1).

### Option B: always present on arrival

- Pros: one code path, lowest latency everywhere.
- Cons: for sources faster than the canvas, the first frame of a slot
  wins instead of the newest, which `HighQuality` recordings should not
  trade for latency.
- Verdict: rejected; the mode follows the encoder's latency setting.

### Option C: a pool of `Vec<u8>` payload buffers instead of arenas

- Pros: no `bytes` internals to rely on.
- Cons: `EncodedPacket` carries `Bytes`; returning a `Vec` to a pool
  needs a custom owner per packet, and an arena slice is one atomic
  increment.
- Verdict: rejected.

### Option D: asynchronous NVENC or an output thread

- Verdict: rejected with the measurements of section 5.

## Consequences

- Low-latency recordings lose one frame of canvas latency. Measured in
  interleaved before/after pairs while another application encoded with
  NVENC (`docs/benchmarks.md`): at 1080p60 H.264 LL, in the runs where
  packets matched captures exactly, capture to muxer was 16.9 to 19.0 ms
  longer than NVENC's own feed to packet time
  before and 0.2 to 2.4 ms longer after; NVENC `feed` + `drain` made
  0.00 allocations per frame (3.00 before) and the whole process 7.6 to
  8.7 per captured frame (12.3 to 13.8); back-to-back throughput medians
  stayed within 1.3 %.
- The worst-case distance between a frame's capture time and its slot
  grows from half to three quarters of a slot (12.5 ms at 60 fps), only
  for frames that arrive one slot after the previous one, in both modes.
  The A/V drift simulations (`crates/audio/tests/drift_sim.rs`, 24
  tests) still pass; their only change is stating the pacing mode
  (`NewestInSlot`) where they build `PacingConfig`.
- `PacingConfig` has a new field; code that builds it states the mode.
- `PacingStats` has `frames_late_same_slot`; the desktop's lost-frame
  figure subtracts it.
- `EncodeLoopReport` has two new fields; `EncodeSession::input_pts`
  defaults to `None`, so other sessions are unchanged.
- `nvenc_alloc_live` (runs wherever an NVIDIA GPU is present, prints
  SKIPPED elsewhere) fails if feed + drain make more than 0.1 heap
  allocations per frame, or, with packets dropped after each frame, any
  allocation as large as the smallest packet. With the last 64 packets
  held it only bounds the count: there, HEVC with two B-frames made one
  4 MiB allocation (an arena's size) in 300 frames in both runs, which
  the arithmetic of the arenas does not explain yet (64 packets at
  12 Mb/s fill well under one arena).
- Packets hold a reference to an arena: a consumer that keeps packets
  for long (a replay buffer) keeps up to one 4 MiB arena alive per
  arena's worth of packets it holds.
- Follow-ups: the same figures for streaming outputs; the conversion's
  one allocation per frame (`convert`) in the Direct3D 11 compositor.

## Compliance and license notes

No new dependency. `bytes` (MIT) was already a dependency.

## References

- NVIDIA Video Codec SDK, NVENC Video Encoder API Programming Guide
  (synchronous and asynchronous modes).
- `bytes` 1.12 documentation, `BytesMut::try_reclaim` and `split`.
