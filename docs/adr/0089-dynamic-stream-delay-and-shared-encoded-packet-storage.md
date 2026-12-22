# ADR-0089: Dynamic stream delay and shared encoded packet storage

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 17 (Instant Delay Engine), 8.3 (replay
  buffer), 8.4b (disk space monitor in the app), 9.4b (per-destination
  profiles and mixes), 9.6c (Record and Go Live on one encoder), 9.7
  (isolation of slow destinations); ADR-0002 (hexagonal architecture),
  ADR-0007 (media clock and pipeline threading), ADR-0013 (durable
  checkpoints), ADR-0020 (A/V sync), ADR-0022 (multitrack audio and AAC
  priming), ADR-0023 (stream transports, fan-out and failure
  isolation), ADR-0050 (NVENC arenas), ADR-0061 §6 (replay ring,
  proposed), ADR-0063 (storage layout and formats), ADR-0065 (global
  hotkeys port), ADR-0072 and ADR-0075 (program pipeline and its
  sound), ADR-0084 (disk space monitor). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md).
- **Code:** none yet. Nothing in this ADR is implemented.
- **Supersedes / superseded by:** none. If accepted, it refines the
  replay ring of ADR-0061 §6: the replay buffer becomes one reader of
  the shared store described here instead of a ring of its own.

## Context

The owner asked (2026-12-21) for an "Instant Delay Engine": a streamer
adds, raises, lowers or removes a broadcast delay during a live stream,
without restarting the stream, the RTMP connection, the encoder or the
app, to limit stream sniping in competitive games. The delay is a
product decision with a hard limit: **0 to 1200 seconds, whole
seconds**, entered in seconds or as minutes and seconds (MM:SS, at most
20:00).

What exists today (`main` at `26141b7`, read in the code, not in the
plans):

- The encoder hands out `EncodedPacket` values
  (`crates/application/src/ports/encoding.rs`): a `bytes::Bytes`
  payload shared without copies, `pts` and `dts` as `Timestamp` (ticks
  and a time base), a keyframe flag and the framing. The codec
  configuration (avcC, hvcC, av1C, AudioSpecificConfig) is given once
  per session, not per packet. Packets carry no duration, no disposable
  flag and no session identity.
- The program pipeline (ADR-0072, ADR-0075,
  `services/program_output.rs`) runs capture, canvas, encode and a
  separate fan-out thread. The fan-out pushes each packet to the
  stream's `StreamSink` without waiting, then to at most one recording
  with a blocking send.
- `StreamSink` (ADR-0023, `services/streaming.rs`) clones each packet
  into one lane per destination: a bounded queue and a worker thread.
  The congestion policy measures the queued video's DTS span at push:
  disposable frames past 700 ms (never fires today, nothing is marked
  disposable), every inter frame past 900 ms, the whole queue past
  32 MiB. A lane refuses a DTS that goes backwards on its track, and
  `go_live` discards the queue, then waits for a keyframe pushed after
  that moment and asks the live encoder for one.
- The RTMP connection (`crates/streaming/src/connection.rs`) rebases
  every connection to the first keyframe's DTS, sends sequence headers
  from the layout fixed at session start, and carries one AAC track:
  the routed streaming mix, the same for every destination.
- Time: `Timestamp` and `FrameRate` (`crates/media-core/src/time.rs`)
  with exact rescaling; one app-wide `MediaClock`; video packets in
  canvas ticks (base 30 at 30 fps), audio in 1/48000.
- Precedents for rewriting time: the pause timeline (`services/pause.rs`,
  on raw frames and samples, recordings only), `RecordBranch::rebased`
  (encoded packets of a late recording) and the RTMP `base_ms`.
- No replay buffer exists. ADR-0061 §6 designs a 15 s RAM ring; it is
  proposed and not built. The UI shows a disabled Replay button.
- Disk space guard and monitor, and the emergency reserve, exist in the
  application but are not wired into the app (8.4b). The global
  hotkeys port has no OS adapter. Preferences are at format 7.
