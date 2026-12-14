# ADR-0071: Real-time audio effects

- **Status:** proposed
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.7 (EQ, compressor, limiter, gate, expander;
  noise suppression, delay, reverb, bypass and presets are not part of
  this decision); `docs/specs/advanced-audio-routing-engine.md` (the
  equalizer, compressor, limiter and noise gate of its processing
  list). Code in `crates/audio/src/effects.rs` and
  `crates/audio/src/effects/`; tests in `crates/audio/tests/effects.rs`
  and `crates/audio/tests/effects_no_alloc.rs`. Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (real-time
  rules, `#![forbid(unsafe_code)]` in `openrecord-audio`) and
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (planar
  arena, gain ramps; this ADR answers part of its open question 3).
- **Supersedes / superseded by:** none

## Context

The routing graph of ADR-0021 has gain, balance and channel-map
processors and nothing else. Streamers expect an equalizer, a
compressor, a limiter and a noise gate on a microphone, and a limiter
on what leaves for a platform. These run on the mixer thread, so they
inherit its rules (ADR-0019): no allocation or deallocation, no lock,
no logging, no I/O, no system call. They also inherit the promise of
ADR-0021 that changing something while recording does not put a step
in the waveform.

Forces:

- **Real time.** Anything sized by the sample rate or by a delay
  (lookahead lines, deques) has to be allocated before the mixer sees
  the effect.
- **No clicks.** A parameter that jumps (an EQ gain, a makeup gain, a
  ceiling) multiplies the signal by a step.
- **Denormals.** Recursive filters and envelopes that decay toward zero
  in silence enter the subnormal range, where x86 arithmetic is many
  times slower. The usual cure, the FTZ and DAZ bits of MXCSR, needs
  `unsafe` (or a deprecated intrinsic) in a crate that forbids it, and
  changes the floating-point mode of the whole mixer thread.
- **Verifiable numbers.** The task fixes tolerances (0.5 dB on the EQ
  response and on the compressor curve, a limiter that never exceeds
  its ceiling, latency equal to the measured delay); the design must
  make them testable with generated signals.

## Decision

### The effect model

`openrecord_audio::effects::Effect` is a `Send + Debug` trait:

| Method | Thread | May allocate | Does |
|---|---|---|---|
| `prepare(ProcessSpec)` | control | yes | sample rate, channel count and largest block; sizes buffers, computes coefficients, clears state, lands parameters on their targets |
| `reset()` | mixer | no | clears signal state as if after endless silence |
| `latency() -> usize` | any | no | delay in samples between input and output |
| `process(&mut AudioBlockMut)` | mixer | no | processes one planar block in place |

`AudioBlockMut` wraps the planar layout of the graph arena (ADR-0021):
`channels` runs of `frames` samples. Blocks of any length up to the
prepared maximum are accepted, down to one frame. Channels beyond the
prepared count pass through; an effect never prepared passes its input
through. Effects are concrete types with their own parameter setters
(`set_band`, `set_params`): setters are allocation-free and may be
called on the mixer thread between blocks. Values out of range are
clamped and non-finite ones replaced by the default, so a setter never
fails and never panics.

Multichannel dynamics are linked: the detector reads the loudest
channel of each frame and one gain applies to every channel, so the
stereo image does not move.

### Parameter smoothing

- A continuous parameter (`Smoothed`) moves **linearly** to a new
  target over `SMOOTHING_SECONDS` = 20 ms and then sits exactly on it.
  A linear ramp ends, unlike a one-pole glide, so a settled parameter
  costs nothing (no coefficient recomputation, no dB conversion).
- **EQ**: frequency (on a log2 scale), Q and gain are smoothed; while
  any of them moves, the coefficients of the band are **recomputed from
  the smoothed parameters every frame**, never interpolated, so every
  intermediate filter is a stable cookbook design. Recomputing every 16
  frames stepped the filter, and a low pass swept from 200 Hz to
  0.49 fs then tripled the largest sample step of a 1 kHz sine; per
  frame, the step stays within 6.3 % of the input's. A band switched on or off, or whose filter type changes,
  **crossfades** with its input over the same 20 ms: the band fades
  out, takes its new type with a cleared memory, and fades back in.
- **Compressor**: threshold, slope (`1 − 1/ratio`), knee width and
  makeup are smoothed per sample. **Limiter**: the ceiling is smoothed.
  **Gate**: threshold and range are smoothed.
- Attack, release, hold and the detector choice are time constants or
  modes: they change at once, which moves no sample.

### Denormals

