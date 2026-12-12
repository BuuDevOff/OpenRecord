# ADR-0020: Audio/video synchronization and drift correction

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6 ("clock drift correction and A/V sync",
  6.1n, 6.1u). Code in `crates/audio/src/sync/` (estimator, controller,
  alignment), `crates/audio/src/rt/source.rs` (integration) and
  `crates/audio/src/dsp/resample.rs` (read position). Builds on
  [ADR-0007](0007-media-clock-and-encode-loop.md) (media clock),
  [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md)
  (constant-rate canvas) and
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (engine,
  blocks, WASAPI clock mapping).
- **Supersedes / superseded by:** none. Amends ADR-0019: 48 kHz
  sources are resampled while drift correction is on, and the anchoring
  rule below replaces "captured at `pts_k` + resampler delay".

## Context

ADR-0019 stamps every engine block with the capture time of its first
sample: block `k` stands for media time `pts_k / 48000`. A source reads
its device in order at the device's *nominal* rate. A real device clock
is a crystal of its own and runs a little fast or slow against the
media clock (QPC on Windows); this design budgets for up to ±1000 ppm.
Reading at the nominal rate, a source 100 ppm off drifts 6 ms per
minute and 360 ms per hour away from the video recorded at the same
time, and its ring eventually overruns or runs dry.

Forces:

- **Ground truth is noisy.** Each packet carries the device position of
  its first frame (an exact count) and that frame's capture time,
  mapped from QPC to the media clock (ADR-0019). The time has jitter:
  the live runs below measured 459 to 701 µs RMS around a straight
  line.
  Steering on raw timestamps would modulate the pitch with that noise.
- **Video timestamps are a grid.** The canvas (ADR-0012) presents frames
  on a constant-rate grid of the media clock; audio must line up with
  it without either side depending on the other's timing.
- **Real time.** Everything that runs per packet or per block is on the
  mixer thread: no allocation, no lock, no logging (ADR-0019 rules,
  checked by `no_alloc.rs`).
- **Discontinuities happen.** Loopback streams go idle when nothing
  plays; devices stall, reset their position, or resume with a jump;
  a timestamp can be flagged invalid.

## Decision

### Clock mapping (unchanged)

Device positions and QPC capture times are mapped to the ADR-0007 media
clock by the WASAPI backend with one offset per stream (ADR-0019,
`crates/audio-devices/src/wasapi/clock.rs`). `SystemMediaClock` is QPC,
so the mapping itself does not drift; what drifts is the device clock
that produced the positions.

### Estimating each device's clock

`DriftEstimator` (per source, on the mixer thread) fits media time
against device position:

- Marks are averaged into 250 ms bins (sums kept exactly in 128-bit
  integers relative to an origin mark). A ring of 128 bins (32 s) holds
  the window; ordinary least squares is recomputed from it in two passes
  each time a bin closes, so no rounding error accumulates.
- The fit is used once it holds 4 bins (1 s). Its slope gives the
  device rate `r̂` and the drift `(r̂ / nominal − 1) × 10⁶` ppm.
- A mark further than 3 ms from the line is left out and counted
  (`timing_outliers`). Five in a row mean the device timeline moved
  (it stalled without counting, or reset): the window restarts from the
  newest mark and keeps `r̂` as its prior (`estimator_restarts`). A
  position jump that stays on the line keeps the window.
- Marks flagged `TIMESTAMP_ERROR` are ignored. A fit more than 2 % from
  nominal is not used.

### Correcting through the resampling ratio

Every source goes through rubato's `Async` sinc resampler while drift
correction is on (`AudioEngineConfig::drift_correction`, default true),
48 kHz included. The wrapper mirrors rubato's fractional read index
with the same formulas (reset to `−(L − 1)`, advance
`n·t₀ + (t₁ − t₀)(n + 1)/2` per call, minus the frames consumed), so it
knows the *lead*: how many input frames separate the next frame fed
from the frame the next output sample shows,
`−(index + t + L/2 − 1 + 1/F)` with `t` the input step and `F` the
oversampling factor, roughly half the filter length. A unit test feeds
an impulse while the rate is ramped and finds it within 0.031 output
samples of where the lead predicts, at 44.1, 48 and 96 kHz.

