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
device, context guard, texture pools),
[ADR-0019](../adr/0019-real-time-audio-engine-and-threading.md)
(audio engine and its real-time threads),
[ADR-0021](../adr/0021-audio-routing-model-and-graph-engine.md)
(routing graph compiled off the mixer thread),
[ADR-0022](../adr/0022-multitrack-audio-encoding-and-output.md)
(audio encoders, the audio gate, multitrack muxing),
[ADR-0050](../adr/0050-encode-hot-path-pacing-readout-and-metrics.md)
(present-on-arrival pacing, allocation-free NVENC readout, encode
latency figures; proposed),
[ADR-0051](../adr/0051-one-copy-packets-and-asynchronous-durability.md)
(one-copy packets, the durability thread; proposed).

## Threads

| Thread | Owner | Count | Status |
|---|---|---|---|
| UI (GPUI main thread) | `openrecord-ui` | 1 | implemented; the desktop app connects it to the pipeline through the application's ports |
| Capture producer | capture adapter, inside each session (WGC: its frame-pool callback) | 1 per capture session | implemented on Windows (WGC) and in fixtures; other backends planned |
| Recording canvas | `services::canvas_loop` | 1 per recording | implemented |
| Compositor | compositor adapter (`CpuConverter`, or `D3d11Compositor` on Windows), called by the recording canvas as its `FrameConverter` | none of its own: runs on each canvas thread; a thread ticking all canvases is planned | implemented: on Windows the desktop app composes the scenes with `D3d11Compositor` for Record, Go Live and the virtual camera |
| Encoder | `services::encode_loop` | 1 per encoder session | implemented |
| Audio encoder | `services::audio_encode_hub` running `services::encode_loop` (`openrecord-audio-encode-<source>`) | 1 per shared audio stream (per recorded track today) | implemented |
| Output fan-out | `services::audio_encode_hub` (`openrecord-audio-fanout-<source>`) for audio; `services::program_output` (`openrecord-fanout`) for the program's packets | 1 per encoded audio stream; 1 per program pipeline | implemented |
| Audio gate | `services::recording_audio` (`openrecord-audio-gate`): reads every recorded track's tap and trims it to the video's first and last frame | 1 per recording with audio | implemented |
| Muxer / recorder | `services::mux_loop` driving a muxing adapter, or `services::multitrack_mux` when the recording has audio tracks; also syncs checkpoints and writes the recovery journal when the sink has no sync handle | 1 per recording output | implemented |
| Durability | `services::mux_loop` (`openrecord-durability`): syncs the recording through its second handle, then journals the checkpoint it synced (ADR-0051) | 1 per recording output whose sink has a sync handle and whose policy syncs | implemented; the desktop's recording files have one |
| Network destination | `services::streaming` (`openrecord-stream-<destination>`), driving a streaming adapter | 1 per destination | implemented |
| Audio device thread | `openrecord-audio-devices` (WASAPI: `openrecord-wasapi-loopback` / `-capture`, MMCSS "Pro Audio"), owning the stream's COM objects | 1 per open stream | implemented on Windows; CoreAudio and PipeWire planned |
| Audio device notifications | `openrecord-audio-devices` (`openrecord-audio-notify`, owns the registered `IMMNotificationClient`) | 1 per subscription | implemented on Windows |
| Audio mixer | `openrecord-audio` (`openrecord-audio-mixer`, MMCSS "Pro Audio"), one 480-frame block per 10 ms deadline | 1 per engine | implemented |
| Audio control | `openrecord-audio` (`openrecord-audio-control`): device events, (re)opening streams, plans, routing graph compilation, retired objects, logs | 1 per engine | implemented |
| Audio tap pump | `openrecord-audio` (`openrecord-audio-taps`): tap rings → `CapturedAudioFrame` channels | 1 per engine | implemented |
| Background I/O | storage and recovery adapters | small pool | planned |
| Delay store writer | packet store adapter for Instant Delay and the replay buffer ([ADR-0089](../adr/0089-dynamic-stream-delay-and-shared-encoded-packet-storage.md), [specification](instant-delay.md)): appends encoded packets handed over by the fan-out without blocking it (`openrecord-store-writer`) | 1, only while a stream is delayed ([ADR-0258](../adr/0258-instant-delay-wired-into-go-live.md)) | implemented |
| Delay scheduler | Instant Delay service (`openrecord-delay-scheduler`): pumps one cursor feed per delayed destination every 5 ms on the capture's media clock, so each releases at its effective delay ([ADR-0258](../adr/0258-instant-delay-wired-into-go-live.md)); the leak guard in front of each lane checks every packet against the media clock it reads itself ([ADR-0282](../adr/0282-delay-leak-guard-fallback-and-delay-per-destination-in-go-live.md)) | 1 for all cursors, only while a stream is delayed | implemented |

## Channels between stages

