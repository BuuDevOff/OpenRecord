# ADR-0234: One destination stopped and started while live

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9 ("independent destination activation,
  canvas assignment, codec/bitrate/FPS/audio profile, start/stop and
  connection status") and 9.4b; ADR-0023 (fan-out and failure
  isolation), ADR-0072 and ADR-0090 (Go Live on the program pipeline),
  ADR-0124 (encoder profiles and shared packets), ADR-0130 (the canvas
  set), ADR-0136 (a mix per destination), ADR-0178 (stream profiles per
  destination).
- **Code:** `crates/application/src/services/streaming/control.rs`
  (`StreamSession::stop_destination`, `StreamSession::start_destination`),
  `crates/application/src/services/streaming/lane.rs` and `queue.rs`
  (`reopen`), `crates/application/src/services/program_output/destination_control.rs`,
  `crates/application/src/services/live.rs`
  (`LiveService::stop_destination`, `start_destination`),
  `crates/application/src/ports/live.rs`
  (`GoLive::stop_destination`, `GoLive::start_destination`),
  `crates/ui/src/views/production/live.rs` (`on_air_switch`,
  `switch_alone`) and the channel switch in
  `crates/ui/src/views/production/mod.rs` (`toggle_channel`).
- **Supersedes / superseded by:** none.

## Context

A stream started for every enabled channel and ended for all of them at
once. While live, a channel could only be retried after it failed
(ADR-0072). Section 9 asks for each destination to be activated, started
and stopped on its own, with its own connection status, and 9.4b for
each to stream its own canvas, frame rate and audio profile.

The streaming session keeps one lane per destination: a bounded queue,
a status and a worker thread (ADR-0023). Closing a lane is how the whole
session stops: the worker sees it, drains what is queued, unpublishes and
ends. A closed lane never opened again, and the session's statuses are
the ones the UI shows on each channel's row.

## Decision

1. **A lane can be stopped alone.** `StreamSession::stop_destination`
   closes one lane as a whole stop would: a live connection sends what is
   queued and unpublishes within the session's drain time; a connection
   being made, or a wait before a reconnection, ends at once. The call
   waits for that lane's worker only, interrupts it past the deadline,
   joins it and forgets its handle, so a later stop of the whole session
   never joins it twice. The lane is then reopened offline: it takes
   packets again but drops them until a new worker connects it. The
   destination reads `LinkStatus::Stopped`; one that had failed reads
   stopped too, since the user turned it off. Stopping a stopped
   destination changes nothing.
2. **A stopped lane starts like a retry.** `StreamSession::start_destination`
   shares the body of `retry` (now `connect_again`): the destination is
   resolved again (key, server), the transport's checks and the gate run
   again, a refusal leaves it failed with the reason and no connection,
   and a new worker connects it from the beginning and asks for a
   keyframe when it goes live. It accepts a stopped or a failed
   destination; `retry` still accepts a failed one only, so a channel the
   user stopped is never connected again by a retry, nor by the bar's
   Retry of every failed channel.
3. **No new port variants.** `GoLive` gains two methods with default
   bodies, `stop_destination` and `start_destination`, which refuse with
   `ONE_CHANNEL_UNSUPPORTED`; `LiveError`, `LinkStatus` and
   `DestinationStatus` are unchanged. `LiveService` implements them over
   `ProgramOutputs::stop_stream_destination` and
   `start_stream_destination`; a start reads the destination's stream
   profile again and applies the same checks as a retry (ADR-0178). The
   refusals are sentences: the channel is already on (`ALREADY_ON`), the
   stream was not started for it and it joins at the next Go Live
   (`NOT_IN_STREAM`, also for every channel while the stream goes through
   a relay), or it could not be stopped (`STOP_ONE_FAILED`).
4. **The stream outlives its channels.** Stopping every channel leaves
   the stream live, with its pipeline and a recording running, so a
   channel can be started again; End Live ends it. Lanes are fixed at the
   start: a channel switched on while live that the stream was not
   started for joins at the next Go Live.