Before each block at `pts_k`:

1. `p_ref` = device position the fit says was captured at
   `pts_k / 48000` s. Until the fit is ready, or while its newest marks
   disagree with it, `p_ref` is the last reference extrapolated at the
   prior rate.
2. `p_out` = next device position fed (minus any pending silence)
   minus the lead: the position the block's first output sample will
   show.
3. Phase error `e = (p_ref − p_out) / r̂` seconds. Positive: the output
   lags, read faster.
4. `PhaseController` (PI): read rate relative to nominal
   `(r̂/nominal)·(1 + Kp·e + Ki·∫e)`, with `Kp = 2 s⁻¹`, `Ki = 1 s⁻²`. On
   the plant `ė = δ − u` (`u` the correction, `δ` the estimate's
   relative error) this is critically damped with a 1 s time
   constant, and the integral removes a constant estimate error; an
   initial error overshoots by at most `e⁻²` (13.5 %). The rate is
   clamped to ±0.5 % of nominal, with conditional integration
   (anti-windup); clamped blocks are counted (`clamped_blocks`).
5. The resampler ramps to that rate over the block.

A hard resync replaces steering when `|e| > 20 ms` or `e` is not
finite: the source re-anchors in the same block and counts one
`resyncs`.

### Anchoring

A source anchors when it starts, after running dry, and on a hard
resync. It resets the resampler, sets the estimated rate without a
ramp, takes the target `p_ref` for the block (from the fit if it is
trusted, else from the front mark's own timestamp and the estimated
rate), and skips to frame `p_ref + lead` (or leads with silence when
the data starts later). The first output sample then shows `p_ref`;
the frames between it and the first fed frame come from the cleared
filter history, so a re-anchored block starts with about one lead of
fade-in (roughly 64 input frames, 1.3 ms at 48 kHz; derived from the
lead, not measured), as anchoring already did under ADR-0019. The
controller restarts from zero at every anchor.

What an anchor counts depends on why the source left the timeline: a
capture source that ran dry counts a resync when it resumes, a loopback
source an idle resume, and a source that left through a counted resync
(gap over 100 ms, backwards jump, hard resync, mixer skip) counts
nothing more. Before this ADR such a resync was counted twice.

### Aligning audio and video

Audio and video use the same media clock and neither steers the other.
Block `k`'s sample `i` was captured at `(pts_k + i) / 48000` s to
within the controller's residual; a canvas frame's pts is a point of
its frame-rate grid. `sync::align` converts between the two with exact
128-bit arithmetic and named rules: `sample_containing` (floor: the
sample whose interval contains a video timestamp) and
`first_sample_at_or_after` (ceiling: where to cut audio for a frame).
At 30000/1001 fps, frame 1 starts 1601.6 samples in; the rules give
1601 and 1602, and every 5 frames return to the grid exactly (8008
samples). `Timestamp::rescale` (nearest) is not used for cuts.

### Metrics

`SourceMetrics.sync` (application port, compatible extension):
`corrected`, `drift_ppm`, `correction_ppm`, `phase_error_us`,
`fit_residual_us`, `clamped_blocks`, `timing_outliers`,
`estimator_restarts`. The mixer writes them as atomics; the control
thread logs drift, phase error and clamped blocks with the other
source counters.

### Tolerance

For a device drifting up to ±1000 ppm with ±0.5 ms of uniform timestamp
jitter and 10 ms packets, from 10 s after the first block:

- |offset| ≤ 1 ms (48 samples at 48 kHz) and RMS ≤ 0.25 ms (12 samples)
  between where the audio is and where its pts says it is;
- drift estimate within ±5 ppm of the truth from 32 s (one full window);
- no resync, underrun, gap or overrun, and no clamped block.

The tolerance is checked in simulation with white (independent)
jitter. The live timestamps also wander slowly: the slopes of the
thirds of a run spread by 1.88 ppm (final 180 s run), 3.02 ppm (earlier
180 s run) and 6.30 ppm (60 s run), and the engine's 32 s estimate
ranged from −2.845 to +7.305 ppm around an offline fit of +0.804 ppm
(Verification). The ±5 ppm bound is therefore stated for simulation
only; on this machine the estimate differed from the 180 s fit by at
most 6.501 ppm.