| From → to | Channel | Capacity | When full | Status |
|---|---|---|---|---|
| Capture → canvas (or encoder for audio) | bounded `crossbeam_channel` per session | 3 video / 8 audio by default | producer drops the **new** frame and reports it on the next accepted frame | implemented |
| WGC GPU delivery → its texture pool | `TexturePool` per session | `frame_queue_capacity + 3` textures, growing to twice that | the **new** frame is dropped before it is copied and counted like a full queue (`DropNewestProducer::record_drop`) | implemented (Windows) |
| Direct3D 11 compositor → its NV12 output pool | `TexturePool` per compositor | 9 textures kept, at most 16 alive | rendering fails with `CompositorError::Unsupported` and the recording stops; the canvas never waits on the pool | implemented (Windows) |
| Canvas → encoder | bounded | 4 | new frames: the canvas **blocks**, waking on cancellation; repeats: `try_send`, skipped and counted | implemented |
| Capture → orchestration (events) | bounded per session | 8 | event discarded (best effort) | implemented |
| Encoder → fan-out | bounded | set by the caller (16 in the audio hub) | encoder **blocks**, waking on cancellation; packets are never dropped | implemented |
| Fan-out → destination | bounded per destination | per destination | video: dropped until the next keyframe, for that destination only; audio (`Delivery::Lossy`): the packet is dropped for that subscriber only and counted | implemented |
| Fan-out → recorder | bounded per subscriber | `AudioRecordingPlan::packet_queue_capacity` (64) for audio | audio (`Delivery::Reliable`): the fan-out **blocks** until there is room; if the recorder goes away the send fails and the subscriber is removed. Failing the recording after a timeout is still planned | implemented for audio |
| Video encode thread → audio gate (timeline) | three atomics (origin, progress, end) and a one-slot wake channel | 1 wake-up | `try_send`: a pending wake-up already covers the news; the video thread never waits | implemented |
| Tap pump → audio gate | the tap's channel (row above) | `TapConfig::queue_blocks` | as the tap pump row | implemented |
| Audio gate (hold) | per-track `VecDeque` inside the gate, audio waiting for the video | `hold_blocks` (1000 blocks, 10 s) | before the first video frame the oldest block is dropped; after it the oldest block is forwarded ahead of the video; both counted | implemented |
| Audio gate → audio encoder | bounded `crossbeam_channel` per track | `encoder_queue_blocks` (50 blocks) | gate **blocks**, waking on cancellation | implemented |
| Track queues → multitrack mux loop | one bounded queue per track (video: `packet_queue_capacity`; audio: the fan-out queue above) | as each row | the mux loop selects over all of them and writes whichever is ready | implemented |
| Mux loop → durability thread | a one-slot mailbox (mutex and condition variable) | 1 checkpoint, plus the finish | the newer checkpoint replaces the waiting one, keeping its sync request, and is counted (`checkpoints_coalesced`); the mux thread never waits for a sync or a record, except at the finish | implemented |
| Audio device thread → mixer | `rtrb` sample ring + mark ring per source | the larger of 1 s and four device buffers; one mark per 32 frames + 16 | the whole packet is dropped and counted as an overrun; never blocks | implemented |
| Control → mixer (commands) | `rtrb` ring | 256, at most 16 applied per block, at most one graph swap per block | control retries on its next tick | implemented |
| Control → mixer (gain targets) | `ParamBank`: one atomic `f32` per fader, connection gain and balance (27,648 slots, preallocated) | fixed | cannot fill; a slot is reused only after the mixer applied the graph that released it | implemented |
| Mixer → control (retired objects) | `rtrb` ring | 256, then a 64-slot preallocated store | leaked and counted; the mixer never frees | implemented |
| Mixer → tap pump | `rtrb` ring per tap | 200 blocks (2 s) | block replaced by silence downstream and reported in `dropped_since_last` | implemented |
| Tap pump → consumer | bounded `crossbeam_channel` | `TapConfig::queue_blocks` (50 by default) | the pump holds the frame and stops reading the ring; never drops | implemented |
| Device backend → control (events) | bounded `crossbeam_channel` | 64 | event dropped and a "missed" flag set; control rescans the defaults | implemented |
| Control → tap pump (tap registrations) | bounded `crossbeam_channel` | `max_taps` (16 by default) | cannot fill: a tap slot is freed only after the pump has received its registration | implemented |

Backpressure therefore always ends at a place where dropping is safe:
raw frames at the capture queue, or whole GOPs (audio: single packets)
for one slow network destination. Encoded packets bound for a recording
are never dropped. Audio for a recording that cannot move on ends in
the tap ring, where the engine replaces it with silence and reports it
(ADR-0019).
The canvas also discards raw frames by policy, never because of a full
queue: a frame superseded by a newer one in the same slot, a frame whose
slot was already presented (with present-on-arrival pacing, a later
frame of a slot already presented is counted apart as
`frames_late_same_slot`), and repeats it cannot place. The recording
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
- The NVENC encoder takes the guard once per frame, in `feed`: it unmaps
  the inputs of the pictures the previous `drain` read, then maps and
  submits the new frame. `drain` waits for bitstreams without the guard
  (ADR-0050). Textures go back to their pools after the guard is
  released, as the pool mutex is always taken before the guard.