Every recursive state is flushed to zero in software once its magnitude
falls below `DENORMAL_FLOOR` = 1e-30, far above the subnormal range of
`f32` (1.2e-38) and `f64`. The two memories of a biquad are flushed
**together**, only when their summed magnitude is below the floor:
flushing each on its own nudged a resonant section (50 Hz, Q 10, at
48 kHz) at every zero crossing of one memory, and the resonance sustained the
nudges as a limit cycle near 2e-28 that never decayed (found by the
unit test that now guards it). Silence therefore reaches exact zeros.
MXCSR stays untouched.

### The effects

- **Parametric EQ** (`eq::ParametricEq`): up to 8 bands in series; each
  band is an RBJ Audio EQ Cookbook biquad (low pass, high pass, low
  shelf, high shelf, peaking; Q also for shelves) in transposed direct
  form II with `f64` coefficients and state, so low bands keep their
  precision. Latency 0.
- **Compressor** (`compressor::Compressor`): feed-forward, log domain.
  Detector: the sample magnitude (peak) or the mean square over 10 ms
  (RMS). Static curve: the soft knee of Giannoulis, Massberg and Reiss
  (2012). Attack and release: a decoupled peak detector on the
  attenuation (release stage, then attack stage). Gain applied: makeup
  minus attenuation. Latency 0.
- **Limiter** (`limiter::Limiter`): lookahead `L` samples, ceiling and
  release. For every frame, `g_req = min(1, ceiling / peak)`; the
  minimum of `g_req` over the last `L + 1` frames (a monotonic deque),
  allowed to rise only at the release rate and never above that
  minimum, then averaged over the last `L + 1` frames. Every value in
  that average is at most `g_req` of the frame leaving the delay line,
  so the delayed frame leaves at or below the ceiling by construction;
  the average turns each gain step into a ramp of `L + 1` samples
  (the attack). A final clamp to the ceiling absorbs floating-point
  rounding of the product and frames already in the delay line when the
  ceiling is lowered; while the ceiling moves, frames entering the line
  are held to the lower of its current and target values. Under a
  sustained signal those entering frames pull the averaged gain down in
  time and the clamp only removes rounding; a loud frame in the line
  followed by quiet is **clipped** by the clamp (see Known limits). The
  clamp counts what it touches (`backstop_samples`, `backstop_excess`).
  **The lookahead is configuration** (`Limiter::new`, 0 to 50 ms): it
  sets the latency and the size of the delay lines, so it changes only
  through a new `prepare`. The ceiling bounds **sample** peaks;
  inter-sample (true) peaks are not limited.
- **Gate and downward expander** (`gate::Gate`): a peak detector that
  jumps to each peak and decays in 20 ms. Gate: opens at the threshold,
  closes `hysteresis_db` below it after the hold time, and its gain
  falls to `−range`. Expander: below the threshold (after the hold), the
  gain falls by `ratio − 1` dB per dB, at most to `−range`. The gain
  moves in dB with the attack time when it rises and the release time
  when it falls. Latency 0.

### Real-time rules, restated for effects

`prepare` is the only method that allocates. `process`, `reset`,
`latency` and every setter allocate and free nothing, take no lock,
make no system call and do not log; their loops are bounded by the
block length and by the lookahead. The state an effect needs for every
channel is either a fixed array (`MAX_CHANNELS` biquad memories per
band) or allocated by `prepare` (limiter delay lines, deque and
average). `crates/audio/tests/effects_no_alloc.rs` enforces this with a
counting allocator, as `no_alloc.rs` does for the engine.

## Options considered

### FTZ and DAZ through MXCSR

Rejected for now: it needs `unsafe` (or the deprecated
`_mm_setcsr`) in a crate that forbids it, is x86-only, and changes
arithmetic for all code on the mixer thread (resampler, drift
estimator). Software flushing costs a compare per state update and is
tested.

### Interpolating biquad coefficients

Rejected: a linear path between two stable coefficient sets can pass
through unstable or strongly resonant filters. Recomputing from
smoothed parameters keeps every intermediate filter a valid design.

### One-pole (exponential) parameter smoothing

Rejected: it never lands exactly on its target, so a settled EQ band
would keep recomputing coefficients, or need a threshold to stop.

### A peak-hold limiter with a one-pole attack

Rejected: an exponential attack reaches the required gain only
asymptotically, so a fast transient after silence overshoots unless the
attack is instant (which distorts). The sliding minimum and box average
give a bound that holds by construction.

### Lookahead as a run-time parameter

Rejected: it changes the latency, which the graph has to compensate,
and the size of the delay lines, which the mixer cannot allocate.

## Consequences

- Positive: four effect families exist with the measured accuracy
  below; they are real-time safe and click-free by test; their latency
  is reported exactly, which latency compensation will need.