Beyond ±0.5 % the rate stays clamped and the source resyncs every time
the error crosses 20 ms: the offset stays bounded by about 20 ms, at
the cost of a skip each time.

## Options considered

### Steering on the raw packet timestamps

Simplest, but the phase error then carries the full timestamp jitter
(459 to 701 µs RMS live), which the controller would turn into pitch
modulation, or which a slow enough loop would turn into a long
convergence. Averaging into bins and regressing over 32 s gives the
controller a reference good enough that, in simulation with ±0.5 ms
jitter, the audio stays within 0.44 to 0.57 samples RMS (9 to 12 µs)
of its true position.

### Kalman filter or delay-locked loop on the timestamps

A second-order delay-locked loop or a Kalman filter tracks the device
clock with constant memory and handles slow rate changes gracefully.
Both need tuning to the jitter, which differs between devices and
drivers; a windowed least-squares fit has one parameter (the window),
an exact batch answer that is easy to test, and a residual that reports
the timestamp quality. Fixed arrays keep it allocation-free. Kept as an
option if live devices show rate wander within 32 s.

### Correcting by dropping or duplicating samples

Inserting or removing one sample every 1/drift seconds needs no
resampler, but each edit is a discontinuity (audible at high drift)
and a one-sample (about 21 µs) phase step at any drift. The sinc resampler is already on the
path for 44.1 and 96 kHz devices and can be steered within ±1 % at no
extra cost. The price is that 48 kHz sources are no longer bit-exact
while correction is on; `drift_correction = false` restores the
passthrough (and no correction).

### Correcting the video instead

Resampling or retiming video to follow an audio device would make the
video depend on whichever audio device is primary, break the constant
canvas rate (ADR-0012), and fail with several audio devices that drift
differently. Every source follows the media clock instead.

### Adjusting the anchor only (no rate control)

Re-anchoring whenever the offset exceeds a threshold keeps sync without
a resampler but produces a skip or a gap every threshold/drift seconds
(every 20 s at 1000 ppm with a 20 ms threshold, every second with a
1 ms one). Kept only as the fallback beyond the clamp.

## Consequences

- Every source follows the media clock instead of accumulating offset:
  in simulation, after 10 minutes at up to ±2000 ppm the mean offset
  over the last 10 s is between −13.4 and +16.3 µs, and no 100 ms
  window from 10 s to 600 s is more than 2.347 samples (48.9 µs) off
  (results below).
- 48 kHz sources pass through the sinc resampler by default, so they
  pay for the filter like 44.1 and 96 kHz sources and are no longer
  bit-exact; a 1 kHz tone keeps its level within ±0.1 dB through it
  (unit test, as for 44.1 and 96 kHz).
- Debug builds compile rubato with `opt-level = 3` (workspace
  `Cargo.toml`): the `no_alloc` test took 32.12 s at opt-level 0 and
  5.57 s with it (measured before 48 kHz sources were resampled), and
  the 10-minute simulations would otherwise take minutes each.
- Limitations:
  - until the fit is ready (about 1 s), a source reads at the prior
    rate (nominal at start) and its anchor inherits the first mark's
    timestamp error; the controller then pulls it in with a small
    overshoot. Simulated maxima during the first 10 s reach 64.7
    samples (1.35 ms) at 1000 ppm, 113.2 samples (2.36 ms) at
    2000 ppm, and 95.0 samples (1.98 ms) at 1000 ppm with ±1.25 ms
    jitter;
  - after the estimation window restarts without the source running
    dry (the device timeline moved but packets kept coming), the
    source keeps the old timeline, extrapolated, for about 1 s until
    the new fit is ready, then steers or resyncs;
  - a `DISCONTINUITY` flag alone does not re-anchor; a position jump
    over 100 ms, a backwards jump, running dry or a 20 ms phase error
    does;
  - drift beyond ±0.5 % is not followed (counted resyncs instead);
  - the live measurement is one endpoint of one machine, with the
    stream already playing; keeping an idle loopback alive with a silent
    render stream (`OPENRECORD_LOOPBACK_KEEPALIVE`) was not approved and
    is not implemented.

