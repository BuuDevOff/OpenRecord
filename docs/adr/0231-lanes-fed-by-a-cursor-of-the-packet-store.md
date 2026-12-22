# ADR-0231: Lanes fed by a cursor of the packet store

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.4c (lanes fed by a cursor), 17.2d (the
  replay buffer on the store); ADR-0023 (stream output, lanes and the
  congestion policy), ADR-0089 § 5 (proposed), ADR-0212 (packet store),
  ADR-0213 (output timeline), ADR-0224 (leak guard, proposed), ADR-0121
  (replay buffer). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 5.2 and § 16.
- **Code:** `crates/application/src/services/delay_timeline/feed.rs`
  (`CursorFeed`, `FedLane`), `crates/application/src/services/streaming/cursor_lane.rs`
  (`CursorLane`, `StreamingService::start_fed`), the lane and worker
  changes in `crates/application/src/services/streaming/`; tests in
  `delay_timeline/feed/tests.rs`, `streaming/cursor_lane/tests.rs` and
  `crates/streaming/tests/delayed_lane.rs`.

## Context

A lane (ADR-0023) is one destination's queue and worker. Today every
lane of a stream session is fed by the fan-out with the encoder's
packets, and when a lane goes live, reconnects or clears its queue it
sets one flag shared by the session, which the fan-out turns into a
keyframe request to the live encoder. The specification (§ 16) lists
the two conflicts this has with a delayed destination:

- a delayed lane must start from stored content, so asking the live
  encoder for a keyframe neither helps nor is wanted: the next keyframe
  it would get is live content;
- the lane's queue refuses a decode time older than the last one it
  took, so the delayed stream must stay monotonic across every splice,
  including the splices a reconnect causes.

ADR-0213 built the output timeline that keeps DTS monotonic, and left
two duties to 17.4c: reading the audio frame that covers a splice when
it is stored before the keyframe, and ending the old segment's audio at
the cut.

## Decision

1. **A feed per lane, a stepper.** `CursorFeed` owns one cursor of the
   store, one `OutputTimeline` for the connection's epoch and one lane
   behind the `FedLane` trait (`push`, `wants_seek`). `pump(now)` does
   what is due at `now` on the caller's thread and never waits: no
   thread and no clock of its own, so the delay scheduler of 17.5 drives
   it and tests drive it with a simulated media clock. The trait is
   also the seam where the leak guard of ADR-0224 wraps the lane.
2. **Seek, do not ask.** A lane fed by a cursor raises its own seek
   flag when it goes live, reconnects or is resynced, instead of the
   session's keyframe flag. The feed answers by splicing at the latest
   keyframe of the connection's epoch captured at or before
   `now − delay` (ADR-0213's rule, through
   `PacketStore::keyframe_at_or_before`). The feed also seeks at its
   first pump and after an overrun. With no such keyframe it sends
   nothing and reports `NoKeyframe`, or `OtherEpochOnly` when only
   another epoch qualifies: never newer content.
3. **Release at the effective delay.** Each splice fixes the effective
   delay as `now − keyframe capture` (between the target and the target
   plus one GOP) and a record leaves once its capture time plus that
   delay is reached. A splice that goes back therefore never sends a
   burst: the queue's 700 and 900 ms levels see the stream's own pace.
4. **The covering audio frame.** The feed reads from the keyframe before
   the splice's keyframe, skips that GOP's video, maps the audio stored
   before the keyframe through the timeline (which keeps the frame that
   covers the splice and skips older ones) and pushes it right after the
   keyframe. A lane's queue drops everything before its first keyframe,
   so the order across tracks matters; each track keeps its own order.
   Audio stored before the keyframe but captured after it waits after
   the keyframe until due, so no audio leaves before its capture time
   plus the effective delay. At an epoch's first keyframe the feed reads
   from the keyframe before of any epoch, or the oldest record held,
   and passes over what is of another epoch.
