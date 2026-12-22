# ADR-0012: Constant-rate canvas pacing and truncation recovery

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.2a. Builds on
  [ADR-0007](0007-media-clock-and-encode-loop.md),
  [ADR-0009](0009-software-av1-encoder.md),
  [ADR-0010](0010-fragmented-mp4-muxer.md) and
  [ADR-0011](0011-cpu-converter-and-recording-pipeline.md).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0050 (slot placement keeps one frame per slot at
  any phase).

## Context

Windows.Graphics.Capture delivers a frame only when the screen changes.
Before this decision every captured frame went straight to the encoder,
so a quiet screen meant no new input for the pipeline. Two stages then
hold the last activity back from the file:

- rav1e keeps frames for lookahead: it returns a frame's packet 13 frames
  later in `LowLatency` mode and 4 frames later in `ZeroLatency` mode
  (measured by `reports_the_encoder_delay_in_frames` in
  `openrecord-encoding`).
- The fragmented MP4 writer writes a fragment only when the next packet
  closes it (ADR-0010).

A process that crashes during a quiet period therefore loses the activity
just before it, however long the quiet period lasts. A negative control
shows the effect: with no repeats, a source that sends 30 frames and then
goes quiet still has only 15 of them in complete fragments 10 s later.
Crash resistance (`TASK.md` 8.2) needs a bound that does not depend on
the screen changing, and a way to read back what a cut file still holds.

## Decision

### A constant-rate canvas between capture and encoder

A canvas thread (`openrecord_application::services::canvas_loop`) sits
between the capture queue and the encoder. Its policy is a pure state
machine, `CanvasPacer`, with no thread and no clock of its own; the
`CanvasLoop` thread drives it.

- **Grid.** The canvas rate is the encoder's frame rate. Slot 0 is the
  first frame's timestamp. Each captured frame goes to the nearest slot,
  and leaves the canvas stamped with its slot time, computed from the
  slot index in the rate's own time base (exact for 30000/1001).
- **Faster sources.** The newest frame of a slot wins (counted as
  superseded). A frame whose slot was already presented is late and is
  discarded (counted).
- **Presentation.** A slot is presented when a frame lands in a later
  slot, when the slot is over on the media clock (below), or on stop. A
  frame is thus presented about one slot after it arrives.
- **Repeats** (`RecordingPlan::repeat_after: Some(grace)`). Gaps between
  two frames are filled with the earlier frame. When the input queue is
  empty and a slot has been over for `grace` on the media clock, the
  pending frame is presented and then the last frame is repeated for
  every further slot that is over. The canvas drains its input queue
  before judging slots idle, so a backlog behind a slow encoder is not
  mistaken for a quiet source.
- **Bounded output.** At most 8 repeats are emitted at once; older slots
  are skipped and counted. New frames are sent to the encoder blocking,
  as before (drops stay at the capture queue). Repeats are offered with
  `try_send` and skipped, and counted, when the encoder queue is full.
- **Stop.** The canvas presents what is pending and repeats nothing more:
  the grid ends at the last real frame, so stopping is deterministic.
- **Conversion moves to the canvas thread.** Each captured frame is
  converted once, when it is presented; a repeat re-stamps the converted
  frame with `VideoFrame::with_pts`, sharing its pixels. The encode loop
  now drives a plain encoder; `ConvertingVideoSession` is removed.
- **Configuration.** `DEFAULT_REPEAT_AFTER` (50 ms) is for live sources.
  It covers a capture backend's delivery latency, and requires capture
  timestamps on the recording's media clock (true for the WGC backend,
  whose frame timestamp is its capture time on the media clock). `None`
  never repeats and never reads the clock. It is for sources whose
  timestamps are not on that clock (files, tests). An idle source then
  leaves gaps, and its newest frame waits for the next frame or stop.
- **Report.** `RecordingReport::canvas` holds the counters: frames in,
  presented, superseded and late, repeats delivered, slots skipped.
  `frames_presented + repeats` equals the frames sent to the encoder.

### Reading a cut file back

`openrecord_muxing::scan_fragmented_mp4(data)` returns the longest prefix
of `data` made of whole boxes in writer order: `ftyp`, `moov`, then
`moof` + `mdat` pairs. It also returns the number of complete fragments,
their samples, and the media time they cover (`tfdt` plus the `trun`
sample durations, over the `mdhd` timescale). Copying that prefix to a
new file gives a playable recording. A cut inside the init segment is
unrecoverable (`ScanError::NoInitSegment`). The scanner never modifies
its input, never panics, and saturates its counts on corrupt sizes.

## Options considered

### Option A: time-based fragment flush in the muxer

