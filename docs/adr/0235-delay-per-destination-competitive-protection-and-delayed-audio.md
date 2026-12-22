# ADR-0235: A delay per destination, Competitive Protection and audio delayed with the video

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.8a, 17.8b, 17.8c and 17.9a; ADR-0089 § 8
  and open question 8 (proposed), ADR-0124 (encoder profiles shared by
  equal outputs), ADR-0212 (packet store), ADR-0213 (output timeline),
  ADR-0231 (lanes fed by a cursor, proposed), the Instant Delay
  controller of 17.5a. Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 9 and § 10.
- **Code:** `crates/application/src/services/delay_multistream.rs` and
  its modules `plan`, `post`, `outputs` and `audio`; the preroll of
  `crates/application/src/services/delay_timeline/feed.rs`; tests in
  `delay_multistream/{plan_tests,outputs_tests,audio_tests}.rs` and
  `crates/streaming/tests/delayed_multistream.rs`.

## Context

ADR-0089 § 8 gives each destination its own cursor and delay over one
store per compatible encoded profile, a global synchronized mode,
Competitive Protection (a minimum delay for public destinations, with a
warning) and, by default, every routed source delayed with the video.
It leaves open which destinations count as public (question 8).

What exists: the store and its cursors (ADR-0212), the cursor feed of
one lane (ADR-0231), the controller of one destination with its
one-slot mailbox (17.5a), and outputs that share one encode when their
`VideoProfile` is equal (ADR-0124).

## Decision

1. **A plan, pure.** `DelayPlan` holds the mode (`Global(delay)` or
   `PerDestination`), an optional Competitive Protection minimum and the
   destinations, each with its exposure, its own delay and whether the
   user allowed it below the minimum. `resolve` gives each destination
   the delay it plays and a note: `Raised` to the minimum, or
   `BelowMinimum`, the warning.
2. **Public by default, the custom server exempt (proposal for
   question 8).** Every platform of the catalog is public, self-hosted
   entries such as Owncast included, since who watches them is not
   known; an id the catalog does not know is public too (fail-closed).
   Only the custom server is exempt by default, as `TASK.md` 17.8b says.
   The user may override the exposure per destination. The owner took this
   default on 2026-12-22, with the switch that overrides it (ADR-0314). The local
   recording is not in the plan: it records live (ADR-0089 non-goals).
3. **The minimum raises; the user may keep one below, warned.** A
   public destination asked below the minimum plays the minimum. Only a
   destination the user explicitly allowed below plays less, and the plan
   warns for it. Exempt destinations are never raised nor warned.
4. **The synchronized mode stays in step.** In `Global` mode every
   destination plays one delay. When the minimum must raise a public
   destination, the whole plan is raised, so the destinations stay in
   step; only when every public destination is allowed below does the
   plan keep the asked delay and warn.
5. **All or nothing to the controllers.** A change of the plan becomes
   one `TargetCommand` per destination whose delay changes
   (`ResolvedPlan::changes_from`, with `is_large_drop` per change).
   `post_changes` posts nothing when a destination is missing or when a
   large drop needs a confirmation the command does not carry, so a
   synchronized lowering never leaves some destinations behind waiting
   for the user. The check reads the plan in force; the mailbox checks
   again against what its controller applied, and a refusal there is
   reported with the destinations already posted to.
6. **One store per profile, one cursor per destination.**
   `DelayedDestinations<K, L>` keeps one store per profile key `K` and
   one `CursorFeed` per destination over its profile's store. The key is
   the caller's; `VideoProfile`, by which ADR-0124 shares an encode,
   fits it, but nothing in the app builds the set yet. Retention is per store, so a destination at 1200 s on one
   profile does not make another profile's store keep 1200 s.