- Desktop stream settings: H.264 through NVENC, CBR 6000 kbit/s, a 2 s
  GOP (`KEYFRAME_INTERVAL = 60` at 30 fps), no B-frames. The catalog's
  highest documented ingest bitrate is 50 Mbit/s.

## Problem statement

A delay of D seconds means the output shows, at wall time t, what was
captured at t − D. Three facts shape everything below:

1. **Building a delay takes wall time.** Going from D₀ to D₁ > D₀ means
   the output must show D₁ − D₀ seconds of something other than new
   content: filler (replayed content, a slate, a scene) or slowed
   content. Going from 0 to 1200 s means up to 20 minutes of filler.
   No design avoids this; it can only choose what the filler is.
2. **Removing delay either skips content or plays it faster.** Faster
   playback of encoded video needs re-encoding or dropping frames;
   faster audio needs decoding, time-stretching and re-encoding.
3. **Encoded video can only start at a keyframe.** Every splice of the
   output timeline (start of filler, resume of delayed content, skip)
   lands on a stored keyframe of the same codec configuration. With a
   2 s GOP, a splice is placed to within 2 s, never closer than the
   configured delay.

The memory target of the competitive profile (8 to 16 MiB, at most
32 MiB) cannot hold the delayed media itself: 1200 s at 6 Mbit/s is
900 MB, at 50 Mbit/s 7.5 GB. The delayed media must live on disk, and
RAM must hold only a bounded window.

## Goals

- A delay from 0 to 1200 whole seconds, changed while live, with the
  same encoder session, the same RTMP connections and the same capture.
- Privacy first: once protection is on, no packet captured after the
  protection boundary reaches a protected destination earlier than its
  delay allows, whatever fails. The app never falls back to live
  silently (fail-closed).
- One shared store of encoded packets, written once, read by several
  independent cursors: the delay of each destination, the replay
  buffer (8.3), clips, and later features.
- Bounded resources: no raw frames or textures kept, memory independent
  of the delay length in the competitive profile, no unbounded queue,
  no allocation on the hot path once warm, the store dormant (no
  thread, no memory) when nothing uses it.
- Nothing upstream ever waits on the store: capture, the audio engine,
  the encoder and the fan-out keep their timing when the disk is slow.

## Non-goals

- Taking back what a platform already received. Packets already written
  to a socket, or held by the platform's own ingest and player buffers,
  are public.
- Delays above 1200 s, delays in milliseconds or fractions of a second,
  and an unlimited mode.
- Re-encoding in the standard (competitive) path. Slow motion, smooth
  time-stretched catch-up, a composed REPLAY marker and live audio
  exceptions are optional profiles, isolated from that path.
- Delaying the local recording. A recording is not public; it records
  live (delay 0). A delayed recording is out of scope.
- Changing the platforms' own latency or their own delay settings, which
  some platforms offer and which add to this one.

## Decision

### 1. One store, one writer, independent cursors

A **shared encoded packet store** receives every packet of the program
pipeline's stream outputs (video and the streamed audio track) once.
Readers are **cursors** that each keep their own position: one cursor
per delayed destination lane, the replay buffer's cursor, a clip
snapshot. A cursor never copies the store; it reads records in order.

The store keeps, per record: the track, the keyframe flag, `pts`,
`dts` and the time base, the **capture time** (the media clock time of
the canvas slot, or of the audio block, in nanoseconds), the payload
length, a checksum, and an **epoch**: an identifier of the encoder
session and its codec configuration. A pipeline relaunch, an encoder
restart or a profile change starts a new epoch, and the epoch's codec
configuration is kept beside it. These fields are added by the store
when it writes; **`EncodedPacket` and the frozen ports do not change**.

A keyframe index (one entry per stored keyframe: epoch, capture time,
position) lets a cursor seek. With a 2 s GOP, 1200 s is 600 entries.

### 2. Where the delay sits

The delay sits **between the fan-out and the lanes**, not after them.
The fan-out thread hands each packet to the store through a bounded
queue with `try_send`: it never waits. A **delay scheduler** thread
releases each cursor's packets to its lane at wall-clock pace, when
`capture_time + delay ≤ now`. The lanes and the RTMP workers stay as
they are, and only ever see packets at their normal rate, so the
700 ms and 900 ms congestion levels keep their meaning and never see a
catch-up burst.

