# ADR-0224: The leak guard, the fallback order and the emergency slate

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.6a (leak guard), 17.6b (fail-closed
  fallback order), 17.6c (emergency slate and silent AAC frames), 17.6d
  (fault injection); ADR-0089 § 7 (protection, proposed), which this ADR
  refines; ADR-0212 (packet store), ADR-0213 (output timeline);
  ADR-0002 (hexagonal architecture), ADR-0009 (rav1e), ADR-0022 (Media
  Foundation AAC). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 8.
- **Code:** `crates/application/src/services/delay_protection.rs` and
  `crates/application/src/services/delay_protection/` (`guard`,
  `fallback`, `slate`); tests with the real encoders in
  `crates/encoding/tests/emergency_slate.rs` and
  `crates/audio-codecs/tests/silent_aac.rs`.

## Context

ADR-0089 § 7 asks for a leak guard at the cursor-to-lane boundary,
independent of the scheduler: a packet captured at or after the
protection boundary `T_a` leaves for a protected lane only if
`capture_time + D <= now`. When the delayed data cannot be used, the
lane falls back to an allowed flashback, then a pre-encoded emergency
slate with silent audio, then suspends the destination; it never goes
back to live by itself. The slate is encoded when the stream profile is
set, with the live codec configuration; whether its sequence header can
equal the live one is ADR-0089's open question 2.

Four points were left open:

1. How a lane can be sure every packet it gets went through the guard.
2. How the slate, which holds no captured media, gets past a guard that
   checks capture times.
3. How raising and lowering the delay change what the guard allows.
4. When the slate counts as "ready" for a connection.

## Decision

1. **A witness type.** `LeakGuard::clear(packet, origin, now)` returns
   `Cleared<P>`, whose only constructor is private to the guard, or
   `Refused<P>` with the packet and the reason. A lane that takes
   `Cleared<EncodedPacket>` cannot be fed an unchecked packet. The guard
   keeps its own copy of the protection (boundary and delay) and reads
   nothing the scheduler or the cursor owns. It computes
   `capture <= now - D`, never `capture + D`, and refuses when `now - D`
   leaves 64 bits.
2. **Synthetic content is named, not given a time.** The origin of a
   packet is `Captured { capture_ns }` or `Synthetic(SyntheticMark)`.
   Only a prepared `EmergencySlate` hands out a mark. The slate is never
   given a made-up capture time, which a later change of the rule could
   turn into a leak.
3. **Strict rule, as § 8.1 states it.** Raising the delay applies at
   the command and keeps `T_a`; lowering has its own method, which takes
   a `LoweringConfirmed` (the user's act), and lowering to 0 turns
   protection off. Turning protection on again while it is on keeps the
   earlier boundary and the longer delay. A destination added while
   protection is on gets the session's protection, not one whose
   boundary is its own start.
   - Consequence: during a raise, a Replay Loop of content captured
     after `T_a` but less than the new delay ago is refused, even if it
     was already broadcast at the old delay. The guard falls to the
     slate there. Allowing it would need a record of what each lane
     actually sent (a broadcast ledger); a "newest capture sent" horizon
     is not enough, because content skipped by an Instant Skip lies
     below it and was never sent.
4. **The fallback order is a pure function with no live variant.**
   `decide(delayed, flashback, slate, policy)` returns
   `ContinueDelayed`, `PlayFlashback`, `PlaySlate { send_sequence_header }`
   or `Suspend`. `Fault` names every fault of § 8.2 and 17.6d, and maps
   the store's errors (`Overrun`, `Corrupt`, a failed medium as a lost
   disk), the splice rules' `OtherEpochOnly` and `NotFound`, the
   timeline's `EpochMismatch` and a guard refusal onto them.
