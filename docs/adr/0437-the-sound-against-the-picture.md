# ADR-0437: How far the sound is from the picture is measured

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0020 (drift correction), ADR-0155 (sync offset), ADR-0240
  (render timings), ADR-0368 and ADR-0369 (performance reports).
- **Code:** `RenderMetrics::picture_placed`, `SourceSyncMetrics::desktop_lag_us`,
  `crates/telemetry/src/media.rs`, `crates/audio/src/rt/source.rs`.
- **Tests:** in those files, and `program_canvas/tests.rs`.
- **Supersedes / superseded by:** none.

## Context

The project's statistics showed "not measured" for the offset between sound and
picture. The owner asked for it (2026-12-29).

Sound and picture are placed on one timeline. Each is a little off: a picture
waits for the next slot of the program, and the sound of a device follows its own
clock, which Open Record corrects.

## Decision

1. **For each new picture of a display or a window**: the time it has in the
   program less the time it was captured, less how far the computer's sound lags
   its own timeline then. The size of the difference is kept, in milliseconds.
2. **Only the sound the computer plays counts**, and only while it plays. A
   microphone's delay is its own, and nobody knows it. Of several sounds, the one
   farthest off counts.
3. **The offset a user sets is left out**: it is wanted.
4. **Null without both.** A silent recording has no figure.

It is `metrics.audio_sync` in the performance reports. The sound's lag is read at
each sample (5 seconds) and the picture's for each one: the first moves slowly.
Recording it takes no lock and no memory.

## Consequences

- It is the offset made by Open Record up to its encoders. The delay of a screen,
  headphones, a microphone, or of a player and a platform, is not in it.
- It holds up to one picture's time by nature: 16.7 ms at 60 pictures a second.

## Options considered

- **Record a flash and a beep and compare them:** a test for one computer, not
  a measurement of real sessions.
- **The time between the packets written:** both take their time from the
  timeline above, so it would always read zero.
