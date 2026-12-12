# Threading and real-time constraints

This document describes which threads the pipeline runs, how they talk
to each other, and what each one is allowed to do. It is the reference
for `TASK.md` 2.9c. Each row says whether it is **implemented** or
**planned**; planned rows are commitments that later ADRs must honour or
explicitly revise.

Decisions behind it: [ADR-0005](../adr/0005-encoder-abstraction.md)
(encoder port), [ADR-0006](../adr/0006-capture-abstraction.md) (capture
port), [ADR-0007](../adr/0007-media-clock-and-encode-loop.md) (media
clock, encode loop, cancellation),
[ADR-0012](../adr/0012-constant-rate-canvas-and-truncation-recovery.md)
(recording canvas),
[ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md)
(syncs and the recovery journal).

## Threads

| Thread | Owner | Count | Status |
|---|---|---|---|
| UI (GPUI main thread) | `openrecord-ui` | 1 | implemented (Glass UI shell, not wired to the pipeline) |
| Capture producer | capture adapter, inside each session (WGC: its frame-pool callback) | 1 per capture session | implemented on Windows (WGC) and in fixtures; other backends planned |
| Recording canvas | `services::canvas_loop` | 1 per recording | implemented |
| Compositor | compositor adapter | 1, ticking all canvases | planned |
| Encoder | `services::encode_loop` | 1 per encoder session | implemented |
| Output fan-out | application service | 1 per encoded stream | planned |
| Muxer / recorder | `services::mux_loop` driving a muxing adapter; also syncs checkpoints and writes the recovery journal | 1 per recording output | implemented |
| Network destination | streaming adapter | 1 per destination | planned |
| Audio device callback | the OS (WASAPI, CoreAudio, PipeWire) | 1 per device | planned |
| Audio mixer | audio adapter | 1 | planned |
| Background I/O | storage and recovery adapters | small pool | planned |

## Channels between stages

| From → to | Channel | Capacity | When full | Status |
|---|---|---|---|---|
| Capture → canvas (or encoder for audio) | bounded `crossbeam_channel` per session | 3 video / 8 audio by default | producer drops the **new** frame and reports it on the next accepted frame | implemented |
| Canvas → encoder | bounded | 4 | new frames: the canvas **blocks**, waking on cancellation; repeats: `try_send`, skipped and counted | implemented |
| Capture → orchestration (events) | bounded per session | 8 | event discarded (best effort) | implemented |
| Encoder → fan-out | bounded | set by the caller | encoder **blocks**, waking on cancellation; packets are never dropped | implemented |
| Fan-out → destination | bounded per destination | per destination | drop until the next keyframe for that destination only | planned |
| Fan-out → recorder | bounded | sized for the disk | block, then fail the recording with an explicit error | planned |
| Audio callback → mixer | lock-free single-producer ring | fixed at device open | count an underrun or overrun, never block | planned |

Backpressure therefore always ends at a place where dropping is safe:
raw frames at the capture queue, or whole GOPs for one slow network
destination. Encoded packets bound for a recording are never dropped.
The canvas also discards raw frames by policy, never because of a full
queue: a frame superseded by a newer one in the same slot, a frame whose
slot was already presented, and repeats it cannot place. The recording
report counts each case.

## Rules per thread kind

**Every pipeline thread**

- Every blocking wait also selects on a `CancellationToken`, so the
  thread can always be stopped without polling.
- No unbounded channel between pipeline stages.
- Errors leave the thread through its report or an event, never through
  a panic.

**Capture producers**

- Never block on a consumer: `try_send` only, drop newest on overflow.
- Stamp frames on the media clock, converting the backend's native
  timestamp; never call `SystemMediaClock::now()` after the fact for a
  frame that has its own capture time.

**Encoder threads**

- May block only while forwarding packets, and only together with the
  cancellation token.
- Reuse one scratch buffer for drained packets; no per-frame allocation
  in the loop itself (backends may still allocate internally).

**Audio device callbacks (real time)**

- No allocation, no locks, no blocking I/O, no logging, no syscalls that
  can block.
- Exchange data only through pre-allocated lock-free buffers.

**UI thread**

- Never waits on a pipeline thread. It reads snapshots (metrics,
  events) and sends commands.

## Resource ownership

These rules answer "who frees this, and when" for every resource that
crosses a thread boundary (`TASK.md` 2.7b.3).

- **Threads.** Every pipeline thread has exactly one owner, which holds
  its `JoinHandle` and joins it. No pipeline thread is detached. A
  capture session owns its producer thread and joins it when stopped or
  dropped; whoever spawns an encode loop owns its handle.
- **Encoder and capture sessions.** Owned by exactly one thread at a
  time (`Send`, not `Sync`). A session is moved into the thread that
  drives it and is dropped there.
- **Frame payloads.** CPU frames carry `Arc<[u8]>`: shared, immutable,
  freed when the last consumer drops its frame. Nothing mutates a frame
  after it leaves its producer.
- **GPU textures.** A `GpuTextureHandle` has one consumer at a time. The
  backend that created the texture owns its pool and recycles it once
  the handle is dropped (planned with the first GPU capture backend).
- **Channels.** The producer owns the sender. Closing a stage means
  dropping its senders (graceful); the consumer then drains what is
  queued and sees the disconnection.
- **Cancellation.** The orchestrator owns each `Canceller`; threads hold
  clones of the token. Dropping a canceller cancels, so a forgotten one
  cannot leave threads running.
- **Encoded packets.** `bytes::Bytes` payloads are reference-counted, so
  fanning a packet out to several outputs never copies it.

## Lifecycle state machines

The domain defines the lifecycles as complete transition tables; any
transition not listed is rejected with
`DomainError::InvalidStateTransition`.

- **Recording** (`openrecord_domain::recording`): Idle → Starting →
  Recording ⇄ Paused → Stopping → Stopped, plus Failed from any
  non-terminal state. The recorded duration excludes paused spans and is
  measured on the media clock.
- **Streaming destination** (`openrecord_domain::stream`): Idle →
  Connecting → Live → Reconnecting(n) → Live, with bounded exponential
  backoff (`ReconnectPolicy`, 1 s doubling to 30 s, 10 attempts by
  default) and Failed once the attempts run out; Stopping → Stopped on
  request.
- **Capture session** (ADR-0006): start is idempotent, stop is
  idempotent and final (`CaptureError::SourceClosed` on a later start),
  and both emit a single lifecycle event.

## Time

- Every timestamp derives from the single `MediaClock`
  (nanoseconds since one epoch).
- Streams keep their natural time base (`FrameRate::pts` for video,
  samples for audio). Conversion uses `Timestamp::rescale`, which is
  exact and rounds to the nearest tick.
- The recording canvas maps captured frames onto a grid at the canvas
  frame rate and stamps them from the slot index; it checks for idle
  slots every `FrameRate::frame_duration()` on the media clock
  (implemented, ADR-0012). The GPU compositor will plug into it.

## Shutdown

Graceful stop, in order:

1. Stop capture sessions and drop them; their frame queues close.
2. The canvas drains its queue, presents its pending frame (no trailing
   repeats) and exits with `InputClosed`, closing the encoder's queue.
3. Encode loops drain the queue, flush the encoder, forward the tail and
   exit with `InputClosed`.
4. Muxers finalize their outputs, sync them unless the policy is
   `Never`, and write the final journal record; fan-out (planned) will do
   the same.
5. Join every thread.

Abort: cancel every token, then join. Encoders are not flushed; the
muxer still finishes and checkpoints what it holds, but writes no final
record, so the recording is reported as interrupted (ADR-0013).