## Compliance and license notes

No new crate: `Cargo.lock` is unchanged. No SDK, header or binary was
downloaded. No unsafe code was added (`crates/audio` keeps
`#![forbid(unsafe_code)]`).

## Verification

All on Windows 11 Pro 10.0.26300, rustc 1.100.1. Simulation and unit-test
numbers are as printed at commit `03dd92d` (the simulations are
deterministic: seeded jitter, manual clock). Offsets are in 48 kHz
samples (1 sample = 20.8 µs); positive means the audio lags its pts.

### Unit tests (`cargo test -p openrecord-audio --lib`, 58 passed)

- Estimator: exact line; jittered convergence at 0, ±100 and ±1000 ppm;
  `TIMESTAMP_ERROR` ignored; a stray mark versus a moved timeline (the
  restart keeps the rate); a position jump on the line keeps the
  window; the window follows a rate change; an implausible rate is not
  used.
- Controller: the integral removes a wrong estimate; an initial error
  decays with a bounded overshoot; clamp and bounded resyncs at
  8000 ppm; no wind-up.
- Alignment: 30 and 60 fps, 24000/1001 and 30000/1001 (1601/1602,
  8008), negative times, block location, errors.
- Resampler: impulse position predicted by the lead while the rate is
  ramped — printed "44100 Hz: impulse predicted at output 9853.9830,
  measured 9853.9888", "48000 Hz: … 10052.0091, measured 10052.0054",
  "96000 Hz: … 10020.0749, measured 10020.0448"; the mirrored index
  equals rubato's own input need; a 1 kHz tone keeps its level within
  ±0.1 dB at 44.1, 48 and 96 kHz through the sinc path.
- Source runtime: a 500 ppm device is steered to within 0.5 ppm and
  5 µs; a timeline moved by 50 ms realigns with exactly one resync; a
  resync followed by a re-anchor is counted once; with correction off,
  48 kHz is read at the nominal rate and still measured.

### Simulation (`crates/audio/tests/drift_sim.rs`, 24 passed)

Each scenario runs the whole engine for 10 simulated minutes with
10 ms packets and seeded uniform jitter of ±0.5 ms (one scenario
±1.25 ms). Offset statistics are over 100 ms windows from 10 s to
600 s; "end" is the mean over the last 10 s; "first 10 s" is the
largest window before that; the ppm columns are the engine's estimate
at the end and its largest error from 32 s on (sampled every 100 ms).

| Device | Mean | RMS | Max | End (µs) | First 10 s | Estimate (ppm) | Worst error from 32 s (ppm) |
|---|---|---|---|---|---|---|---|
| 44.1 kHz, 0 ppm | +0.003 | 0.567 | 1.696 | −0.179 (−3.7) | 19.084 | +0.016 | 2.136 |
| 44.1 kHz, +100 ppm | +0.026 | 0.504 | 1.793 | +0.433 (+9.0) | 5.926 | +99.136 | 1.940 |
| 44.1 kHz, −100 ppm | +0.033 | 0.494 | 1.276 | +0.453 (+9.4) | 14.179 | −100.149 | 1.559 |
| 44.1 kHz, +1000 ppm | +0.018 | 0.565 | 2.347 | +0.158 (+3.3) | 46.097 | +1000.091 | 2.112 |
| 44.1 kHz, −1000 ppm | +0.052 | 0.525 | 1.447 | +0.298 (+6.2) | 53.009 | −1000.274 | 1.642 |
| 48 kHz, 0 ppm | −0.057 | 0.464 | 1.278 | +0.030 (+0.6) | 6.359 | +0.121 | 1.581 |
| 48 kHz, +100 ppm | +0.023 | 0.439 | 1.317 | +0.098 (+2.0) | 26.725 | +99.316 | 1.601 |
| 48 kHz, −100 ppm | −0.016 | 0.546 | 1.698 | +0.132 (+2.7) | 16.871 | −100.399 | 2.122 |
| 48 kHz, +1000 ppm | +0.076 | 0.567 | 1.792 | +0.580 (+12.1) | 64.728 | +1000.474 | 2.281 |
| 48 kHz, −1000 ppm | +0.027 | 0.533 | 1.307 | +0.116 (+2.4) | 40.156 | −1001.063 | 1.622 |
| 96 kHz, 0 ppm | −0.092 | 0.461 | 1.389 | +0.493 (+10.3) | 19.605 | −0.043 | 1.319 |
| 96 kHz, +100 ppm | −0.050 | 0.475 | 1.705 | −0.240 (−5.0) | 12.141 | +99.782 | 1.843 |
| 96 kHz, −100 ppm | −0.057 | 0.518 | 1.552 | +0.784 (+16.3) | 5.892 | −101.891 | 1.891 |
| 96 kHz, +1000 ppm | −0.098 | 0.541 | 1.533 | +0.094 (+1.9) | 61.209 | +999.751 | 1.766 |
| 96 kHz, −1000 ppm | −0.142 | 0.535 | 1.691 | +0.367 (+7.6) | 38.173 | −1001.005 | 1.663 |
| 48 kHz, +2000 ppm | +0.055 | 0.530 | 1.869 | −0.072 (−1.5) | 113.232 | +1999.267 | 1.854 |
| 48 kHz, −2000 ppm | −0.074 | 0.570 | 1.740 | −0.643 (−13.4) | 79.435 | −1999.247 | 1.965 |
| 48 kHz, +1000 ppm, ±1.25 ms | −0.064 | 0.998 | 3.423 | +0.700 (+14.6) | 94.999 | +999.073 | 3.670 |

