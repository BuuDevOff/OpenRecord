# ADR-0072: Go Live on the program shared with the recording

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.4a (stream service), 9.5a (Production
  channels), 9.6a (local direct fan-out), 9.7a (per-destination
  isolation, and the recording kept whole); ADR-0011 (recording
  pipeline), ADR-0012 (constant-rate canvas), ADR-0014 (destinations and
  the platform catalog), ADR-0018 (NVENC), ADR-0023 (stream outputs and
  fan-out), ADR-0027 (Record control), and the proposed ADR-0061 (media
  pipeline and output fan-out), whose sections 6 and 7 this ADR
  implements in part and departs from where said.
- **Code:** `crates/application/src/services/program_output.rs`
  (`ProgramPipeline`, `ProgramOutputs`, `ProgramLauncher`),
  `crates/application/src/services/live.rs` (`LiveService`),
  `crates/application/src/ports/live.rs` (`GoLive`),
  `crates/application/src/services/streaming.rs`
  (`StreamingService::start_gated`, `StreamSession::retry`),
  `apps/desktop/src/recording/` (`WindowsProgram`),
  `crates/ui/src/views/production/` (`live.rs`, `controls.rs`,
  `transport.rs`, `channels.rs`, `stream_status.rs`).
- **Supersedes / superseded by:** none.
- **Amended by:** ADR-0090 (if accepted, section 4: while a stream runs,
  the encoder uses the stream's rate).

## Context

Before this change the Record control ran one chain per recording:
capture, canvas, encoder and muxer, started by `Recording::start`
(ADR-0011, ADR-0027). The stream service (ADR-0023) existed, with one
lane and one worker per destination and a `push` that never waits, but
nothing fed it: the composition root built it and left it idle, and Go
Live was disabled by a constant.

Going live must:

- capture the program as Record does (NVENC H.264 on an NVIDIA GPU, the
  software path otherwise) and encode it once for every destination;
- share that capture and that encoder with a recording running at the
  same time, in either order;
- never cost the recording a frame, nor delay one, because a destination
  is slow, congested or failing (`TASK.md` 9.7a).

## Decision

### 1. One program pipeline, outputs attached to it

`ProgramPipeline` runs the recording's chain up to the encoder: capture,
the constant-rate canvas (ADR-0012), the encode loop (ADR-0007) and a
bounded packet queue, then a fan-out thread (`openrecord-fanout`).
`ProgramOutputs` keeps at most one pipeline and attaches a recording
(its own muxer thread and bounded queue) and a stream (a `StreamSink`)
to it. The first output started launches the pipeline through the
`ProgramLauncher` port; the last one stopped stops it. One lock
serialises the starts and stops; the fan-out reads the attached outputs
under a separate lock held only to push and to take the recording's
packet.

The Windows composition root implements `ProgramLauncher`
(`WindowsProgram`): the primary display through Windows.Graphics.Capture,
the Direct3D 11 compositor and NVENC H.264 at 1920×1080 when an NVIDIA
GPU offers it, the CPU converter and rav1e AV1 at 640×360 otherwise,
30 fps, a GOP of 60. The Record control's launcher (`WindowsLauncher`)
creates the file and its journal as before, then attaches a recording
to `ProgramOutputs`. Go Live (`LiveService`) attaches a stream.

### 2. The fan-out: the stream first, never waiting; the recording blocking

For each packet the fan-out thread:

1. offers it to the stream with `StreamSink::push`, which clones a
   reference count and never waits (ADR-0023); then reads
   `wants_keyframe()` and raises the pipeline's keyframe flag;
2. sends it to the recording's muxer through its bounded queue, blocking
   as a recording always did, with a cancel path.

So a stalled, congested or failed destination drops packets in its own
lane and the recording still receives every packet, in order. The
reverse does not hold: a muxer that stalls (a slow disk) holds the
fan-out and therefore the stream, as it held the encoder before.

This departs from ADR-0061 section 6, which fans out inline in the
encode thread and gives reliable subscribers a non-blocking queue
bounded by duration and bytes. The separate thread keeps the encode
loop as it is (its timing, its counters, its `frames_skipped_busy`)
and the recording's back-pressure exactly as before; the duration and
byte bounds of ADR-0061 remain a later step.

### 3. Joining late, and keyframe requests

An output that joins a running pipeline raises the keyframe flag. A
recording that joins discards packets until the next keyframe (counted
as `joined_after`, not as loss) and rebases its timestamps so its file
starts at zero. A stream's lanes wait for a keyframe on their own
(ADR-0023). The encode loop's session wrapper (`OnRequest`) swaps the
flag before each frame and calls `request_keyframe` when it was set, so
any number of requests between two frames cost one keyframe. The
one-second floor between forced keyframes of ADR-0061 section 7 is not
implemented yet: a lane that keeps dropping keeps asking.

### 4. Rate control: the output that starts the pipeline picks it

`ProgramRate` is chosen by the output that launches the pipeline:

- a recording: constant quality, as recordings always had (NVENC CQ 23,
  rav1e quality 40);
- a stream: NVENC constant bitrate at 6000 kbps with a one-second
  buffer, or the lowest video limit the catalog documents for the
  enabled destinations' platforms if that is lower (Twitch 6000, Kick
  8000, YouTube 50000); rav1e, which has no constant-bitrate mode, a
  capped average of 1000 kbps, or that limit if lower.