- Negative: the EQ recomputes coefficients (a `sin_cos`, a `powf`)
  every frame per moving band; the compressor and gate convert dB
  to gain (`powf`) every frame. No CPU benchmark was run.
- Known limits (not done in this decision):
  - the effects are **not wired into the routing graph**: no
    `NodeKind`/`NodeOp` effect node, no `audio-routing.json` change, no
    parameter transport from the control thread (gain slots in the
    `ParamBank` or commands on the mixer ring are the candidates), no
    effect state kept across graph swaps, no latency compensation
    between paths;
  - no bypass, presets, noise suppression, delay or reverb; no
    sidechain input; no true-peak limiting;
  - only sample rates and blocks generated in tests were exercised; no
    effect has processed a real device stream;
  - lowering the limiter ceiling clips a loud frame that is already in
    the delay line when quiet follows it: 2.65 dB for a 5 ms lookahead
    and a ceiling lowered from −1 to −12 dB 10 frames after the frame,
    more for a longer lookahead. Delaying the ceiling the clamp checks by
    the lookahead, so that each frame is held to the ceiling in force
    when it entered, would remove the clip at the price of a ceiling
    change taking effect one latency later; not decided here;
  - non-finite input is not handled: a NaN sample stays in the EQ's
    biquad memories until `reset`, and an infinite sample leaves the
    compressor's detector at infinity, so it outputs silence until
    `reset`.

## Verification

- Unit tests in `crates/audio/src/effects*`: smoothing ramps, cookbook
  parameter clamping, a high-Q biquad decaying to exact zero over 20 s
  with no subnormal memory, the sliding minimum, the compressor curve
  continuous across the knee, EQ band type changes and bypass.
- `crates/audio/tests/effects.rs` (generated sines, squares and noise):
  - EQ: 185 points (9 bands × 7 frequencies at 44.1, 48 and 96 kHz,
    those below 0.45 fs) against the cookbook analog prototypes at the
    bilinear-warped frequency, plus the anchors at f0 (peaking gain,
    `20·log10(Q)` for low and high pass, half the gain for shelves);
  - compressor: 84 levels (−40 to 0 dBFS, peak and RMS detectors, knees
    of 0, 6 and 12 dB, makeup 0 and 4 dB) against the curve; RMS
    detector on sines reads 3.01 dB below the peak;
  - limiter: stereo bursts of noise and sines up to +18 dBFS, a
    full-scale step from silence, impulses at +20 dBFS, the first block after `reset` and a
    ceiling lowered from −1 to −12 dB mid-burst: no sample above the
    ceiling;
  - gate: opens and closes at its thresholds on a level ramp of
    20 dB/s; expander curve over 13 levels;
  - latency equals the measured delay for every effect; below its
    ceiling the limiter is a pure delay, bit for bit;
  - parameter changes on a 1 kHz sine at its crest: the largest
    sample-to-sample step during the change stays within 2 % of the
    settled one (5 % for an EQ type change), while the same EQ change
    spliced without smoothing is 5.75 times larger; covered: EQ gain,
    type, Q and cutoff (low pass swept up to 0.49 fs, down from it and
    to an out-of-range target, within 10 % of the input sine's step),
    compressor makeup, threshold, ratio and knee, limiter ceiling, gate
    threshold and range;
  - 30 s runs of noise then silence: no subnormal output, exact zeros.
- `crates/audio/tests/effects_no_alloc.rs`: 10,000 stereo blocks
  through EQ, compressor, limiter, gate and expander with 1,000
  parameter changes and 10 resets, 0 allocations and 0 deallocations.
- Measured (`cargo test -p openrecord-audio --test effects --
  --nocapture`, debug build, Windows 11): EQ worst error 2.89e-7 dB
  over the 185 points; EQ bands in series 8.75e-8 dB; compressor curve
  5.48e-7 dB; RMS compressor on sines 2.28e-2 dB; expander curve
  1.04e-6 dB; limiter output peak −1.0000 dB for a −1 dB ceiling over
  129,600 frames, the clamp touching 16 samples by at most 1.02e-14 of
  the ceiling (rounding), and 41 samples while the ceiling moved, by at
  most 4.2e-15 of it; a loud frame in flight when the ceiling was
  lowered clipped by 2.65 dB; EQ cutoff sweeps at most 1.063 times the
  input sine's step; gate
  opened at −39.995 dBFS (threshold −40) and closed at −45.998 dBFS
  (−46) after its hold; latency 0, 0, 240 and 0 samples reported and
  measured for EQ, compressor, limiter (5 ms) and gate; the EQ gain
  change peaked at a step of 0.10393, equal to the settled 0.10393,
  against 0.59793 unsmoothed; silence reached exact zeros within 3
  blocks for every effect.