**Encoder threads**

- May block only while forwarding packets, and only together with the
  cancellation token.
- Reuse one scratch buffer for drained packets, and time inputs with a
  queue of 32 entries and a fixed-bucket histogram; no per-frame
  allocation in the loop itself.
- The NVENC backend allocates nothing per frame once warm (ADR-0050):
  its call parameters and timing lists are reused, and packets are
  slices of 4 MiB arenas (two at first, up to 16 while packets are
  held): the encoder copies a payload once, out of the locked bitstream,
  converting it to 4-byte length-prefixed NAL units on the way
  (ADR-0051). Other backends (rav1e, the Media Foundation AAC encoder)
  may still allocate internally.

**Mux and durability threads**

- A warm fMP4 writer reuses its buffers and writes samples of 4 KiB or
  more from their packets' buffers (ADR-0051). Measured: no allocation
  per packet or fragment for length-prefixed H.264 in `Fmp4Writer` and
  for AV1 with AAC in `Fmp4MultitrackWriter`
  (`fmp4_writer_allocations`). Annex B packets are still converted into
  a new buffer.
- With a durability thread, the mux thread hands each checkpoint over
  and goes back to writing. The durability thread syncs, then journals
  the checkpoint handed over before the sync started, so a record never
  claims what a sync may not cover. One sync is in flight at most.
  Windows can still hold one of the mux thread's writes while a long
  sync of the same file runs (measured in ADR-0051).
- A failure on the durability thread fails the mux loop at its next
  packet or at the finish (`MuxLoopExit::Failed`); so does a panic there
  in builds that unwind (release builds abort on a panic). The mux loop
  always waits for the thread before it returns.

**Audio device threads and the mixer (real time)**

- No allocation or freeing, no locks, no blocking I/O, no logging, no
  syscalls that can block. The only waits are the device thread's wait
  on its buffer event (with a stop event and a 200 ms timeout) and the
  mixer's sleep to its next deadline.
- Exchange data only through preallocated wait-free single-producer
  single-consumer rings (`rtrb`) and relaxed atomics (counters, meters).
- Everything the mixer uses is built by the control thread and handed
  over as a command; whatever it replaces goes back to the control
  thread to be dropped. The routing graph is validated and compiled on
  the control thread (ADR-0021); an invalid plan is refused there and
  never reaches the mixer, which swaps a compiled graph in at a block
  boundary and ramps gains over one block.
- Code under `crates/audio/src/rt/` and the render path of
  `crates/audio/src/graph/compiled.rs` follow these rules;
  `crates/audio/tests/no_alloc.rs` and the live loopback test fail if
  the real-time threads allocate or free after warm-up.
- Timestamps come from the device (QPC capture time mapped to the media
  clock), never from when the thread ran.

**Audio gate (ADR-0022)**

- Selects over every track's tap, the video timeline's wake channel and
  the cancellation token; its only other wait is the send to a track's
  encoder, which also selects on the token.
- Never forwards audio past what the video has been fed, unless the hold
  is full; cuts at the first and last frame to the sample.
- After the video's end, waits at most `end_grace` (2 s) for the audio
  to reach it, then closes the tracks.

**Audio control, tap pump and notification threads**

- Normal priority; may allocate, log and block on their own bounded
  channels, but never wait on a real-time thread.
- Every COM object stays on the thread that created it.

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
  (implemented, ADR-0012). A frame that comes one slot after the
  previous one (give or take a quarter slot) goes to the slot after the
  last one filled when it lies at most three quarters of a slot from
  it, so a source at the canvas rate keeps one frame per slot at any
  phase. With `ZeroLatency` and `LowLatency` encoders the canvas
  presents each frame in the call that delivers it; with `Balanced` and
  `HighQuality` it holds a frame until a frame of a later slot arrives
  or the slot is over, one frame of latency (ADR-0050). With
  `D3d11Compositor` as its converter, the canvas will hand NV12 textures of the shared device to the encoder once
  a GPU-input encoder exists (ADR-0017, ADR-0018).

## Shutdown

Graceful stop, in order:

1. Stop capture sessions and drop them; their frame queues close.
2. The canvas drains its queue, presents its pending frame (no trailing
   repeats) and exits with `InputClosed`, closing the encoder's queue.
3. Encode loops drain the queue, flush the encoder, forward the tail and
   exit with `InputClosed`. The video encode loop's flush publishes the
   end of the last frame.
4. The audio gate forwards every track up to that end, cuts there and
   closes the audio encoders' inputs; the audio encode loops flush and
   their fan-out threads close the packet queues.
5. Muxers finalize their outputs once every track's queue has closed,
   sync them unless the policy is `Never`, and write the final journal
   record; with a durability thread, the muxer hands it the last
   checkpoint and the summary and waits for it.
6. Join every thread.

Abort: cancel every token, then join. Encoders are not flushed; the
muxer still finishes and checkpoints what it holds (and waits for its
durability thread to sync and journal that checkpoint), but writes no
final record, so the recording is reported as interrupted (ADR-0013).