An output that joins takes the encoder as it is: a stream that joins a
recording gets constant quality with no bitrate bound, and a recording
that joins a stream gets the stream's bitrate. Reconfiguring a running
encoder, or a second encoder session per profile (ADR-0061 section 5),
is left for later.

### 5. Codecs per destination

The platform catalog (ADR-0014) documents H.264 for the platforms that
name a codec and no other codec for any platform. So H.264 goes to every
destination, and any other codec (the software path's AV1, over the
transport's Enhanced RTMP) goes only to a custom server, whose owner
decides what it takes. `StreamingService::start_gated` takes a gate that
refuses a destination for the stream's layout before any network I/O;
`LiveService` passes `platform_gate`, so such a destination starts as
`LinkStatus::Failed` with `StreamFailure::UnsupportedCodec` while the
others stream. On a computer without NVENC, Go Live therefore streams
only to custom servers.

### 6. Video only

The app runs no audio engine yet, so the stream's layout has no audio
track. The recording is video only as before.

### 7. The Go Live port and control

`GoLive` (`status`, `start`, `stop`) is what the views see. `start`
resolves the enabled destinations through the destination service,
refuses with "Turn on a channel first." when none is on, and returns how
many were started; a failure is kept as the status's `problem` until the
next start or stop. The Production view reads the status with each
resource sample, beside the recorder's, and runs start and stop on the
background executor. The button reads "End Live" while live and
"Starting…" or "Ending…" while a call runs. Ending the stream asks
nothing.

Go Live can start only with a channel switched on. With every channel
off, its reason (tooltip, accessible description, status line) is "Turn
on a channel first.", ahead of "Checking the stream…" and of the port's
"not available" reason: it is the one the user can act on from the
Production tab. With a channel on, those reasons show as before.

### 8. Stopping

Ending the stream detaches it, stops the pipeline if no recording is
attached, then drains the destinations for at most the stream service's
2 s. A destination still stalled at that point is aborted, so ending the
stream takes the full 2 s in that case. Closing the window ends the
stream before it stops the recording.

### 9. Live status per channel, and retrying one channel

The stream service already reports each destination's status
(`StreamStatusPort`, ADR-0023). The views now read it
(`UiServices::stream_status`; the composition root passes the stream
service) with each resource sample, about once a second while the tab is
shown, beside the Go Live status, and once more after a start, a stop or
a retry returns.

- **Per channel** (Channels panel): the second line of a row reads
  "Connecting · platform · protocol", "Live 12:04 · 6.2 Mbps",
  "Reconnecting (attempt n)", "Failed: <short reason>", "Stopping · …"
  or "Stopped · …"; a channel the stream does not carry reads "Offline".
  Each failure has a short label of at most 24 characters; its full
  sentence (`StreamFailure::message`) is the row's accessible
  description. The last stream's statuses stay on the rows after it
  ends, as the service keeps them (ADR-0023).
- **Time live**: `DestinationStatus::live_for`, how long the current
  connection has been publishing, taken from when the lane went live and
  read when the status is read. A reconnection counts again from zero.
  It comes from the port, not from a clock in the view, so it is right
  after the tab was hidden and tests can set it.
- **Beside Go Live**, while the stream runs or ends: a chip with the
  longest time live and the bitrate of all live channels; with none
  live, "Reconnecting (attempt n)" (the highest), "Connecting…",
  "Stopping…", or the failure. Its dot is red while a channel failed,
  amber while one is not live, lit otherwise; its accessible name counts
  the channels. Where the bar is short of room it shrinks with the
  status line, down to an ellipsis.
- **Retry**: a failed channel shows Retry while the stream runs (a Tab
  stop with the focus ring). `GoLive::retry(destination)` resolves the
  destination again (a key fixed in Settings is used), and
  `StreamSession::retry` applies the transport's checks and the platform
  gate again, then starts a new worker on the same lane, which connects
  from the beginning, as at the start of the stream. A refusal reads as
  the new reason without network I/O. The other destinations, the
  encoder and a recording are not touched, and the lane's counters go
  on. A second Retry before the first one's worker fails is refused, so
  a double press starts one worker. From a 1280 px window the chip is
  followed by a Retry for every failed channel; narrower, only the rows
  have it (a 1200 px bar overflowed by 1 px with it, in the headless
  test).
- **Workers and stopping**: workers are numbered per session and send
  their number when they end, on an unbounded channel, so a retried
  lane's earlier worker never cuts the graceful drain short; ended
  workers are joined on the next retry.
- **Drawing**: the rows, the header's count and every text of the panel
  and the chip are made when the list, a switch, a retry or a sample
  changes them, never while drawing (the view renders with every preview
  frame). The time live therefore moves once a second.

## Merged with audio in the app (ADR-0074)

This ADR was written on a branch where the app recorded video only. On
`main` the Record control had meanwhile gained the routed audio tracks
(ADR-0074), recorded through `AvLauncher` with a capture and an encoder
of its own and the audio gate that cuts every track to the picture.
`ProgramOutputs::start_recording` opens a video track only, so taking
this ADR's `WindowsLauncher` behind Record would have removed the sound
from every recording. The merge keeps both:

- Record uses `AvLauncher` (ADR-0074): the picture and the routed AAC
  tracks, as before.
- Go Live uses `ProgramOutputs` on `WindowsProgram`, as decided here.
- `WindowsLauncher` is removed from the app; recording on the program
  pipeline stays in `ProgramOutputs`, with its tests, for when its
  recordings take the audio tracks.

Until then, recording and streaming at the same time run two captures
and two encoders, and the first consequence below does not hold in the
app. Giving a recording on the program pipeline its audio tracks is
TASK 9.6b.

## Options considered

### Option A: a fan-out thread after the encode loop (chosen)

The encode loop and the recording's back-pressure stay as they were;
the stream is fed without waiting. One more thread and one more bounded
queue per pipeline.

### Option B: inline fan-out in the encode thread (ADR-0061 section 6)

No extra hop, but the recording's queue must become non-blocking and
bounded by duration and bytes first, with its failure path. Kept as the
target; it changes the encode loop, which this step did not need to.

### Option C: a second pipeline for the stream

Two captures and two encoders for the same picture: double the GPU and
encoder load, and NVENC session limits on consumer GPUs. Rejected.

## Consequences

- Recording and streaming together cost one capture and one encode in
  `ProgramOutputs`; in the app they cost two until 9.6b (see "Merged
  with audio in the app").
- A slow destination never stalls or thins the recording; tests prove it
  with a stalled lane (application) and a throttled loopback RTMP server
  (streaming crate), the recording keeping every frame.
- A slow disk still holds the stream, as it holds the encoder today.
- `dropped_disposable` stays at zero: no encoder marks packets
  disposable (ADR-0061 section 10), so congestion drops whole GOPs.
- A stream that joins a recording is not bitrate-bounded.
- Without NVENC only custom servers receive the stream.
- A failed channel can be retried alone, from its row or the bar; the
  user never has to end the stream on every channel to try again.
- The time live and the bitrate move once a second, with the samples,
  and only while the Production tab is shown.

## Verification

- `crates/application/src/services/program_output/tests.rs`: one
  capture and one encoder for a recording and a stream; a recording
  joining late starts at a keyframe from zero; a stalled destination
  never costs the recording a frame (healthy, stalled and refusing
  lanes); ending a stream still stalled takes at most the drain time.
- `crates/application/src/services/live/tests.rs`: the codec rule, the
  bitrate cap, no channel, no capture, streaming to the enabled
  destinations, AV1 only to a custom server.
- `crates/streaming/tests/live_pipeline.rs`: the program pipeline,
  `StreamingService` and `RtmpTransport` against three loopback servers
  (healthy, throttled then reading again, refusing) while recording.
- `crates/ui/src/views/production/`: the control's states, and a
  headless window where Go Live starts and ends the stream.
- `crates/application/src/services/streaming/tests.rs`: a retried
  destination goes live from a keyframe while the other never
  reconnects, and the stop takes less than the drain time; refusals on
  a retry; retries never pile up worker handles.
  `crates/application/src/services/live/tests.rs`: a channel whose key
  was added in Settings connects on Retry while the healthy channel and
  a recording keep every frame.
- `crates/ui/src/views/production/transport_tests.rs`: headless windows
  over a fake `StreamStatusPort` driven through every state, reading the
  drawn text from the accessibility tree; Retry on one channel and on
  the bar; the Tab order; Go Live's reason with every channel off; the
  bar's fit from 926 to 1440 px. `stream_status.rs`: the texts.
- Not verified here: a real display and NVENC feeding a loopback
  server, any real platform, and the panel on screen (no window was
  opened: tests run on GPUI's test platform).