Every steady scenario: 0 resyncs, underruns, gaps, overruns, outliers
and restarts. Clamped blocks: 34 (+2000 ppm), 9 (−2000 ppm) and 2
(±1.25 ms jitter), all during the first 10 s; none elsewhere. The
estimate was last more than 5 ppm off at 4.3 to 13.1 s (13.1 s at
44.1 kHz +1000 ppm, 12.1 s at −2000 ppm, 11.3 s with ±1.25 ms jitter),
which is why the ppm bound is checked from 32 s and not from 10 s.

**Residual offset after 10 minutes:** the last-10 s mean is between
−0.643 and +0.784 samples (−13.4 to +16.3 µs) for every steady
scenario; over the whole steady state the largest 100 ms window is
2.347 samples (48.9 µs) with ±0.5 ms jitter and 3.423 samples (71.3 µs)
with ±1.25 ms.

Stalls (48 kHz, +1000 ppm, 2 s at 300 s):

- capture, position keeps counting, resumes with a jump and
  `DISCONTINUITY`: before mean +0.008, RMS 0.551, max 1.658; after
  (from 312 s) mean −0.054, RMS 0.506, max 1.654, end +0.203 (+4.2 µs);
  first 10 s after resuming max 0.635; resyncs 1, underrun blocks 198,
  restarts 0, estimate +999.715 ppm;
- capture, position frozen (timeline moved by 2 s): before RMS 0.467,
  max 1.302; after mean +0.093, RMS 0.445, max 1.543, end +0.070
  (+1.5 µs); first 10 s after max 3.242; resyncs 1, underrun blocks
  198, restarts 1, outliers 5, estimate +999.646 ppm;
- loopback idle, resumes with a jump and `DISCONTINUITY`: before RMS
  0.450, max 1.603; after mean +0.044, RMS 0.541, max 2.175, end
  +0.525 (+10.9 µs); first 10 s after max 1.026; resyncs 0, idle
  resumes 1, idle blocks 199, estimate +999.560 ppm.

In all three the block pts advanced by exactly 480 per block.

Beyond the clamp (48 kHz, 10 minutes):

- +8000 ppm: 89 resyncs, 59,807 of 60,000 blocks clamped, correction
  +5000.0 ppm, estimate +8000.428 ppm, offset max 971.8 samples
  (20.24 ms), RMS 552.6;
- −8000 ppm: 96 resyncs, 59,802 of 60,000 blocks clamped, correction
  −5000.0 ppm, estimate −8000.135 ppm, offset max 943.3 samples
  (19.65 ms), RMS 518.8.

