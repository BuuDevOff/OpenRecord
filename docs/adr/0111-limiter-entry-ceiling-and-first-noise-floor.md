# ADR-0111: Limiter entry ceiling and the suppressor's first noise floor

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.7 (EQ, compressor, limiter, gate, noise
  suppression, expander, delay and reverb); ADR-0071 (real-time audio
  effects), two of whose known limits this resolves.
- **Code:** `crates/audio/src/effects/limiter.rs`,
  `crates/audio/src/effects/denoise.rs`; tests in
  `crates/audio/tests/effects.rs`, `effects_chain.rs` and
  `effects_timing.rs`.
- **Supersedes / superseded by:** amends ADR-0071 (limiter and noise
  suppression) if accepted.

## Context

ADR-0071 left two known limits in effects that are otherwise finished:

1. **Lowering the limiter ceiling clipped a frame in flight.** The
   limiter delays the signal by its lookahead `L` and computes, for each
   entering frame, the gain that holds it under the ceiling. A frame
   already in the delay line when the ceiling was lowered had been
   limited for the old ceiling; the final clamp, which checked the
   current ceiling when the frame left, clipped it: 2.65 dB for a 5 ms
   lookahead and a ceiling lowered from −1 to −12 dB, more for a longer
   lookahead. ADR-0071 named the alternative (hold each frame to the
   ceiling in force when it entered) and left it undecided because a
   ceiling change then reaches the output one latency later.
2. **The suppressor took a first sound after silence partly for
   noise.** A frame either half of which is digital silence teaches the
   noise estimates nothing, so that a muted source does not pull the
   floor to zero. For a channel that had learnt nothing yet, that rule
   skipped the frame where its first sound starts and put the first floor
   on a frame full of the sound: a 1 kHz burst over noise after 2 s of
   silence lost 2.66 to 4.12 dB over its first 250 ms, against 0.12 dB
   when the same signal starts at sample 0 (where the first frame after
   `prepare` holds half a frame of the sound and half of reset zeros).

## Decision

1. **Each limited frame is held to the ceiling it entered with.** The
   limiter keeps, beside each frame in its delay line, the ceiling the
   frame entered with (the lower of the smoothed ceiling and its
   target, as before) and holds the frame to it when it leaves. The
   gain already guaranteed `gain ≤ entry ceiling / peak` for that frame,
   so the final clamp only absorbs floating-point rounding, as it does
   with a steady ceiling. A ceiling change reaches the output on the
   frames it reached at the input, one latency later: the output is
   that much late anyway, so the change stays aligned with the signal
   it applies to. The delay line of ceilings is allocated by `prepare`
   (one `f64` per lookahead sample); `process` stays free of
   allocation.
2. **A channel with no floor yet learns from the frame where its first
   sound starts.** The suppressor tracks per channel whether any frame
   has taught it since `prepare` or `reset`. Until then, a frame whose
   older half is digital silence is learnt from when every sixteenth of
   the frame in its newer half holds sound (the sound started within 32
   samples of the half's start at 44.1 and 48 kHz), as the first frame
   after a `reset` is. A source that starts silent on a frame boundary
   then gives the same output, bit for bit, as one that starts with
   sound, delayed. A sound that starts later in the newer half is
   skipped as before, and the next frame (which holds the start of the
   sound in its older half) teaches the first floor: a floor learnt
   from a frame the sound fills only partly sits far below it (the first
   rule tried, both quarters of the newer half, left noise starting 127
   samples into a hop 6.1 dB down in its third second against 16.9 on a
   boundary). A channel that has a floor still skips every half-silent
   frame, so it keeps its floor through a mute.

## Options considered

- **Limiter: keep the clamp on the current ceiling.** Clips by several
  dB; rejected (ADR-0071 listed it as a limit).
- **Limiter: lower the gain of the frames in the line when the ceiling
  drops.** The frames about to leave would need the full new gain at
  once: a step in the gain, which the averaging exists to avoid.
- **Suppressor: scale the onset frame's power by the share of the
  window that held sound.** Would also cover late onsets, but the
  sharp start of a sound inside the frame spreads over the spectrum and
  the scaled estimate is unreliable for a short span; not tried.
- **Suppressor: lower every first floor by a fixed margin.** Changes the
  behaviour of a source that starts with sound, which was right, and
  slows the first second of reduction.

## Consequences

- Positive: lowering a limiter ceiling no longer clips (the loud frame
  in flight leaves at −1.0000 dB, the ceiling it entered with; largest
  clamp 2.9e-14, rounding); the first word after a silent start that
  falls within 32 samples of a hop keeps its level (−0.12, −0.06,
  −0.06 dB over 0–50, 50–150 and 100–250 ms on a boundary, the same as
  from sample 0; −0.05, −0.02, −0.02 dB at 31 samples in).
- Negative: a lowered ceiling lets the output exceed the new ceiling
  for up to one lookahead (at most 50 ms) after the change is made, on
  frames that entered before it; a meter reading the output sees the
  change one latency late. One more `f64` per lookahead sample. A
  channel that learns its first floor from the onset frame learns a
  steady noise as slowly as a source that starts with the noise, which
  is slower than when that frame was skipped: noise after 2 s of
  silence is 16.9 dB down in its third second on a boundary and 14.9 dB
  at 31 samples in, against 17.8 dB when the onset frame is skipped
  (224 samples in); all reach 19.9 dB from 4 s.
- Known limits: the suppressor still takes a sound held for many
  seconds for noise and passes transients (ADR-0071); a first sound
  that starts more than 32 samples into a hop after silence teaches the
  first floor from the following frame, which holds more of it (1.38 dB
  lost over the first 50 ms at 100 samples in, 0.37 dB at 200); onsets
  sharper than a 10 ms fade were not measured.

## Verification

- `a_ceiling_lowered_mid_burst_is_never_exceeded`
  (`crates/audio/tests/effects.rs`): stereo noise and a sine at
  +9.5 dBFS, the ceiling lowered from −1 to −12 dB mid-burst, every
  output sample at or below the ceiling of the input frame one latency
  earlier and the clamp only rounding (largest 4.2e-15); a loud frame in
  the line when the ceiling drops leaves at −1.0000 dB with no clamp
  beyond rounding.
- `noise_suppression_keeps_a_tone_that_comes_first`
  (`crates/audio/tests/effects_chain.rs`): bursts over noise from sample
  0 and after 2 s of silence give the same output bit for bit; after
  2 s and 31 samples of silence the first burst changes by less than
  0.5 dB, after 100 or 200 samples by less than 1.5 dB.
  `noise_suppression_learns_noise_that_follows_silence`: noise after
  one block, 2 s, and 2 s and 16, 31 or 100 samples of silence is at
  least 18 dB down from 4 s on and at least 14 dB in its third second. `noise_suppression_after_silence_keeps_the_floor_it_had_learnt`:
  noise, a 1 s mute, then a burst: the burst changes by −0.001 dB and
  the noise after it is 19.4 dB down at once.
- The existing suppressor tests (steady noise, noise between bursts,
  noise after one block or 2 s of silence, a mute in steady noise,
  latency) and `effects_no_alloc` (0 allocations) pass unchanged.
- `crates/audio/tests/effects_timing.rs` measures the attack, hold and
  release of the compressor, gate, expander and limiter against their
  time constants (unchanged by this decision; added with it).