5. **The old segment's audio.** Every splice the feed makes follows a
   lane that discarded its queue (going live, a resync) or a cursor
   that lost its place (an overrun), so the old segment's tail is
   already gone; the feed does not read on past the cut for it. A
   controller that splices a live lane (Instant Skip, 17.5c) will have to.
6. **What holds the feed.** A record of another epoch ends the
   connection's content: the feed reports `EpochEnded` and sends nothing
   more (the fallback of ADR-0224 decides). A gap makes it skip video
   until the next keyframe. A record the timeline refuses is counted and
   left out.
7. **Handed over at start.** `StreamingService::start_fed` takes the
   destinations to feed from cursors and hands their lanes over before
   any worker starts, returning one `CursorLane` each with the session:
   the producers' `StreamSink::push` leaves those lanes out, and their
   go-live, reconnection and resync raise their own seek flag. A lane
   handed over later could go live first and ask the encoder, and its
   queue would refuse the feed's older decode times after a producer's
   packet; moving a live lane to delayed content is activation (17.5b).

## Options considered

- **A delayed session of its own per destination.** A session whose only
  lane is fed by a cursor needs no change to the lanes, but the
  service runs one session at a time and the keyframe flag would still
  go to the encoder's fan-out. Rejected.
- **Start the lane when the feed is ready.** The lane would not connect
  until content is old enough; a reconnect would still need a seek.
  Rejected: the seek is needed anyway, and connecting early hides the
  connection time inside the delay.
- **Store the covering frame's position in the keyframe index.** Exact,
  but it changes the store's hot path and the index for every reader.
  Reading from the previous keyframe costs at most one GOP of reads per
  splice. Rejected for now.

## Consequences

- A destination fed by a cursor never makes the encoder produce a
  keyframe; its start and its reconnects cost at most one GOP of extra
  delay, never a gap.
- The feed copies each payload once more, into the `Bytes` the lane
  queues, and reads one GOP more per splice.
- The lane's DTS check holds across splices without any change to the
  queue's rule.
- A destination is delayed from the start of its stream: the
  composition root names it to `start_fed`, then gives the session's
  sink to the fan-out and drives each feed's `pump`.

## Verification

- `delay_timeline/feed/tests.rs`: a real store and a fake lane with a
  strict DTS check. The first seek waits for a keyframe old enough and
  every frame leaves at least the delay and less than the delay plus a
  GOP after its capture, and every audio frame at least the delay; a
  lane's seek splices at a stored keyframe with DTS one frame after the
  last one sent; the covering audio frame, stored before its keyframe,
  is sent right after it, also at a new encoder session's first
  keyframe with the old session's records before it; a splice back
  releases one frame per step; no keyframe old enough or only another
  epoch's sends nothing; a new epoch holds the feed; a gap skips video
  to the next keyframe; a stalled feed overrun by the writer seeks again.
- `streaming/cursor_lane/tests.rs`: a lane handed over to a cursor is
  left out by the producers while another lane of the session gets
  them; its go-live, its reconnection and a resync raise its seek flag
  and never the session's keyframe flag; it is handed over once, and a
  destination not in the stream gets none.
- `crates/streaming/tests/delayed_lane.rs`: `StreamingService` and
  `RtmpTransport` to an in-process RTMP server on loopback that drops
  the first connection mid-stream. Both connections start with the
  sequence headers and a stored keyframe at least the delay old (the
  second one at the keyframe the reconnect's seek found, its frames then
  in stored order), their timestamps only grow, the lane rejects nothing
  and counts no congestion, and the encoder is never asked for a
  keyframe. The media clock is simulated and stands still while the
  destination connects, so the test does not depend on the machine's
  speed.

Not verified: a real platform's ingest, the delay scheduler (17.5),
Instant Skip on a live lane, per-destination delays on one store (17.8),
and timing on a loaded machine beyond the tests' event waits.