A/V: a device 1000 ppm fast clicks once per device second for
10 minutes. "600 clicks; worst click offset from its capture time
1.487 samples (31.0 us); last click (at 598.4 s) +0.287 samples; worst
distance to the 60 fps slot of a frame captured at the same time
399.2 samples (half a frame is 400)". The video slot comes from the
canvas pacer alone (nearest 60 fps grid point to the capture time,
checked); the 399.2 samples are that grid's quantization, not audio
error.

Real-time rule: `no_alloc.rs` now arms drift (+300 and −700 ppm),
±0.5 ms jitter, a 50 ms timeline move that ends in one hard resync,
and a 1 s loopback idle gap: "armed blocks: 10000, allocations: 0,
deallocations: 0, tap frames: 10300, mixer commands: 5, garbage
deferred: 0, leaked: 0".

### Live loopback drift against QPC

`tests/tests/wasapi_drift_live.rs`, release build, default render
endpoint in shared-mode loopback, `OPENRECORD_AUDIO_LIVE_SECS=180`, at
`03dd92d`. The test plays nothing and discards every sample; packets
covered the whole run (180.1 s of 180.0 s, 0 packets flagged silent),
so some render stream was active on the endpoint throughout. The audio
level was not measured. Printed:

```text
loopback stream: 48000 Hz, 2 channels, device period 10ms; run 180.0 s
packets: 18005, coverage 180.1 s of 180.0 s, 1 contiguous segment(s), timestamp errors 0, discontinuities 1, silent packets 0
engine: resyncs 0, idle blocks 2, idle resumes 0, underrun blocks 0, gap frames 0, overrun frames 0, clamped blocks 0, timing outliers 0, estimator restarts 0
drift against QPC (offline fit over 1 segment(s), 180.1 s, 18005 packets): +0.804 ppm, residual rms 459.1 us
drift per third of the run: +0.826, +0.092, +1.972 ppm
engine estimate from 32 s: n=2775 mean=+0.92 rms=2.73 max|7.31| min -2.845 max +7.305 ppm
engine estimate at the end: +0.017 ppm; applied correction (from 10 s): n=3213 mean=+0.09 rms=13.86 max|125.56|; controller phase error in us (from 10 s): n=3213 mean=-0.02 rms=5.02 max|53.60|; fit residual 87.1 us
```

Two earlier runs of the same endpoint, at `f7371a3` (before the
"estimate from 32 s" line existed):

- 60 s: drift −0.250 ppm, residual RMS 701.4 µs, thirds −1.965,
  +4.331, +0.591 ppm; engine estimate at the end −0.412 ppm;
  controller phase error RMS 7.62 µs, max 35.99 µs;
- 180 s: drift +0.869 ppm, residual RMS 623.7 µs, thirds +0.874,
  −1.120, +1.903 ppm; engine estimate at the end +5.596 ppm;
  controller phase error RMS 6.56 µs, max 25.70 µs.

So this endpoint's clock agrees with QPC to within about 1 ppm over
3 minutes. The "controller phase error" is the engine's error against
its own fitted reference, not a measured A/V offset: on hardware there
is no ground truth for where the audio landed.

### Not verified

- The real A/V offset of a live device (no reference signal on
  hardware); devices with large drift (only one endpoint, near 0 ppm,
  was measured); timestamp wander slower than 32 s.
- Loopback idle and resume on hardware (all three live runs had full
  packet coverage; idle handling is covered by simulation only).
- Microphones (never opened), Linux and macOS, hotplug on hardware,
  other machines.
- Keeping an idle loopback alive with a silent render stream (not
  approved, not implemented); the live test only measures while
  something else plays.

## References

- rubato 5.1.1 `Async`, `set_resample_ratio_relative`, `output_delay`:
  <https://docs.rs/rubato/5.1.1/rubato/struct.Async.html>; the read
  index formulas were taken from its source (`src/asynchro.rs`,
  `src/sinc.rs`, crates.io package 5.1.1).
- `IAudioCaptureClient::GetBuffer` (device position and QPC position):
  <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer>
- Loopback recording:
  <https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording>
- Acquiring high-resolution time stamps (QPC):
  <https://learn.microsoft.com/en-us/windows/win32/sysinfo/acquiring-high-resolution-time-stamps>
