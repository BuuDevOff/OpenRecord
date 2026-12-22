# ADR-0155: Per-source sync offset

- **Status:** Proposed
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6 ("Implement sample-rate conversion,
  mono/stereo/multichannel layouts, channel mapping, clock drift
  correction and A/V sync", 6.4a). Code in
  `crates/application/src/ports/audio_engine.rs`
  (`SourcePlan::sync_offset`, `MixPlan::MAX_SYNC_OFFSET`),
  `crates/audio/src/rt/source.rs` (`SourceRuntime::set_sync_offset`),
  `crates/audio/src/rt/command.rs` (`Command::SetSyncOffset`) and
  `crates/audio/src/control.rs`. Tests in `crates/audio/src/rt/source.rs`
  and `crates/audio/tests/sync_offset.rs`. Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (engine,
  blocks, source rings) and
  [ADR-0020](0020-audio-video-sync-and-drift-correction.md) (anchoring,
  drift correction, alignment with the video timeline).
- **Supersedes / superseded by:** none

## Context

ADR-0020 puts every audio sample at the media time it was captured, and
the canvas puts every video frame at its own capture time on the frame
grid (ADR-0012). That is A/V sync only when both capture times are
right. They often are not for video: a capture card, a network camera
or a webcam behind a slow driver delivers a frame tens to hundreds of
milliseconds after the instant it shows, and the frame is stamped when
it arrives. The microphone recorded at the same time is then early by
that much, in the recording and in the stream.

Every broadcast tool answers this the same way: a per-source sync
offset, set by the user until a clap and its sound line up. The engine
had no such setting; the only workaround was a delay effect on the
input, which delays the audio but also the meter and costs a delay
line, and is not a setting the user would look for.

Forces:

- **Real time.** The offset is applied on the mixer thread: no
  allocation, lock or I/O (ADR-0019), also when it changes.
- **Drift correction must keep working.** A delayed source drifts like
  any other and must stay on the media clock.
- **Video is never retimed** (ADR-0012, ADR-0020), so audio cannot be
  mixed *earlier* than it arrives: the mixer renders a block 30 ms
  (20 to 200 ms, `AudioEngineConfig::latency`) after its media time, and
  audio captured after that has not reached it yet.

## Decision

### A delay on the source's timeline, not a delay line

`SourcePlan` gets `sync_offset: Duration`. With an offset `D`, the block
at media time `t` carries what the device captured at `t - D`. The
source runtime anchors and steers (ADR-0020) on `t - D` instead of `t`;
nothing else changes, so the estimator, the phase controller and the
resampler hold a delayed source on the media clock exactly as they hold
an undelayed one, and the offset is exact to the nanosecond: an offset
of a whole number of milliseconds is a whole number of 48 kHz samples.

The audio waiting for its turn stays in the source's sample ring, which
is already there. No delay line is added and no sample is copied twice.

### Delay only, at most one second

The offset is in `0..=MixPlan::MAX_SYNC_OFFSET`, one second;
`MixPlan::validate` refuses a plan beyond it, and the runtime clamps to
it as a second guard. A negative offset (audio mixed earlier than
captured) is not offered: it would need audio the mixer has not
received yet. The same alignment is reached by delaying the other
sources instead. Whether to offer negative offsets by running the whole
mix later is left to the owner (see "Not done here").

### Rings sized for the longest offset when a stream opens

A source ring holds at least one second and four device buffers
(ADR-0019); it now holds one second more, the longest offset, so that
any offset fits without reopening the stream. At 48 kHz stereo `f32`
that is 384 KB more per source (768 KB instead of 384 KB), at 96 kHz
7.1 about 3 MB more. The anchor's lead-in of silence may be as long as
the ring.

### A change realigns at once, without a resync

A change reaches the mixer as `Command::SetSyncOffset` between two
blocks; the source leaves the timeline and anchors again at its next
block on the new target time:

- a longer offset plays silence for the difference (the audio of that
  time has already been played, and is not repeated);
- a shorter offset skips the difference.

The phase controller restarts from zero, so it never slews through the
step (under 20 ms it would otherwise bend the pitch for seconds, over
20 ms count a resync). The change counts nothing: it is the user's, not
a fault of the device. A stream opened later starts with the plan's
offset.

## Options considered

### A delay effect on the input

Possible today, but it delays the input's meter too, sits after the
input's own effects (so a gate opens late against the picture it
gates), and costs a delay line per input. Rejected as the way to set
sync; still available for creative delays.