5. **The switch on the row is the control.** In Production, a channel's
   switch still saves whether it goes live with the next stream; while a
   stream runs, once that save succeeded, it also stops that channel
   alone (off) or starts it again (on), in the same background task, and
   the switch takes no other press until both returned. A save that
   fails puts the switch back and leaves the channel as it was in the
   stream. Production gains no new control, as `TASK.md` asks ("only
   linked channels, toggles and compact status").
6. **Canvas, frame rate and audio per destination stay as ADR-0178 left
   them.** The program pipeline still encodes one canvas at one rate and
   each mix at one bitrate. The plan, for a later change:
   - each stream lane gets a video variant, as it already has an audio
     map: the variant's encoder feeds only the lanes of that variant,
     behind a timestamp guard and a keyframe request of its own, and each
     lane's layout carries its variant's size, rate and codec record;
   - `ProgramLauncher` gains a provided method that opens an encode of
     another canvas (or of the program canvas at a lower rate) from the
     shared captures (ADR-0130), refusing by default as
     `RecordingLauncher::launch_selected` does, and the destinations of a
     variant the launcher refuses fail alone with a sentence;
   - a destination's audio profile becomes an encoded track keyed on its
     tap and its encoder settings (bitrate, channels) instead of the tap
     alone; a mono profile on a stereo mix needs a downmix the engine
     does not have, so it is refused until then.

## Options considered

- **A separate stop flag beside the lane's queue.** The worker would
  check two signals and the whole-session stop a third; reusing the
  close, then reopening the queue once the worker ended, keeps one path
  for both stops.
- **Return at once and let the worker drain on its own.** The call would
  not hold the outputs while a live connection drains, but nothing would
  bound the drain, and a start right after it would race the old worker.
- **A Stop and a Start button on each row.** Clearer to name, but it adds
  two controls per channel to Production, which is meant to show only the
  channels, their switches and their status.
- **A new `LiveError` variant per refusal.** The UI uses `LiveError`;
  sentences in `LiveError::Failed` say the same without changing the
  enum.

## Consequences

- A channel can leave and rejoin a running stream without touching the
  others, the encoder or a recording.
- A stop of one channel holds the program outputs' lock while that
  channel drains and its worker is joined: up to the streaming service's
  drain time (`StreamingConfig::DEFAULT.stop_drain`, 2 s, which the app
  uses), and longer only while a worker is blocked in name resolution
  (ADR-0023). A whole stop does not: it releases the lock before its
  destinations drain. Meanwhile a Record start or stop, End Live, a
  retry and `ProgramOutputs::stream_bitrate` wait; `stream_health` does
  not (it reads the last value).
- A switch flipped while live changes both the saved choice and the
  running stream; one flipped on for a channel the stream was not started
  for changes only the saved choice, and the log says why.

### Not done yet

- Each destination's canvas, frame rate and audio profile are still not
  streamed (point 6).
- A channel added or switched on while live cannot join the running
  stream.
- The production row says "Stopped" for a stopped channel; it does not
  say that the switch will start it again.

## Verification

- `crates/application/src/services/streaming/tests/one_destination.rs`,
  over the scripted transport: one destination stopped while the other
  stays live (unpublished, nothing sent after, never reconnected, not
  retried), started again on a new connection from a keyframe; a stop
  during a connection attempt and during a 30 s backoff returns at once;
  a failed destination stopped reads stopped, a refused start leaves it
  failed, then it connects; the whole stop after them joins nothing
  twice; a destination stopped while its send is blocked returns after
  the drain time, never unpublishes, and the other stays live.
- `crates/application/src/services/streaming/queue.rs`: a reopened queue
  drops what the stopped connection left and waits offline.
- `crates/streaming/tests/one_destination.rs`, through `RtmpTransport` to
  two in-process RTMP servers on the loopback: the stopped destination
  sends `FCUnpublish` and `deleteStream`, the other receives every frame
  on one connection, and the restarted one opens a second connection that
  starts at timestamp 0 with the metadata, both sequence headers and a
  keyframe.
- `crates/application/src/services/live/tests/one_channel.rs`, over the
  fake pipeline and transport: the channel stopped and started through
  `GoLive`, the keyframe asked of the encoder, the stream live with every
  channel stopped, the refusals, a failed channel started with its key
  read again.
- `crates/ui/src/views/production/transport_tests.rs`, a headless GPUI
  window over fake ports: the switch of a live channel is saved, then
  stops it, then starts it, the other channel untouched; while not live,
  the switch only saves.
- Not verified: against a real platform; in the app (the app wiring
  needs no change, since it hands `LiveService` to the UI as `GoLive`);
  the row's wording on screen.
