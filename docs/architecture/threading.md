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
(syncs and the recovery journal),
[ADR-0017](../adr/0017-gpu-texture-interop.md) (shared Direct3D 11
device, context guard, texture pools).

## Threads

| Thread | Owner | Count | Status |
|---|---|---|---|
| UI (GPUI main thread) | `openrecord-ui` | 1 | implemented (Glass UI shell, not wired to the pipeline) |
| Capture producer | capture adapter, inside each session (WGC: its frame-pool callback) | 1 per capture session | implemented on Windows (WGC) and in fixtures; other backends planned |
| Recording canvas | `services::canvas_loop` | 1 per recording | implemented |
| Compositor | compositor adapter (`CpuConverter`, or `D3d11Compositor` on Windows), called by the recording canvas as its `FrameConverter` | none of its own: runs on each canvas thread; a thread ticking all canvases is planned | `D3d11Compositor` converts GPU captures for NVENC in live 1080p60 recordings (`gpu_recording_live`); the desktop app does not select it yet; scenes (`compose`) are not wired into the canvas |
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
| WGC GPU delivery → its texture pool | `TexturePool` per session | `frame_queue_capacity + 3` textures, growing to twice that | the **new** frame is dropped before it is copied and counted like a full queue (`DropNewestProducer::record_drop`) | implemented (Windows) |
| Direct3D 11 compositor → its NV12 output pool | `TexturePool` per compositor | 9 textures kept, at most 16 alive | rendering fails with `CompositorError::Unsupported` and the recording stops; the canvas never waits on the pool | implemented (Windows) |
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
- WGC with GPU delivery: copy the frame into a pooled texture under the
  context guard, `Flush`, release the guard, then `Close` the WGC frame
  and enqueue. Never keep the WGC surface, and never wait on the GPU in
  the callback (timestamp queries are polled without flushing).

**Threads using the shared Direct3D 11 device (ADR-0017)**

- One `D3d11Device` per pipeline, shared as `Arc<D3d11Device>` by
  capture, compositor and encoder. Resource creation goes through the
  device, which is free-threaded, and needs no guard.
- Every command on the immediate context runs under
  `D3d11Device::lock_context()`. The `ContextGuard` holds a mutex and
  `ID3D11Multithread::Enter`; dropping it calls `Leave` on the same
  thread (the guard is neither `Send` nor `Sync`). The context is
  reached only through the guard, by reference; a clone of that COM
  reference must never outlive the guard.
- The guard is not reentrant: helpers take `&ContextGuard` and never lock
  again.
- Hold the guard only for the commands themselves: never across a
  channel send, a blocking wait on another stage, or a GPU wait in a
  capture callback.
- WGC and the NVENC driver use the same device from their own threads;
  `ID3D11Multithread` protection, which the device turns on at creation,
  serializes their work with ours.
- The Direct3D 11 compositor runs on the canvas thread. Per frame it
  takes an output texture from its pool first, then holds one guard for
  uploads of CPU sources, `ClearState`, its passes, unbinding and
  `Flush`. It never waits on the GPU; its timestamp queries are polled,
  and only measurements wait for them.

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
- **GPU textures.** A published `GpuTextureHandle` is read-only and may
  be cloned freely (the canvas repeats its last frame through a clone).
  For Direct3D 11 it holds an `Arc<PooledTexture>` that records its
  `DeviceId`; consumers refuse textures of another backend or device. The
  pool that made the texture reuses it only once the last clone drops; a
  texture that outlives its pool, or whose pool moved to a new frame
  size, is released instead (implemented for WGC capture and for the
  compositor's NV12 output, ADR-0017).
- **The shared Direct3D 11 device.** Owned by the composition root (or a
  test harness) and shared as `Arc`; each stage keeps a clone for as long
  as it holds textures of that device.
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
  (implemented, ADR-0012). With `D3d11Compositor` as its converter, the
  canvas will hand NV12 textures of the shared device to the encoder once
  a GPU-input encoder exists (ADR-0017, ADR-0018).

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