### Delaying the video instead

Holding video frames back would align a late microphone (negative
offset), but the canvas presents on a constant grid shared by every
source (ADR-0012) and holding frames costs GPU memory per frame.
Rejected.

### Slewing to a new offset through the controller

Changing the target without re-anchoring would let the controller slide
to the new offset at up to 0.5 % speed: no gap, but a pitch bend of
several seconds, and any step over 20 ms would count as a resync.
Rejected for a setting the user changes by hand.

## Consequences

- A source can be lined up with late video to the sample, and stays
  there under drift (results below).
- Every source ring takes one second more of memory.
- Changing an offset makes an audible step on that source: silence for
  a longer offset, a jump for a shorter one.
- Monitoring of a delayed input is delayed by its offset too; the
  monitor path latency of ADR-0113 does not count it.

## Not done here

- Negative offsets (owner decision: refuse, or run the mix later).
- The setting in the routing document, its file and the mixer strip;
  the plan built from a routing document sets every offset to zero.
- A measurement on hardware: no clap-and-flash test was run with a real
  camera and microphone, and the true latency of a real capture device
  is not known.

## Verification

Windows 11 Pro 10.0.26300, simulated devices only (seeded jitter,
manual clock); offsets in 48 kHz samples (1 sample = 20.8 µs).

`cargo test -p openrecord-audio --lib source`: with drift correction off
(bit-exact passthrough at 48 kHz), a 3 ms offset shows frame 856 at the
block 1000 samples after the first frame (144 samples earlier); a 10 ms
offset at the device's start leads with exactly 480 samples of silence;
0 → 20 ms → 0 at runtime gives two silent blocks and then the frames
960 samples late, then skips back, with no resync and no underrun; a
500 ppm device held back by the longest offset is steered to within
0.5 ppm and 5 µs with no overrun.

`crates/audio/tests/sync_offset.rs` (the whole engine, clicks once per
device second, ±0.5 ms timestamp jitter, counting allocator armed on
the mixer thread):

| Device | Offset | Clicks from 10 s | Worst error | Mean error |
|---|---|---|---|---|
| 44.1 kHz, +1000 ppm | 0 | 109 | 1.164 (24.2 µs) | +0.101 |
| 44.1 kHz, −1000 ppm | 120 ms (5760) | 109 | 1.710 (35.6 µs) | −0.063 |
| 96 kHz, +300 ppm | 250 ms (12000) | 108 | 1.122 (23.4 µs) | +0.031 |
| 48 kHz, −500 ppm | 1 s (48000) | 108 | 1.111 (23.2 µs) | +0.040 |

No resync, underrun, overrun or gap on any source; 0 allocations.

A camera whose frames arrive 120 ms late, stamped on arrival, through
the canvas pacer at 60 fps: with the microphone offset by 120 ms the
click is at most 397.2 samples from the slot of the frame that shows it
(mean −1.3; half a frame is 400); without the offset, 5760 samples
early on average.

Offset changes on a running 44.1 kHz, +700 ppm source, each 0.3 s
before a click, measured on the source and on the recorded track (the
Track 1 tap, placed by its frames' own pts): 0 → 200 ms, first click
0.283 s later −0.077 samples off; 200 → 205 ms (under the resync
threshold), 0.269 s later −0.431; 205 ms → 0, 0.255 s later +0.579;
worst over each 20 s phase 0.579 samples; no resync, underrun or
allocation, block pts continuous.
