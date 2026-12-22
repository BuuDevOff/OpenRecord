# ADR-0061: Media pipeline: canvases, scene compositor and output fan-out

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1d.2b (GPU scene compositor and fan-out to
  several muxers and destinations), 8.1b (file splitting, canvas
  selection), the 15-second replay buffer of section 8, 11.4 (preview);
  ADR-0005 (encoder ports), ADR-0007 (media clock and encode loop),
  ADR-0011 (recording pipeline), ADR-0012 (constant-rate canvas),
  ADR-0013 (checkpoints and recovery journal), ADR-0017 (GPU texture
  interop), ADR-0018 (NVENC), ADR-0020 (A/V sync), ADR-0022 (multitrack
  audio encoding), and the proposed ADR-0023 (stream outputs and
  fan-out), ADR-0026 (scene model and render list), ADR-0027 (record
  control) and ADR-0028 (program preview); ADR-0030 (GPU program
  preview, proposed) and ADR-0034 (preview exposure, proposed), both
  merged after this ADR was written; ADR-0060 (graphics backend per platform), ADR-0062
  (hardware encoder backends).
- **Supersedes / superseded by:** none. This ADR builds on proposed
  ADR-0023, ADR-0026 and ADR-0028; if one of them changes before it is
  accepted, the matching section here changes with it.
- **Amended by:** ADR-0078 (studio mode, which section 4 left out);
  ADR-0089 (if accepted, the replay ring of section 6 becomes one reader
  of a shared packet store).

## Context

