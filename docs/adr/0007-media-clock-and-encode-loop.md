# ADR-0007: Media clock, encode loop and pipeline threading

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1d, 2.7b, 2.8c, 2.9b, 2.9c. Builds on
  [ADR-0005](0005-encoder-abstraction.md) and
  [ADR-0006](0006-capture-abstraction.md).
- **Supersedes / superseded by:** none

## Context

ADR-0005 and ADR-0006 defined the encoder and capture ports, each with a
fixture. Nothing connected them yet, and three questions were open:

1. **Time.** Frames carried timestamps in arbitrary time bases, with no
   shared epoch and no exact conversion. A/V sync, the compositor tick
   and muxing all need one notion of "now" and exact arithmetic,
   including for 24000/1001 video and 48 kHz audio.
2. **The encoder thread.** Someone has to pull frames from a capture
   queue, feed the encoder, drain packets and hand them on, with a clear
   backpressure policy and a way to stop.
3. **Stopping threads.** A thread blocked on a full channel must be able
   to stop without polling.

## Decision

### Media clock (`openrecord-media-core`)

- `MediaClock` is the single source of presentation time: nanoseconds
  since one epoch. Capture backends convert their native timestamps
  (QPC, `mach_absolute_time`, `CLOCK_MONOTONIC`) to it.
- `SystemMediaClock` is monotonic and `Instant`-based; it maps instants
  before its epoch to negative times. `ManualMediaClock` moves only when
  told to, for tests and offline processing.
- Each stream keeps its natural time base. `FrameRate::pts(index)`
  stamps frame *n* in the rate's own base (time base `num`, one frame =
  `den` ticks), so 24000/1001 stays exact. `Timestamp::rescale` converts
  between bases with 128-bit arithmetic and rounds to the nearest tick,
  ties away from zero; zero time bases and overflow are errors.
- `FrameRate` is defined once, in media-core. The domain reuses it, so
  the architecture policy now lets the Domain layer depend on MediaCore
  (pure value types, no platform dependency) and still on nothing else.

### Cancellation (`openrecord-application::cancellation`)

`cancellation_pair()` returns a `Canceller` and a cloneable
`CancellationToken` linked by a zero-capacity channel on which nothing is
ever sent. Cancelling, or dropping the canceller, disconnects the
channel. A thread polls `is_cancelled()` or, better, waits on
`receiver()` inside `crossbeam_channel::select!` next to its data
channels, so a blocked thread wakes up immediately.

### Encode loop (`openrecord-application::services::encode_loop`)

- `EncodeSession` gives `Box<dyn VideoEncoder + Send>` and
  `Box<dyn AudioEncoder + Send>` one interface, so one loop drives both.
- `run_encode_loop` / `spawn_encode_loop` select on the input queue and
  the cancellation token, feed each frame, drain into a reusable scratch
  buffer and forward packets.
- **Encoded packets are never dropped.** Forwarding blocks on a full
  consumer (while still waking on cancellation). The encoder then stops
  pulling frames, the bounded capture queue fills, and the capture
  producer drops *raw frames* (ADR-0006). Dropping packets inside the
  encoder would corrupt the stream until the next keyframe.
- `EncoderBusy`: drain, retry once, then skip and count the frame.
- Exits: `InputClosed` (graceful: flush, forward the tail),
  `OutputClosed`, `Cancelled` (abort: no flush), `Failed(error)`. The
  report counts frames encoded, frames skipped and packets forwarded.

### Threading model

`docs/architecture/threading.md` lists every pipeline thread, the
channel between each pair of stages with its capacity and overflow
policy, the real-time rules and the shutdown order. It separates what is
implemented from what later ADRs will add.

## Options considered

### Clock: one global time base for everything

- Pros: no rescaling.
- Cons: 24000/1001 video and 44.1 kHz audio cannot both be exact in one
  integer base of reasonable size; rounding errors accumulate. Rejected
  in favor of per-stream bases plus exact rescaling.

### Clock: floating-point seconds

- Pros: simple.
- Cons: precision degrades over long sessions and comparisons are not
  exact. Rejected.

### Cancellation: `Arc<AtomicBool>`

- Pros: trivial.
- Cons: a thread blocked in `recv` or `send` never sees the flag unless
  it polls with timeouts. Rejected; the disconnect-based token composes
  with `select!`.

### Encoder backpressure: drop packets when the consumer is full

- Pros: the encoder never blocks.
- Cons: breaks the decodability of every following packet until the
  next keyframe, and hides the overload from the capture stage. Rejected.

## Consequences

- media-core grows a `time` module; `lib.rs` is split into `time`,
  `format`, `color` and `frame` modules with an unchanged public API.
- The Null encoder fixtures now emit one synthetic packet per frame
  (payload = timestamp ticks, keyframes on the GOP interval), so the
  whole path can be tested.
- `tests/tests/pipeline.rs` is the headless harness: capture fixture →
  encode loop → consumer, on real threads, with no GPU or device.
- Not covered yet, and tracked in `TASK.md`: the compositor and its tick
  on the media clock, output fan-out with keyframe-aware per-destination
  dropping, muxing, the audio real-time path, and lifecycle state
  machines.

## Verification

- `crates/media-core`: 11 tests (rescaling, rounding, overflow, film
  rates, frame-rate helpers, both clocks).
- `crates/application`: 7 new tests for cancellation and the encode
  loop (ordering and flush, busy retry and skip, failure, cancellation
  while blocked, vanished consumer).
- `tests/tests/pipeline.rs`: 2 end-to-end tests (240 frames in order
  with GOP keyframes; backpressure from a stalled consumer to the
  capture queue, stopped by cancellation).
- `cargo clippy --workspace --all-targets -- -D warnings`, the
  architecture check and `cargo deny check` stay clean.