Destinations with delay 0 keep today's path (fan-out straight to the
lane), so a stream without Instant Delay is unchanged and pays nothing.

### 3. Storage: RAM window plus a circular file

- **SSD first (competitive):** a preallocated circular file in a folder
  the user picks, written in large sequential blocks (about 1 MiB,
  aligned to the sector size) by a single writer thread at low I/O
  priority, read ahead in bounded blocks per cursor. Packet headers are
  stored inline in the blocks; RAM keeps only the keyframe index and a
  block index (7,500 entries for 7.5 GB in 1 MiB blocks). Whether the
  file bypasses the OS cache (unbuffered or direct I/O) is decided by
  benchmark (17.3b): through the cache, a 20 min delay can fill
  gigabytes of the system's file cache, which is not process memory but
  competes with the game.
- **RAM only:** for short delays. Within the competitive budget it
  holds roughly 10 to 15 s at 6 Mbit/s; beyond that, the app refuses to
  start it in that profile and proposes SSD first. Outside the
  competitive profile its cap is set by the user.
- **Hybrid:** a short RAM window for the newest packets (the replay
  buffer and short cursors read it) and the circular file for the
  rest.

The file is sized from the profile's maximum bitrate (CBR rate, or the
VBR maximum rate and buffer), the configured maximum delay, the audio
track, the inline headers and a margin of whole GOPs. Retention is the
largest delay among active cursors plus that margin, never more than
1200 s of content: the ring is reused for the whole session, so a 24 h
stream with a 20 min delay holds 20 minutes, not 24 hours.

### 4. Copies and memory

The store copies each payload once, from the packet into its write
block. This is deliberate: holding the packet's `Bytes` would pin the
NVENC arena it points into (4 MiB each, ADR-0050) for the whole delay.
At 6 Mbit/s the copy is 750 kB/s. Write blocks, read-ahead blocks and
the hand-off queue come from fixed pools allocated when the store
starts; nothing is allocated per packet once warm.

The competitive budget, 16 MiB, splits as in the specification
(§ Memory model): it holds for one cursor and one profile up to about
20 Mbit/s; each further cursor at a different position adds its
read-ahead (about 2 MiB). The specification shows where it breaks
(50 Mbit/s keyframes, many divergent cursors) and what the user is told.

### 5. Output timeline

Each cursor drives an **output timeline** that is continuous and
monotonic, whatever it splices: delayed content, filler, skips. Output
timestamps are `input + offset`, the offset recomputed at each splice
in exact ticks (`Timestamp`, i128 rescaling), so the first DTS after a
splice follows the last one by one frame duration and nothing drifts
over 24 hours. PTS − DTS of each packet is kept, so B-frames survive
if a profile enables them. Audio splices fall on AAC frame boundaries
(1024 samples), placed within one frame of the video splice. Lanes thus
keep their DTS check, and the RTMP clock never jumps.

Splice rules:

- A video splice starts at a stored keyframe of the same epoch as the
  sequence headers the connection has sent. Crossing an epoch needs new
  sequence headers mid-connection; whether each platform accepts them
  is an open question (below).
- The resume point after filler is the keyframe whose capture time is
  the **latest one not newer than** `now − delay`. Rounding always goes
  toward older content: the effective delay is between the configured
  delay and the configured delay plus one GOP.
- A delayed lane that (re)connects or resyncs seeks a stored keyframe
  through its cursor; it does not ask the live encoder for one.

### 6. Changing the delay

- **Activation and increase** (0 → 90 s, 60 → 180 s): at the command,
  the cursor's output switches to filler at the next splice point and
  the cursor's read position stops advancing; the delayed content then
  resumes exactly where it stopped once the delay is built, so no
  content is lost. Default filler in the competitive profile: a
  **Replay Loop** of content already broadcast in the same epoch (no
  decoding, no encoding), with its audio replaced by stored silent AAC
  frames if the user chooses; then the emergency slate when there is
  not enough history.