Today one recording is one chain (ADR-0011, ADR-0012, ADR-0017,
ADR-0018): a capture session feeds the recording canvas through a
bounded queue of 3 that drops the newest frame; the canvas paces frames
onto a constant-rate grid and converts each one (`CpuConverter`, or
`D3d11Compositor`'s fit path on Windows); a queue of 4 carries frames to
the encode loop (new frames block, repeats use `try_send`); the encode
loop feeds a muxer. Audio already fans out: `AudioEncodeHub` (ADR-0022)
runs one encoder per `AudioStreamKey` and hands its packets to
`Delivery::Reliable` subscribers (recordings, blocking) and
`Delivery::Lossy` ones (destinations, dropping).

What is missing, and what `TASK.md` 2.1d.2b asks for:

- **Scenes on the program path.** `D3d11Compositor::compose(scene,
  sources, pts)` exists, but the canvas only uses the fit path; the
  domain's `render_list` (ADR-0026) is consumed only by the preview
  (ADR-0028), which opens its own captures.
- **Several canvases.** The domain has `Canvas { mode: Pc | Mobile |
  Square | Custom, size, frame_rate }`, but a pipeline runs one.
- **Video fan-out.** One video encoder feeds one muxer. Recording while
  streaming, several destinations, the replay buffer and split files all
  need one encode shared by several consumers, with the failure of one
  never stopping the others.

`docs/architecture/threading.md` lists the matching rows as planned:
the compositor ("a thread ticking all canvases is planned"), the video
output fan-out, the network destination, the fan-out to destinations
("drop until the next keyframe … planned") and to recorders ("failing
the recording after a timeout is still planned").

Work merged after this ADR was written, which it is not written against:
on 2026-12-13 the branch
`wf/encoding-output` (tip `c747743`) adds a pacing mode to the canvas,
`PacingMode::OnArrival`, which presents a frame in the call that
delivers it and which recording picks for the `ZeroLatency` and
`LowLatency` encoder modes (`f095622`, next to today's behaviour,
`NewestInSlot`), copies each NVENC packet once into a reusable arena
(`dcad1c0`), and times each frame from feed to packet (`c747743`).
Section 3's slot rule and the packet row of section 11 describe the
code without that work; they are reconciled with it when it merges.

Numbers this ADR relies on, each with its source:

- GPU compose of four layers at 1920×1080: 201 µs plus 86.3 µs for
  NV12; at 3440×1440: 446 + 195 µs; CPU submit 40 to 70 µs (ADR-0017).
- NVENC H.264 at 1080p60: 59.1 to 60.0 frames per second encoded, 0
  dropped, latency p95 under 10 ms, process CPU 1 to 4 % (ADR-0018,
  `docs/benchmarks.md`).
- Checkpoint sync: 1.8 to 2.4 ms mean (`docs/benchmarks.md`).
- The NV12 output pool: `DEFAULT_OUTPUT_TEXTURES` = queue 4 + last
  frame 1 + inside the encoder 2 + rendering 1 + spare 1 = 9, at most
  `MAX_OUTPUT_TEXTURES` = 16 alive; when all are held, rendering fails
  and the recording stops (`crates/compositor/src/d3d11.rs`, ADR-0017).

## Decision

### 1. The graph

One `MediaPipeline` use case in `crates/application` owns, for one
graphics device (ADR-0060):

```text
capture hub ──► canvas (one per active canvas, own thread)
  one session        │ compose once per tick, one NV12 pass per output size
  per source key     ├──► encoder session (one per distinct profile, own thread)
                     │        │ inline fan-out
                     │        ├──► reliable subscribers: muxers, split files
                     │        ├──► replay ring (in memory)
                     │        └──► lossy lanes: destinations (ADR-0023)
                     └──► preview pass (when the preview is shown)
```

Audio keeps its own graph (ADR-0022); section 8 says how outputs join
the two.

### 2. Capture shared by every canvas

- The capture hub keeps one capture session per source key, counted by
  reference: it opens when the first canvas (or the standalone preview
  of ADR-0028) needs the source and closes when the last one lets go.
- Each consumer gets a latest-frame slot per source instead of a queue:
  a new frame replaces the previous one, which is released and counted
  as superseded, not as lost. Frames are shared handles (ADR-0017,
  ADR-0060), so this is a reference count, never a copy.
- Each consumer holds at most two frames per source (the one in its
  slot and the one it is drawing). The capture pool must hold `2K + 1`
  textures for `K` consumers; today's Windows default (`frame queue 3 +
  3` = 6, growing to 12) covers `K` up to 5. Above that the hub grows the
  pool or refuses the configuration before it starts.

### 3. Canvases: one thread each, constant rate, compose once

- Each active canvas runs its own thread with the pacer of ADR-0012 at
  its own frame rate. The planned single thread ticking every canvas is
  dropped: canvases may run at different rates, and the GPU work per
  tick is a fraction of a millisecond (Context), so one thread per
  canvas costs little and keeps one canvas's deadline from depending on
  another's. Device access stays serialized by `ContextGuard`
  (ADR-0017).
- On each slot the canvas reads the scene service's revision; when it
  changed it rebuilds `render_list(collection, scene, canvas.size,
  size_of)` (ADR-0026) and maps it to the compositor's `Scene` with the
  same mapping the preview uses (ADR-0028). It then takes the newest
  frame of every source whose timestamp falls before the slot's end and
  calls `compose`. A 60 fps source on a 60 fps canvas therefore lands
  one frame per slot; the latency this adds (up to one frame) is
  measured in S-04.
- The canvas composes once per tick into its intermediate target, then
  runs one NV12 pass per distinct output size that its sessions need.
  This needs a compositor method returning several frames from one
  compose. It is additive to `ports/compositor.rs`, which `crates/ui`
  does not use; the frozen `ports/program.rs` imports that file's
  `Scene` and `CompositorError`, which the addition leaves unchanged.
  Section 10 lists it.
- A source that ends is removed from the composition and reported; the
  canvas keeps its pace (ADR-0012 repeats) instead of ending the
  outputs.
- Mobile (9:16), PC (16:9) and custom canvases each have their own
  render list from the same scene; nothing is cropped from another
  canvas's output.

### 4. Preview and program

- The program of a canvas is what its outputs receive.
- While a program canvas runs, the preview is derived from it: the
  canvas adds a preview-size BGRA pass from its intermediate target into
  a ring of three staging textures, at most 30 times a second
  (ADR-0028) and only while the preview can be seen (ADR-0034); the
  preview thread maps them one frame later, so the canvas never waits on
  a readback (ADR-0030's pipelined readback). On macOS the pass writes a
  full-range surface instead (ADR-0060).
- When no output runs, `ProgramPreviewService` composes on its own as
  ADR-0028 decided.
- A studio mode, where the preview shows another scene than the
  program, would be a second compose of that scene; it is out of scope.

### 5. Encoder sessions: one per distinct profile

- An encoder profile is the tuple (canvas, codec, output size, rate
  control, GOP, latency mode, quality preset, backend). Outputs with
  equal profiles share one session; each distinct profile gets its own.
  Recording at constant quality and streaming at 6,000 kb/s from the
  same canvas are two sessions; three destinations with the same
  settings are one.
- Each session has its own canvas-to-encoder queue of 4 (ADR-0012) and
  its own encode thread (ADR-0007).
- **Back-pressure by class.** A session with at least one reliable
  subscriber keeps ADR-0012's rule: for new frames the canvas blocks,
  waking on cancellation. A session whose subscribers are all lossy
  never blocks the canvas: when its queue is full, the oldest queued
  frame is released and the new one takes its place, counted for that
  session only. A slow stream encoder therefore never slows a recording,
  and what it does encode stays recent.
- **Bounded wait on a reliable session.** While the canvas blocks on one
  reliable session, its sibling sessions get no new frames. A single
  wait is bounded (proposed: 2 s, measured in S-04 and S-07); past it,
  that session fails as an encoder failure (section 9) and the canvas
  goes on with the others. An encoder that is merely slow, without
  hitting the bound, makes the canvas run at its pace; the statistics
  report it per session.
- **NV12 pool per output size.** Every session at one size reads the
  same texture for a given frame, so textures are shared, not
  multiplied. Reliable sessions advance together (the canvas waits for
  the slowest), so they hold one window of recent frames: queue depth
  `Q` (4) plus `H` textures held inside the encoder (2 for NVENC without
  B-frames, as ADR-0017 counts). A lossy-only session keeps recent
  frames in its queue (drop-oldest), but its encoder may still hold `H`
  older ones. So per output size:
  `kept = max(Q + H) + (sum of H over lossy-only sessions) + 3`
  (last frame, rendering, spare). One session gives 9, as today; a
  recording plus one stream at the same size gives 11; plus two streams,
  13. The pool may grow by the same margin as today (7 above the kept
  count) before rendering fails, as ADR-0017 decided; the fixed maximum
  of 16 becomes that computed bound. An NV12 texture is `w × h × 1.5`
  bytes: 3,110,400 at 1920×1080 and 12,441,600 at 3840×2160, so a bound
  of 20 textures is 59.3 MiB at 1080p and 237.3 MiB at 4K. The plan
  checks the total of every pool against a memory budget before it
  starts; the budget rule is set with S-04 to S-07 measurements.
- An encoder that holds more inputs (B-frames, lookahead, or AMF's
  transcoding usage, which buffers three frames before its first output,
  ADR-0062) needs a larger `H`. Until the encoder port can report it
  (section 10), `H` is computed from the configuration: `2 +
  max_b_frames`, plus the backend's documented buffering.

### 6. Packet fan-out inside the encode thread

The video fan-out runs inline in the encode thread: every push below is
non-blocking, so a separate thread and the encoder-to-fan-out queue
(16 in the audio hub) would add a hop and nothing else.

- **Reliable subscribers** (a recording's muxer, the split-file writer):
  every packet, in order, never dropped. Each has a queue bounded by
  duration and bytes (proposed defaults: 10 s and 64 MiB, whichever
  comes first) that the encode thread appends to without blocking. The
  muxer thread (`mux_loop`, ADR-0011) drains it. A disk stall up to the
  bound is absorbed; checkpoint syncs cost 1.8 to 2.4 ms on average
  (`docs/benchmarks.md`). Beyond the bound the subscriber fails: its
  queue closes, the muxer finalizes what it holds (valid up to the last
  checkpoint, ADR-0013) and an error is reported. The encoder and every
  other output continue. This makes "reliable" mean: every packet or an
  explicit failure, never a silent gap and never a stall of the others.
- **Replay ring** (the 15-second replay buffer of `TASK.md` section 8):
  an in-memory subscriber bounded by duration (15 s by default) and by an
  explicit byte cap. It evicts whole GOPs from the front so it always
  starts on a keyframe; a push never blocks. At 12 Mb/s, 15 s is about
  22.5 MB. Saving takes a snapshot of the shared packets (reference
  counts only) and hands it to a short-lived writer thread running the
  normal muxer; the ring keeps filling meanwhile.
- **Split files**: a reliable subscriber whose muxer rolls to a new file
  at the first keyframe after the size or duration threshold. It does
  not request keyframes; the split lands within one GOP of the
  threshold.
- **Lossy lanes** (destinations): ADR-0023's `StreamSink` lanes, one
  worker thread per destination. Above 700 ms of queued video they drop
  disposable frames until the next keyframe, above 900 ms every queued
  non-key frame, and above 32 MiB they clear the queue and wait for a
  keyframe. A lane's push clones the packet (a reference count).
- **Joining late.** A subscriber that joins a running session (starting
  a recording while streaming) receives the session's codec
  configuration, discards packets until the next keyframe (counted as
  join delay, not loss) and raises a keyframe request.

### 7. Keyframe requests, merged

- Requests come from lanes (`wants_keyframe()`, ADR-0023) and from late
  joiners. Each sets one per-session flag.
- Before each `feed`, the encode thread checks the flag. It calls
  `request_keyframe` only if no keyframe has left the encoder since the
  flag was raised and the last forced keyframe is at least one second
  old. A scheduled keyframe that comes out first satisfies every pending
  request. N congested destinations therefore cost at most one extra
  keyframe per second per session; the interval is tuned in S-07.

### 8. Audio

- Audio stays on `AudioEncodeHub` (ADR-0022): one encoder per
  `AudioStreamKey`, the same deduplication rule as video profiles.
  A destination with its own mix uses
  `AudioRoutingService::destination_tap(DestinationId)`; otherwise it
  shares the program mix.
- An output is one video subscription plus its audio subscriptions,
  joined and left together. Start and end alignment stays with the audio
  gate (ADR-0020 and `threading.md`).
- The audio hub's reliable delivery blocks the fan-out when a recorder
  is full (ADR-0022, accepted). Moving it to the bounded, non-blocking
  backlog of section 6 would need a new ADR revisiting ADR-0022; it is
  recommended, not decided here.

### 9. Timestamps, failures and idle outputs

- **Timestamp checks**, in the inline fan-out, per session: decode
  timestamps strictly increase, presentation timestamps are not before
  decode timestamps, and every subscriber's first packet is a keyframe.
  A violation is an encoder fault and is handled as an encoder failure:
  a muxer must never receive a decode timestamp that goes backwards.
  Video timestamps stay in canvas frame-rate ticks; muxers and lanes
  rescale (`Timestamp::rescale`).
- **Failure isolation**:

| What fails | What stops | What continues |
| --- | --- | --- |
| A muxer (I/O error, disk full) or its backlog bound | that output; its file is finalized | every other output and the encoder |
| A destination | that lane (ADR-0023 reconnects or ends it) | everything else |
| An encoder session (`BackendError`, timestamp fault, closed device) | every output of that session: muxers finalize, destinations end with an error; the replay ring keeps what it has and can still be saved | other sessions and canvases |
| `EncoderBusy` | nothing: drain, retry once, then skip the frame and count it (ADR-0007) | everything |
| A canvas (compositor error, pool exhausted) | that canvas's sessions, as above | other canvases |
| The device (ADR-0060) | every session and canvas on it | the process; audio-only outputs |

- No output silently moves to another encoder backend during a
  recording or a stream; fallback happens only when a session opens
  (ADR-0062). Restarting a failed output is a user action until a later
  ADR adds automatic restarts for streams.
- **Idle work is not done.** A canvas thread runs only while a session
  or a shown preview needs it; a session exists only while it has a
  subscriber (an enabled replay ring counts); a capture session exists
  only while a canvas or the standalone preview uses its source.

### 10. Changes to frozen ports: proposals only

Nothing here edits `ports/encoding.rs`, `ports/muxing.rs`,
`ports/program.rs` or anything `crates/ui` uses. These are proposals
for the owner:

- `EncodedPacket` has no disposable (non-reference) flag, so ADR-0023's
  disposable drop level does nothing yet. Proposal: add
  `disposable: bool`, set by backends that know it.
- The encoder port cannot say how many input frames it holds. Proposal:
  a `max_inputs_held()` on `VideoEncoder` for pool sizing (section 5).
- `PreviewRenderer` (in `ports/program.rs`) returns a new `Vec<u8>` per
  frame. Proposal: a variant that writes into a buffer the caller owns.
- Packets are Annex B; every MP4 muxer rewrites them to length prefixes
  (ADR-0018) and so does every RTMP connection (ADR-0023). If S-07 shows
  that rewrite to matter, a proposal would carry a length-prefixed form
  made once per session.

The compositor change of section 3 (several outputs from one compose)
is additive to `ports/compositor.rs` and changes nothing the frozen
ports use.

### 11. Threads, queues and copies

Threads per scenario of `docs/benchmarks.md`, video side (audio threads
as ADR-0019 and ADR-0022):

| Scenario | Capture | Canvas | Encode (with inline fan-out) | Muxer | Destination |
| --- | --- | --- | --- | --- | --- |
| S-02 record 1080p60 | 1 | 1 | 1 | 1 | 0 |
| S-03 record and stream, two profiles | 1 | 1 | 2 | 1 | 1 |
| S-04 PC record and mobile stream | 1 shared | 2 | 2 | 1 | 1 |
| S-05, S-06 record 1440p60, 4K60 | 1 | 1 | 1 | 1 | 0 |
| S-07 three local sinks, one profile | 1 | 1 | 1 | 0 | 3 |

Queues on the video path:

| From → to | Capacity | When full |
| --- | --- | --- |
| Capture → each consumer | latest-frame slot per source | the older frame is released (superseded) |
| Canvas → session | 4 per session | reliable sessions: the canvas blocks, up to the bound of section 5; lossy-only: the oldest queued frame is released, counted |
| Session → reliable subscriber | 10 s and 64 MiB (proposed) | the subscriber fails; nothing else stops |
| Session → replay ring | 15 s and a byte cap | the oldest GOP is evicted |
| Session → destination lane | ADR-0023 (700 ms and 900 ms levels, 32 MiB) | disposable frames, then non-key frames, then the whole queue dropped for that lane |
| Canvas → preview | three staging textures | the preview skips a frame |

Copies and work per video frame on Windows, S-03 (two sessions):

| Step | Work | Copies |
| --- | --- | --- |
| Capture | one GPU copy into a pool texture (ADR-0017) | 1 GPU |
| Compose | one compose and one NV12 pass at one size: about 0.29 ms of GPU at 1080p with four layers, 40 to 70 µs CPU submit (ADR-0017) | 0 |
| Encode | each session reads the same NV12 texture (ADR-0018) | 0 |
| Packet | NVENC copies the bitstream into `Bytes` (ADR-0018) | 1 CPU per session, packet-sized |
| Fan-out | one reference count per subscriber | 0 |
| MP4 muxer | Annex B to length prefixes (ADR-0018) | 1 CPU per muxer |
| RTMP | Annex B to length prefixes (ADR-0023) | 1 CPU per connection |

### 12. Shutdown order

`threading.md`'s order, extended:

1. Stop the capture sessions; their slots close.
2. Each canvas presents its pending frame and closes its session queues.
3. Each encode loop drains its queue, flushes its encoder, delivers the
   tail through the inline fan-out and closes every subscriber with
   end-of-stream.
4. The audio gate and audio hub finish as `threading.md` steps 4.
5. Muxers finalize, sync per policy and write the final journal record
   (ADR-0013); a replay save in progress completes; destinations send
   their tail and close within ADR-0023's limits.
6. Join every thread.

Stopping one output while others run unsubscribes it at the current
packet; when it was a session's last subscriber, the session closes;
when the canvas has no session left and no shown preview, its thread
stops. Abort is unchanged: cancel every token, then join.

### 13. `threading.md` rows this revises (not edited here)

Compositor (one thread per active canvas; the shared ticking thread is
dropped), Encoder (inline video fan-out), Output fan-out (video inline,
no thread), Network destination (ADR-0023), Encoder → fan-out (none for
video), Fan-out → destination (video lanes of ADR-0023), Fan-out →
recorder (video: bounded non-blocking backlog, then the recorder fails),
new rows for capture → consumer slots, canvas → session, the replay ring
and canvas → preview, the sentence of the Time section about NV12
textures reaching the encoder, and the Shutdown order above. The
integrator updates `threading.md` when this ADR is accepted.

### 14. Implementation steps: the scene in Record and Go Live

Today Record and Go Live share one program pipeline on NVENC (ADR-0090)
whose source is the primary display; the scene is only previewed. The
first slices put the active scene there without changing a frozen port
or the program pipeline. Each lands on its own with the full gate and
CI.

1. **A compose port.** `SceneComposer` in `ports/compositor.rs`, beside
   `FrameConverter`: the canvas it renders, `compose(scene, sources,
   pts)` returning one frame, and the storage of that frame (the
   `output_storage` of ADR-0017). Adapters: `CpuSceneCompositor` and
   `D3d11Compositor`, which already have the method. One output per
   compose; the several-outputs method of section 3 comes with a second
   canvas. Test: the same scene through both adapters (WARP in CI)
   within the tolerance of ADR-0017.
2. **A program canvas.** A service with one thread at the canvas rate
   (the pacer of ADR-0012) that follows the active scene as the preview
   does (ADR-0028: the same render list, the same layer mapping, the
   same input handling, shared rather than copied) and composes on
   every slot, so a still scene gives a frame per slot, stamped with the
   media clock when it is composed, and the program needs no
   `repeat_after`. The first frame waits, two seconds at most, until
   every source of the scene has a frame or is known not to be drawn, so
   a recording or a stream never opens on a picture still missing its
   sources (the pipeline has no first-frame timeout to race). It is offered to the
   program pipeline as a `VideoCapturePort` whose one session yields the
   composed frames, so pause, the audio gate's origin, a stream's
   keyframe on join and every other rule keyed on capture timestamps
   apply unchanged. The frames are already in the encoder's format, so
   the pipeline's converter hands them on (`CanvasFrames`). Acceptance:
   a recording on the program pipeline with the canvas as its source
   gets the canvas's frames, starts on a keyframe and leaves its pause
   out (the `program_output` tests feed frames by hand and stay as they
   are); the `program_live` hardware test of step 3 runs over the
   canvas.
3. **Wiring on NVENC.** The canvas composes with `D3d11Compositor` on
   the NVENC device and the program's converter passes its NV12 frames
   through, with no readback. rav1e keeps display capture until a CPU
   compose at canvas size is measured. Record's setup line names the
   scene it records.
4. **What these slices leave.** The capture hub of section 2 is not
   built yet: the canvas opens its own capture of a source the preview
   also shows, as Record's display capture does today beside the
   preview. Its cost is measured in the hardware run of step 3, on an
   idle GPU. The preview derived from the program (section 4) comes
   after the hub.

While there is no active scene, or the active scene holds no item (a
new installation has no scene at all), the program keeps capturing the
primary display, as before this ADR; the choice is made each time the
pipeline starts. An active scene with items is composed even when none
of them can be drawn (a window that is not open, a video device or a
text, `TASK.md` 5.2a): it records and streams the background, since
the scene may be fixed while it runs, and the note under Record says
so. This changes what Record captures and goes in the changelog and
the owner's manual test list.

## Options considered

### Option A: one session per distinct profile, inline non-blocking fan-out (chosen)

- Pros: one encode per distinct output; failure of a consumer never
  stalls the others; no fan-out thread; the replay buffer costs only
  packet memory.
- Cons: a reliable consumer slower than real time for longer than its
  bound fails instead of slowing the recording down; memory per backlog
  up to its bound.
- License: no new dependency.

### Option B: blocking reliable subscribers, as the audio hub does

- Pros: no backlog memory; matches ADR-0022.
- Cons: one slow disk stalls the encoder and, through it, every stream
  of that session; ADR-0023's isolation is lost.
- License: no new dependency.

### Option C: one encoder per output

- Pros: simplest; outputs fully independent.
- Cons: the same frame encoded several times; hardware session limits
  are reached sooner (ADR-0062); more GPU and power for identical bytes.
- License: no new dependency.

### Option D: one thread ticking every canvas

- Pros: fewer threads.
- Cons: canvases at different rates share one deadline; a slow compose
  delays every canvas.
- License: no new dependency.

## Consequences

- Positive: recording, streaming, replay and split files share encodes;
  every failure stays local; idle canvases and sessions cost nothing.
- Negative: NV12 pool sizes grow with sessions and must be budgeted;
  reliable backlogs use memory; scenes add up to one frame of latency on
  the program path.
- Risks: the compositor's several-outputs method and the pool budget
  are new code on the measured path; the audio hub keeps a blocking
  reliable path until ADR-0022 is revisited; a reliable encoder that is
  slow but under the wait bound slows every session of its canvas (it
  is reported, not isolated).
- Follow-ups: the compositor method of section 3; the four port
  proposals of section 10; `threading.md` rows of section 13; an ADR
  revisiting ADR-0022's blocking reliable delivery; tests below.

### Measurement plan

Each run reports per-canvas compose time, per-session encode time,
packets per subscriber, backlog high-water marks, frames and packets
dropped by reason, bytes copied per stage and CPU per thread.

- S-02 baseline (exists):
  `OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1`;
  compare with 59.1 to 60.0 fps, 0 dropped, p95 under 10 ms (ADR-0018).
- Compositor passes (exists):
  `cargo test --release -p openrecord-compositor --test d3d11_measure -- --ignored --nocapture`;
  extended with several NV12 passes from one compose.
- S-03, S-04 and S-07: live tests with a local RTMP sink, two canvases,
  and three sinks; to be written (`*_live`, `--ignored`, same harness as
  `gpu_recording_live`).
- S-05 and S-06: `gpu_recording_live` at 2560×1440 and 3840×2160; the
  size parameter is to be added.
- Failure isolation: a muxer whose writes stall past the backlog bound
  while a lane keeps streaming; an encoder killed mid-run; both must end
  only their own outputs.

## Compliance and license notes

This is analysis for the owner, not legal advice. This ADR adds no
dependency and no codec; it changes how existing components are wired.
Codec patent questions for the formats these outputs carry are in
[codec patents and redistribution](../licensing/codec-patents-and-redistribution.md).
Nothing here changes the project licence.

## References

- `docs/architecture/threading.md`, `docs/benchmarks.md`.
- `crates/compositor/src/d3d11.rs` (`DEFAULT_OUTPUT_TEXTURES`,
  `MAX_OUTPUT_TEXTURES`, `compose`), `crates/application/src/services/`
  (`canvas_loop.rs`, `recording.rs` for `CANVAS_QUEUE_CAPACITY`,
  `streaming.rs` for `StreamSink`, `audio_encode_hub.rs`,
  `destination_audio_sync.rs`), `crates/domain/src/scene/render.rs`,
  `crates/domain/src/canvas.rs`, read on branch
  `wf/research-architecture` on 2026-12-13.
- ADR-0030 on branch `feat/gpu-preview` and ADR-0034 on branch
  `feat/preview-exposure`, read with `git show` on 2026-12-13.
- `git log main..wf/encoding-output` on 2026-12-13: commits `9b7b473`,
  `f095622`, `dcad1c0` and `c747743`, read from their commit messages,
  and `git grep` of `PacingMode` on that branch.