- Pros: small, local to the muxer.
- Cons: does not reach the frames rav1e still holds for lookahead, which
  produce no packet until more frames arrive. Needs a timer thread or
  timeouts in the mux loop.

### Option B: flush the encoder when the source is idle

- Pros: every pending frame reaches the muxer.
- Cons: a rav1e flush ends the stream. Continuing means opening a new
  encoder, a new keyframe and possibly a new sequence header mid-track.

### Option C: constant-rate canvas repeating the last frame (chosen)

- Pros: keeps both the encoder and the muxer moving with no special
  case; produces constant frame rate files, which editors and players
  handle best; the same pacing will drive streaming outputs, which need
  a steady rate too.
- Cons: repeats are encoded (CPU time and bytes); one more thread and
  queue per recording.

## Consequences

- **Bound for a process crash.** While the encoder keeps up with the
  canvas rate, a captured frame reaches the file within: grace + half a
  slot + encoder delay (4 slots in `ZeroLatency`, 13 in `LowLatency`) +
  the time until its fragment closes (the next keyframe, or the maximum
  fragment duration, 2 s by default). The bound is not met when the
  encoder falls behind. It covers process crashes only. Each fragment is
  handed to the OS with `write` and the sink is flushed, but nothing calls
  `fsync`: a power cut can lose what the OS had not written out yet. The
  fsync policy and its measured cost belong to `TASK.md` 8.2b.
- **Cost.** Repeats are encoded. The live run below encoded 145 frames
  into 23,510 bytes. An earlier run without the canvas encoded 70 frames
  into 8,493 bytes. The comparison is uncontrolled, because the screen
  content differed. Stop drained in 0.79 s instead of 0.31–0.40 s: more
  frames are in flight at a steady 30 fps.
- **New drop points.** Besides the capture queue, the canvas discards
  superseded and late frames and skips repeats it cannot place, all
  counted in the report (`docs/architecture/threading.md`).
- **Placement.** ADR-0011 placed the constant-rate clock in the
  compositor. Pacing is policy, independent of how pixels are produced,
  so it lives in the application layer. The GPU compositor will plug in
  as the `FrameConverter` the canvas calls.
- **One canvas per recording.** When a recording and streams share a
  scene, the canvas moves ahead of the output fan-out (planned).
- **Not covered here.** Durable checkpoints, the recovery journal and
  fsync (8.2b); the startup recovery scanner, repair to a separate file
  and the recovery report; fault injection (later `TASK.md` §8 items).

## Verification

- 7 unit tests of `CanvasPacer`: one frame per slot on the grid; the
  newest frame wins in a slot; gaps filled only with repeats enabled;
  idle repeats only after the grace period, late frames discarded; a
  10 s stall bounded to 8 repeats; no repeats and no clock without
  them; exact 30000/1001 timestamps.
- 3 unit tests of the scanner, including a file cut at every byte
  offset: each cut keeps exactly the last complete fragment boundary at
  or before it, with its samples and duration (0, 100, 200, 300 ms), and
  a cut inside the init segment reports `NoInitSegment`.
- `tests/tests/recording_pipeline.rs`,
  `an_idle_source_still_reaches_the_file_in_complete_fragments`: a
  source sends 30 frames stamped over 1 s of the media clock, then keeps
  its stream open and silent; `ZeroLatency`, GOP 15, 500 ms fragments;
  the test polls the file without stopping. In release, 3 runs: all 30
  frames were in complete fragments 1.24–1.26 s after the start, while
  still recording, with 0 late frames and 5–6 repeats. The negative
  control (`repeat_after: None`) had 15 of 30 frames readable after 10 s.
  In debug builds, rav1e does not keep up with 30 fps, so the same test
  takes about 10 s; it passes, but that figure is not a bound.
- `tests/tests/av1_fmp4.rs` cuts a 60-frame rav1e recording inside its
  second fragment. The scanner keeps 1 fragment of 30 samples. The prefix
  is written to a separate file and decoded with ffprobe where it is
  installed (required on the Linux CI runner).
- Live, `tests/tests/wgc_recording_live.rs` (release, Windows 11 Pro
  10.0.26300, display 3440×1440 at 100 Hz, canvas 640×360 at 30 fps,
  `LowLatency`): 5.00 s recorded, 4.97 s in the file; 99 frames captured
  (about 20 fps of screen activity), 0 dropped at the source; canvas:
  99 presented, 46 repeats, 0 superseded, 0 late, 4 slots skipped; 145
  frames encoded (29.0 fps); 23,510 bytes in 3 fragments; the scanner
  reads the whole file and matches the muxer's summary.

## Compliance and license notes

No new dependency.

## References

- ISO/IEC 14496-12 (ISO base media file format): `moof`, `traf`,
  `tfdt`, `trun`, `mdhd`.
