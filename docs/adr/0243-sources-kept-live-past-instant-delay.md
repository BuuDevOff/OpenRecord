# ADR-0243: Sources kept live past Instant Delay

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.9b (sources kept live), 17.9a (every source
  delayed by default), 9.4b (per-destination mixes in the stream, not
  done); ADR-0089 § 8 (proposed), ADR-0021 (audio routing), ADR-0022
  (AAC timing), ADR-0224 (leak guard), ADR-0230 (controller and its
  `DelayLane`). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 10 and § 11.
- **Code:** `crates/application/src/ports/live_audio.rs` (port),
  `crates/application/src/services/delay_live_audio.rs` and
  `crates/application/src/services/delay_live_audio/` (plan, mixing
  lane, fakes and tests), `crates/audio-codecs/tests/bench_live_mix.rs`
  (cost).

## Context

With Instant Delay on, the stream carries one AAC mix stored with the
video, so every routed source is delayed with it (17.9a). Some users
want a source heard without the delay: the microphone (talking to
viewers in real time), music, or alerts. ADR-0089 § 8 names two ways: a
second mix encoded separately and mixed after decoding the delayed
track, or a second stream track. Both cost CPU, change the routing and
must stay off in the Competitive profile; keeping a source live also
means that source is not protected, which the user must accept.

A second stream track was not chosen: a live player plays one audio
track of a stream, and nothing in Open Record makes a platform mix two
(not checked against each platform).

## Decision

1. **Plan, behind a warning, never in Competitive.** A `LiveChoice`
   names inputs, or buses (every input reaching the bus over the
   routing's connections), for every delayed destination or for some.
   `LiveChoice::warning` lists every input that would be heard live,
   microphones (capture endpoints) apart; only the acknowledged warning
   (`Acknowledged`) lets `resolve` keep anything live, and only when it
   lists exactly the inputs the choice resolves to now (a bus that
   gained an input needs a new warning). The Competitive profile refuses
   any source kept live; a choice of nothing resolves in every profile.
2. **Never adds a source.** A destination keeps live only the chosen
   inputs its own mix already carries (its destination mix, else the
   streaming mix). Muted connections and muted entries count as carried:
   they can be unmuted while live, and the input must then be in the
   live part, not in the delayed one. A destination at 0 is not split
   (everything is live already); one out of the scope stays all
   delayed.
3. **Two mixes, one track.** A split destination carries one audio track
   made of the delayed part (its mix without the kept inputs, encoded
   and stored with the video like any delayed track) and the live part
   (its mix of the kept inputs only, not encoded, read by capture time).
   The plan hands out a `LivePermit` per split destination; nothing
   else makes one.
4. **The mixing lane sits behind the leak guard**
   (`GuardedLane<LiveMixLane<L>>`). For each cleared packet of the mixed
   track it decodes the frame, reads the live part, adds the two
   sample by sample clamped to full scale, and encodes the sum with the
   connection's settings. Video and other tracks pass untouched. The
   lane takes only a `LiveMixFeed` whose inputs equal its permit's and
   whose rate and channels match the encoder's.
5. **Timing.** Encoded packets keep the encoder's timestamps under the
   timing contract of ADR-0022: decoded sample `n` of a segment stands
   for its first stored frame's time plus `n`, so the delayed part keeps
   its exact place against the video; packets of priming only are
   dropped. The live part of a segment starts at the live sample being
   captured at the segment's first send time minus a margin (one or two
   audio engine blocks, so the engine has delivered it), then follows
   the stored timestamps sample by sample: no gap, no overlap, no drift
   inside a segment, whatever the send jitter. A live sample not there
   yet is silence, counted.
6. **Segments.** A splice, the slate, a suspension or the end closes the
   segment: the encoder is flushed into the lane before the splice
   reaches it (what the lane cannot take then is dropped and counted),
   and the next segment opens a new decoder and encoder through
   `LiveMixCodecs`, so no codec state or timestamp crosses a splice.
   During the slate and a suspension no live part is sent.
7. **Faults fail closed.** A frame that does not decode is mixed as
   silence; an encoder that fails, or one whose configuration record
   differs from the one the connection announced, refuses the packet as
   the guard would (`LaneRefusal::Refused`), so the controller goes to
   its fallback, never to live. A full lane keeps the mixed packets in
   order and hands the next stored frame back untouched.

## Options considered

- **A second stream track** for the live part: viewers would not hear
  it mixed (see Context).
- **Mixing the live part into the stored track before the store**: the
  live part would then be delayed. Rejected.
- **Reading the live part at each packet's send time**: jitter in send
  times would skip or repeat live samples. Rejected for the fixed origin
  per segment.

## Consequences

- One AAC decode and one AAC encode per split destination. Measured
  with `bench_live_mix` (release, Media Foundation AAC, 2 channels,
  160 kbit/s, 60 s, AMD Ryzen 7 7800X3D shared with other build jobs):
  mean 154 to 229 µs per 1024-sample frame, 0.72 % to 1.08 % of one
  core over three runs; the spec's estimate of about 1 % holds on this
  machine. Not measured on other machines or encoders.
- The kept sources are not protected: viewers hear them as they happen.
  The warning says so and the user guide lists it among what the
  protection does not cover.
- A connection carrying a mixed track announces the mixing encoder's
  configuration record (`LiveMixLane::sequence_header`).

## Verification

Unit tests in `crates/application/src/services/delay_live_audio/`
(`plan_tests.rs`, `mix_lane_tests.rs`) over fakes: an exact PCM codec
with a chosen priming that fills gaps and drops overlaps as AAC
encoders do, a live mix whose samples count the media clock, and a
recording lane. Offline audio tests with time-marked delayed and live
parts check, sample by sample: the delayed part at its own time with 0
and 1500 priming samples; the live part continuous from the segment's
origin with bursty send times; a splice (an Instant Skip) flushing the
old segment before the splice and restarting both origins; a full lane;
video and other tracks untouched; a frame that does not decode; live
samples missing; an encoder that fails or changes its record; slate,
suspension and end. Behind a real `GuardedLane`, frames sent up to 2 s
early are refused before they are decoded and no delayed sample of a
mixed packet leaves before its frame's capture time plus the delay. The
plan's tests cover the profile, the warning and a stale one, buses,
scope, destinations at 0, own mixes and muted routes.

Not verified: the real audio engine making the two mixes (9.4b), a
mixed track through a real lane and a loopback receiver, Media
Foundation codecs behind the lane (the port has no adapter yet; the
benchmark drives them directly), the margin on a real engine, and any
UI for the choice and the warning.
