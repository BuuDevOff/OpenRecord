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
[ADR-0019](../adr/0019-real-time-audio-engine-and-threading.md)
(audio engine and its real-time threads),
[ADR-0021](../adr/0021-audio-routing-model-and-graph-engine.md)
(routing graph compiled off the mixer thread),
[ADR-0022](../adr/0022-multitrack-audio-encoding-and-output.md)
(audio encoders, the audio gate, multitrack muxing).

## Threads

| Thread | Owner | Count | Status |
|---|---|---|---|
| UI (GPUI main thread) | `openrecord-ui` | 1 | implemented (Glass UI shell, not wired to the pipeline) |
| Capture producer | capture adapter, inside each session (WGC: its frame-pool callback) | 1 per capture session | implemented on Windows (WGC) and in fixtures; other backends planned |
| Recording canvas | `services::canvas_loop` | 1 per recording | implemented |
| Compositor | compositor adapter | 1, ticking all canvases | planned |
| Encoder | `services::encode_loop` | 1 per encoder session | implemented |
| Audio encoder | `services::audio_encode_hub` running `services::encode_loop` (`openrecord-audio-encode-<source>`) | 1 per shared audio stream (per recorded track today) | implemented |
| Output fan-out | `services::audio_encode_hub` (`openrecord-audio-fanout-<source>`) for audio | 1 per encoded audio stream | implemented for audio; video planned |
| Audio gate | `services::recording_audio` (`openrecord-audio-gate`): reads every recorded track's tap and trims it to the video's first and last frame | 1 per recording with audio | implemented |
| Muxer / recorder | `services::mux_loop` driving a muxing adapter, or `services::multitrack_mux` when the recording has audio tracks; also syncs checkpoints and writes the recovery journal | 1 per recording output | implemented |
| Network destination | streaming adapter | 1 per destination | planned |
| Audio device thread | `openrecord-audio-devices` (WASAPI: `openrecord-wasapi-loopback` / `-capture`, MMCSS "Pro Audio"), owning the stream's COM objects | 1 per open stream | implemented on Windows; CoreAudio and PipeWire planned |
| Audio device notifications | `openrecord-audio-devices` (`openrecord-audio-notify`, owns the registered `IMMNotificationClient`) | 1 per subscription | implemented on Windows |
| Audio mixer | `openrecord-audio` (`openrecord-audio-mixer`, MMCSS "Pro Audio"), one 480-frame block per 10 ms deadline | 1 per engine | implemented |
| Audio control | `openrecord-audio` (`openrecord-audio-control`): device events, (re)opening streams, plans, routing graph compilation, retired objects, logs | 1 per engine | implemented |
| Audio tap pump | `openrecord-audio` (`openrecord-audio-taps`): tap rings → `CapturedAudioFrame` channels | 1 per engine | implemented |
| Background I/O | storage and recovery adapters | small pool | planned |

## Channels between stages

| From → to | Channel | Capacity | When full | Status |
|---|---|---|---|---|
| Capture → canvas (or encoder for audio) | bounded `crossbeam_channel` per session | 3 video / 8 audio by default | producer drops the **new** frame and reports it on the next accepted frame | implemented |
| Canvas → encoder | bounded | 4 | new frames: the canvas **blocks**, waking on cancellation; repeats: `try_send`, skipped and counted | implemented |
| Capture → orchestration (events) | bounded per session | 8 | event discarded (best effort) | implemented |
| Encoder → fan-out | bounded | set by the caller (16 in the audio hub) | encoder **blocks**, waking on cancellation; packets are never dropped | implemented |
| Fan-out → destination | bounded per destination | per destination | video: drop until the next keyframe for that destination only (planned); audio (`Delivery::Lossy`): the packet is dropped for that subscriber only and counted | audio implemented, video planned |
| Fan-out → recorder | bounded per subscriber | `AudioRecordingPlan::packet_queue_capacity` (64) for audio | audio (`Delivery::Reliable`): the fan-out **blocks** until there is room; if the recorder goes away the send fails and the subscriber is removed. Failing the recording after a timeout is still planned | implemented for audio |
| Video encode thread → audio gate (timeline) | three atomics (origin, progress, end) and a one-slot wake channel | 1 wake-up | `try_send`: a pending wake-up already covers the news; the video thread never waits | implemented |
| Tap pump → audio gate | the tap's channel (row above) | `TapConfig::queue_blocks` | as the tap pump row | implemented |
| Audio gate (hold) | per-track `VecDeque` inside the gate, audio waiting for the video | `hold_blocks` (1000 blocks, 10 s) | before the first video frame the oldest block is dropped; after it the oldest block is forwarded ahead of the video; both counted | implemented |
| Audio gate → audio encoder | bounded `crossbeam_channel` per track | `encoder_queue_blocks` (50 blocks) | gate **blocks**, waking on cancellation | implemented |
| Track queues → multitrack mux loop | one bounded queue per track (video: `packet_queue_capacity`; audio: the fan-out queue above) | as each row | the mux loop selects over all of them and writes whichever is ready | implemented |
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
   exit with `InputClosed`. The video encode loop's flush publishes the
   end of the last frame.
4. The audio gate forwards every track up to that end, cuts there and
   closes the audio encoders' inputs; the audio encode loops flush and
   their fan-out threads close the packet queues.
5. Muxers finalize their outputs once every track's queue has closed,
   sync them unless the policy is `Never`, and write the final journal
   record.
6. Join every thread.

Abort: cancel every token, then join. Encoders are not flushed; the
muxer still finishes and checkpoints what it holds, but writes no final
record, so the recording is reported as interrupted (ADR-0013).