7. **Isolation.** The store's writer never waits for a cursor and never
   keeps a byte because of one (ADR-0212), so nothing a destination does
   reaches the store, the encoder or the audio. Each destination is
   pumped on its own; a failed pump is kept in its report and the others
   go on. A destination that falls behind what its store holds is
   overrun and seeks again. Removing a destination (failed for good or
   turned off) closes its cursor and lowers the retention at once. A
   destination added while live seeks the latest keyframe at least its
   delay old and sends nothing until one is held. The pumps share one
   thread (the delay scheduler's), so isolation between destinations
   rests on `FedLane::push` never waiting, which the streaming lanes
   keep.
8. **Audio delayed with the video.** The stream's AAC tracks are stored
   in the same epoch as the video and read by the same cursor, moved by
   the same timeline shift. `check_stored_audio` refuses a connection
   that carries an audio track the epoch does not store (or times one
   with another frame duration), so no routed source reaches a delayed
   lane by another path. Audio stored before a keyframe but captured
   after it (the audio encoder hands frames over sooner) waits after the
   keyframe until due: before this change it left with the keyframe, up
   to the audio lead early.

## Consequences

- The plan's warnings and notes are data for the settings page and the
  quick control (17.10); nothing in the UI shows them yet.
- A delay changed while live goes through each destination's
  controller (17.5); `DelayedDestinations` fixes a destination's delay
  when it is added, and has no controller behind it yet.
- In the synchronized mode two destinations share a delay, and the
  same keyframe when they seek at the same time; a destination that
  reconnects seeks on its own and may then differ from the others by
  less than one GOP.

## Verification

Unit tests over real stores and fake lanes:

- `plan_tests`: exposure by platform; per-destination and global plans
  with and without the minimum; changes and large drops; posting to
  three mailboxes, nothing posted when a confirmation is missing.
- `outputs_tests`: three delays over one store; the synchronized mode
  (identical output, under one GOP apart after a reconnect); two
  profiles with their own retention; a destination whose lane drops
  everything and one whose pumps stop for 35 s (the store keeps no more
  than its retention and one GOP meanwhile; the cursor is overrun, then
  seeks a keyframe at least its delay old; the writer never waits); a
  failing medium that stops only its own store's destination; a
  destination enabled while live; a removed destination's retention.
- `audio_tests`: two audio tracks stored 30 ms ahead of the video, at
  23.976, 24, 25, 29.97, 30, 50, 59.94 and 60 fps with 44.1 and 48 kHz,
  three delays and four reconnects each. Measured: no packet leaves
  before its capture time plus its delay; within a segment the A/V
  offset is at most one audio tick (22.4 µs at 44.1 kHz, 16.7 µs at
  48 kHz, 0 where the frame grid fits the sample grid); a segment's
  first audio frame starts from 0 to 49.3 ms after its keyframe. That
  is more than the "just under two frames" of ADR-0213 and of the
  specification § 5.1 by up to the audio lead: the feed does not cut the
  old segment's audio at the old video's end (the duty (3) of § 5.1),
  audio stored ahead of the video went out ahead of it, and the new
  segment's audio that would overlap it is skipped.
- `crates/streaming/tests/delayed_multistream.rs`: `StreamingService`
  and `RtmpTransport` to in-process RTMP servers on loopback, with
  time-marked media, one `StreamingService` per destination fed by its
  cursor through the session's sink. Destinations at 1 s and 3 s (the
  latter dropped by its server and reconnected), one refused by its
  server then removed, one whose server stops reading, one enabled 6 s
  in. Nothing leaves a lane early; the healthy destinations see no
  congestion and reject nothing; every connection starts at a stored
  keyframe; every message but the first audio frame keeps the stored A/V
  offset within the 1 ms rounding of RTMP timestamps.

Measured and not changed: an audio frame that starts before the
connection's first keyframe (the covering frame, up to one AAC frame
before it) is sent at timestamp 0 by the RTMP connection, so that one
frame is late by up to one AAC frame (11 ms measured) and overlaps the
next. After a reconnect the timeline goes on from the audio the
dropped connection was sent, so the new connection's audio may start
up to two AAC frames plus the audio lead after its keyframe (26 ms
measured).

Not verified: the delay scheduler thread and the controllers of 17.5
driving several destinations; a lane handed over to a cursor inside
one session with other live lanes (the tests use one session per
destination, so no live push can reach a delayed lane); the program
pipeline feeding the store (17.2c); real platforms and their handling
of the audio gap at a splice; per-destination profiles producing
several stores in the app; Competitive Protection shown in the UI.
