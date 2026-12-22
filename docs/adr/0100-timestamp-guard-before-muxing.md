# ADR-0100: Timestamp guard before muxing

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.6 (bounded packet fan-out and timestamp
  validation); ADR-0010 and ADR-0011 (the mux thread), ADR-0013
  (checkpoints and the recovery journal), ADR-0022 (several tracks in one
  container), ADR-0023 (failure reasons from fixed enums), ADR-0072 and
  ADR-0090 (the program pipeline and its fan-out).
- **Code:** `crates/application/src/services/mux_loop/timestamp_guard.rs`
  (`TimestampGuard`), `crates/application/src/services/mux_loop.rs` and
  `crates/application/src/services/multitrack_mux.rs` (the loops that
  run it).
- **Supersedes / superseded by:** none

## Context

Every container writer refuses a packet whose decode time does not
follow the last one of its track (`MuxError::InvalidPacket`), and both
mux loops stop at the first refused packet. One repeated or backward
timestamp from an encoder, a capture or a rebase therefore ended the
whole recording: the loop failed, the recording was marked failed and
nothing after that packet was written. Nothing counted or named such
packets before they reached the writer.

Encoders also emit packets whose presentation time precedes their
decode time only when they are broken, and a capture that stalls or a
clock that jumps leaves forward gaps that the writers accept silently.
Audio and video come from different clocks (sample counts and the
media clock), so they can come apart without any single track being
wrong.

The fan-out between the encoder and the outputs is already bounded:
the queue to a recording's muxer has `packet_queue_capacity` slots and
waits, and a stream's `StreamSink::push` never waits and each
destination drops its own packets (ADR-0023, ADR-0072). That part of
7.6 needs no new mechanism.

## Decision

A `TimestampGuard` checks every packet in both mux loops before it
reaches the writer and gives a verdict. Times are compared in
nanoseconds; a track is video when its packets carry a video codec.

1. **Rejected: left out of the file, counted and logged.**
   - The decode time does not strictly increase on its track.
   - The presentation time is before the decode time.
   - A timestamp cannot be read (zero time base, out of range).
   - After a rejected video packet, every video packet until the next
     keyframe, since it may reference the picture left out. A rejected
     audio packet stands alone.
2. **Reported: written, counted and logged.**
   - A forward step of one track's decode time beyond `max_gap`
     (default 2 s). The step becomes the track's new reference, so the
     packets after it are not rejected in a cascade.
   - An open audio track whose newest decode time is more than
     `max_drift` (default 5 s) from the video's, once both have
     started: one count per episode, until it comes back within the
     bound. A closed track no longer counts.
3. **Reasons come from a fixed enum** (`Anomaly`) with a fixed text, as
   ADR-0023 asks of failures: nothing from a packet's payload reaches a
   log. Each reason is logged the first time it happens on a track; the
   totals are logged once when the loop ends, and only when something
   was rejected or reported.
4. **The report is reachable without changing `MuxLoopReport`.**
   `run_mux_loop` and `run_multitrack_mux_loop` keep their signatures and
   run a guard with the default bounds. `run_guarded_mux_loop`,
   `run_guarded_multitrack_mux_loop` and their `spawn_` forms take the
   caller's guard; its `TimestampReportHandle` is clonable and readable
   after the loop's thread has ended.
5. **A rejected packet does not fail the recording.** The file stays
   decodable: the writer never sees a packet it would refuse, and video
   resumes at a keyframe.

The drift bound is several seconds because drift is measured on arrival
at the mux thread: a video encoder's lookahead and the bounded queue of
each track deliver tracks with some skew. It catches clocks that have
come apart, not lip sync; that is for 7.8b's A/V sync tests.

## Consequences

- An encoder or rebase bug that repeats a timestamp costs, at most, the
  pictures up to the next keyframe instead of the rest of the recording.
  The video then shows the last good picture for that span.
- A rejected video packet does not ask the encoder for a keyframe: the
  mux thread cannot reach the encoder. On the program pipeline the
  fan-out could, through the keyframe request it already has; that is
  left for a change to `program_output.rs`.
- The muxers compare decode times in their track's timescale after
  rounding. Two decode times a few nanoseconds apart can round to the
  same tick there and still be refused by the writer; the encoders in
  use step by whole frames or audio blocks, far above a tick.
- `ProgramRecordingReport` and `RecordingReport` do not show the
  counts yet: adding a field to `MuxLoopReport` would break the places
  that build one (`apps/desktop/src/recording/plan.rs` and
  `services/recording/split.rs`), owned elsewhere in this wave. A
  recording that wants them spawns its loop with a guard and keeps the
  handle.
- The split recording path (`services/recording/split.rs`) writes
  packets itself and is not guarded yet.

## Alternatives considered

- **Fail the recording, as before.** Simple and loud, but one bad packet
  loses everything after it, which is what crash-resistant recording
  (section 8) exists to avoid.
- **Fix the timestamps (nudge a repeated decode time forward).** Keeps
  every packet, but writes timestamps no encoder produced and can push
  a B-frame's decode time past its presentation time; a packet left out
  and counted is easier to reason about.
- **Reject forward jumps.** Every packet after a jump would be beyond
  the bound from the old reference, so the recording would silently
  lose everything after it.
- **A `ContainerWriter` decorator.** Same checks, but the loops would
  count rejected packets as written, and the decorator must be applied
  where each writer is opened, in files other changes in this wave own.