- **Decrease** (180 → 60 s): **Instant Skip** moves the cursor forward
  to the keyframe that gives the new delay (rounded toward older
  content); what is skipped can be saved as a clip by the replay path,
  off the streaming threads. **GOP-tail catch-up** drops the last
  frames of some GOPs (with no B-frames nothing refers to them) and the
  matching audio, removing delay gradually with no decoding;
  `catch_up_duration = delay_to_remove / (speed − 1)` holds with the
  effective speed it gives. Time-stretched catch-up (×1.05 to ×2) needs
  decoding and re-encoding and belongs to the optional profiles.
- **Return to live** is a decrease to 0, instant or gradual, behind a
  configurable confirmation.
- **Commands** go through a one-slot mailbox: the latest target wins,
  older pending targets are dropped, the same command twice changes
  nothing. A change during a transition retargets it from the current
  state (0 → 120 → 300 s keeps the filler running until 300 s are
  built; 300 → 60 → 180 s skips to 180 s only).

### 7. Protection (fail-closed)

The **protection boundary** is the capture time T_a at which the user
asked for protection with delay D. The invariant, checked by a separate
**leak guard** at the cursor-to-lane boundary, independent of the
scheduler: a packet captured at or after T_a leaves for a protected
lane only if `capture_time + D ≤ now`. When the guard refuses a packet,
the cursor switches to the fallback and reports a violation. At
activation, packets still waiting in a protected lane's queue (up to
about 1 s, not yet written to the socket) can be purged; what was
written is public.

Fallback order when the delayed data cannot be used (store full, disk
lost, slow reads, corrupt block, worker crash, memory cap, epoch
change, reconnect without a stored keyframe): (1) continue with the
delayed data still valid, (2) an allowed flashback, (3) the
pre-encoded emergency slate with silent audio, (4) suspend the
destination. The app never returns to live by itself. Lowering the
delay is the user's act, with a confirmation above a threshold.

### 8. Destinations and audio

Each destination lane gets its own cursor and delay over one store per
compatible encoded profile (today all destinations share one H.264
stream and one AAC mix). A global synchronized mode sets the same delay
everywhere. **Competitive protection** imposes a minimum delay on public
destinations (catalog platforms); custom servers and the local
recording may stay at 0, with a warning shown when a public destination
is below the protected level.

By default every routed source is delayed with the video, because the
stream carries one mixed AAC track stored with the video. Keeping a
source live (microphone, music, alerts) needs a second mix encoded
separately and mixed after decoding the delayed track, or a second
stream track; both cost CPU, change the routing and are off in the
competitive profile.

### 9. Layers and threads

| Responsibility | Layer | Notes |
|---|---|---|
| `StreamDelay` value (0..=1200 s), presets, MM:SS parsing, state machine types | Domain | pure, unit tested |
| Delay controller and scheduler, cursors, output timeline, leak guard, fallback policy | Application (services) | crates allowed today: bytes, crossbeam-channel, thiserror, tracing |
| Packet store port (append, read at, keyframe index, retention) | Application (port) | a new port, not a change of a frozen one |
| Circular file adapter, I/O backend per platform | Adapter (`crates/storage`) | platform I/O behind the port |
| Metrics (delay built, splice error, I/O latency, bytes held) | Adapter (`crates/telemetry`) | fed from service reports |
| Quick control, Settings page, presets, shortcuts | UI | uses the existing design system |
| Wiring, folder choice, disk space monitor | Composition root | with 8.4b |

New threads while a delay or the replay buffer is active: one store
writer (I/O) and one delay scheduler for all cursors. None while
dormant. No thread may block the fan-out, the encode loop, the canvas
loop or the audio engine; the only blocking calls are the writer's and
the readers' file I/O, on their own threads.

### 10. Performance budgets (targets, not results)

Competitive profile, feature alone: RAM 8–16 MiB (at most 32 MiB),
VRAM 0 (at most 8 MiB), CPU under 0.2 % (at most 0.5 %), GPU 0 (at
most 0.5 %), no extra encoder session, 1 to 2 threads, average FPS
loss under 0.1 % (at most 0.5 %), 1 % low loss under 0.5 % (at most
1 %), no hot-path allocation once warm. The specification defines how
each is measured; none is measured yet, and the numbers may change with
the evidence.