5. **The slate.** One picture (a dark grey frame with a light pause sign
   in the middle, no text, so no font and no language) encoded for one
   GOP of the live settings, at most 600 frames, through the
   `VideoEncoder` the caller opened with those settings. It must come
   back as one packet per frame, starting with a keyframe, in decoding
   order. Silent AAC frames covering the clip are encoded through the
   live `AudioEncoder` (AAC only, other codecs refused by name), two
   frames dropped at the start and two encoded after the kept ones, and
   restamped from 0. Encoders that take GPU frames are refused by name:
   the upload belongs to the composition root and is not built.
6. **When the slate is ready.** `EmergencySlate::state_for(connection)`
   is `Matching` when the codec, size, frame rate, colour space, audio
   codec, rate and channel count agree and both codec configuration
   records are the same bytes; `OwnSequenceHeader` when only the records
   differ; `Mismatch` otherwise. The fallback plays a matching slate,
   plays one with its own sequence header only when
   `FallbackPolicy::own_sequence_header_allowed` (off until 17.1a), and
   suspends otherwise.

## Options considered

- **Per-change protection segments** (each delay applies to content
  captured while it was in force): lets a Replay Loop play during a
  raise, but content captured just before a raise could leave at the
  old delay after the user asked for a longer one. Rejected for the
  strict rule.
- **A synthetic capture time for the slate** (for example `i64::MIN`):
  passes the guard without a new type, but couples the slate to the
  boundary rule. Rejected.
- **The slate drawn on the GPU through the compositor:** matches the
  live encoder's GPU input, but adds a GPU dependency to a fallback
  meant to work when other parts fail. Deferred to the wiring.

## Consequences

- The controller (17.5a) holds one guard per protected lane and reports
  `Violated` from `LeakGuard::counts` and `last_refusal`.
- A Replay Loop during a raise only plays content captured before `T_a`;
  otherwise the slate fills in.
- rav1e gives the same `av1C` record and sequence header OBU for the
  slate as for a live session with the same settings (tested), so an AV1
  slate splices without new headers. For NVENC and Media Foundation
  H.264 this is not known: they are not used in tests.

## Verification

- `cargo test -p openrecord-application --lib delay_protection`: the
  guard's edges and commands; 200 seeded random runs of 3000 steps in
  which an adversarial scheduler offers packets at every edge while the
  protection changes, checked against an independent 128-bit oracle; a
  scheduler running early by up to the whole delay; every input of the
  fallback against the flowchart of § 8.2; the fault mapping; the slate
  picture pixel by pixel; the clip, the silent audio and their checks
  with scripted encoders; the slate looped 50 times through the output
  timeline with continuous video and no audio overlap.
- `cargo test -p openrecord-encoding --test emergency_slate`: the rav1e
  slate parsed back OBU by OBU, and its configuration bytes compared
  with a live session's.
- `cargo test -p openrecord-audio-codecs --test silent_aac`: the silent
  frames decoded back by the Media Foundation decoder, once and looped,
  as digital silence, with the live session's `AudioSpecificConfig`
  (Windows); the backend refused by name elsewhere (compiled only off
  Windows, not run here).
- `cargo test -p openrecord-application --test delay_fault_injection`
  (17.6d, in part): a real store over a medium that fails on demand,
  with a gap from a full hand-off, a removed disk, a failed write, a
  corrupt record, an overrun, a profile change and a reconnect with no
  stored keyframe; each falls to the slate or suspends, and no packet
  reaches the lane before its delay.

- `cargo test -p openrecord-storage --lib delay_ring::tests::faults`
  (17.6d): the faults above and slow reads, reads slower than the
  stream, a full disk, a corrupt ring block, a writer that stops, the
  store hook's writer thread crashing and a delay the memory cap cannot
  hold, along the ring file, the store's hand-off, the controller
  behind the guard and a lane fed by a cursor; each follows the order
  with a flashback, with only the slate and with neither, and nothing
  leaves early.

Not verified: the privacy tests of 17.6a with time-marked media decoded
at a loopback receiver (no lane is fed by a cursor yet, 17.4c); the
guard and the fallback in a running pipeline; the slate prepared when
the profile is set (composition root); NVENC and Media Foundation H.264
slates; a real full or removed drive (the faults are injected below the
ring file).