## Options considered

### Option A: shared store with cursors before the lanes (chosen)

- **Pros:** one copy of the media for every reader; the replay buffer
  and clips reuse it; per-destination delays are cursors; lanes keep
  their congestion behaviour; no re-encoding in the standard path.
- **Cons:** a new port, a new adapter and two threads; splices only at
  keyframes; filler is unavoidable when the delay grows.

### Option B: a delay queue inside each lane

- **Pros:** smallest change to the streaming service.
- **Cons:** one copy of up to 20 minutes per destination; the lanes'
  DTS-span thresholds would see the delayed span as congestion;
  `go_live` and resync logic would need rewriting anyway; no sharing
  with the replay buffer.

### Option C: delay raw frames and samples before the encoder

- **Pros:** splices anywhere, smooth speed changes.
- **Cons:** raw 1080p frames are about 3 MB each: 1200 s at 30 fps is
  over 100 GB; it needs a second encoder for the live recording; it
  breaks every memory and GPU budget. Rejected.

### Option D: a second encoder for the delayed stream

- **Pros:** free placement of keyframes, smooth catch-up.
- **Cons:** an extra encoder session and its GPU time, which the
  competitive profile forbids; still needs Option C's raw storage or a
  decode. Kept only as a possible optional profile for time-stretch.

### Option E: rely on the platforms' own delay settings

- **Pros:** nothing to build.
- **Cons:** not every platform offers one, it cannot change without
  their UI, it gives nothing per destination, and nothing protects a
  custom server. Remains complementary.

## Consequences

- The replay buffer (8.3) is built as a reader of this store rather
  than as the RAM ring of ADR-0061 §6.
- The lanes gain a "fed by a cursor" mode in which reconnects and
  resyncs seek the store instead of requesting a keyframe from the
  live encoder.
- Rate control matters: sizing assumes a bounded stream bitrate. A
  stream joining a recording-started pipeline currently gets constant
  quality with no bound (ADR-0075 §5), which 9.6c must settle first.
- The GOP length sets how precise a splice can be: shorter GOPs give
  finer splices and cost bitrate; the default stays 2 s.
- Temporary media on disk is private data: the ring file is deleted at
  stop and at the next start if left behind; whether to encrypt it is
  open.

## Open questions

1. Do the target platforms accept a new AVC/HEVC sequence header in the
   middle of an RTMP connection (epoch change behind a delayed cursor)?
   If not, an epoch change behind a cursor means a planned reconnect
   or the slate.
2. Emergency slate: can a slate encoded once with the same NVENC
   parameters reproduce byte-identical SPS/PPS, or must the slate carry
   its own sequence header (question 1)?
3. Unbuffered versus cached file I/O on Windows, Linux and macOS, chosen
   by measuring frame times and the system cache (17.3b, 17.3c).
4. Should the ring file be encrypted with a per-session key held in
   memory only?
5. Purging a protected lane's queue at activation: always, or as an
   option (it can cause a short freeze before the filler)?
6. GOP-tail catch-up: which fraction of each GOP can be dropped before
   viewers notice, at 30 and 60 fps?
7. Default filler audio during a Replay Loop: replayed audio or
   silence?
8. Competitive protection: which destinations count as public by
   default (all catalog platforms, or a user list)?

## Compliance and license notes

No new dependency is proposed. The store, the timeline and the
scheduler use what the application layer already allows (`bytes`,
`crossbeam-channel`, `thiserror`, `tracing`); platform I/O uses the
`windows` crate already in the lock file, and the standard library on
Linux and macOS until a benchmark shows a need. Any dependency a later
task wants (for example an io_uring crate) needs its own licence check
and the owner's approval.

## Verification

Not implemented. The specification lists the acceptance tests (limits,
units, store, timeline, state machine, privacy with time-marked media,
faults, multistream, long sessions) and the benchmark protocol. TASK.md
section 17 tracks them; none is ticked.

## References

- [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
- [`docs/architecture/threading.md`](../architecture/threading.md)
- AAC framing (1024 samples per frame) as in ADR-0022.
