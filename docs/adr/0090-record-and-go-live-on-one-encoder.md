# ADR-0090: Record and Go Live on one encoder

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.6c (Record and Go Live on one capture and one
  encoder in the app), 8.1b (pause and resume), 8.1f (naming and splitting),
  17 (Instant Delay, which needs a bounded stream bitrate); ADR-0018
  (NVENC), ADR-0027 (the recorder and its launchers), ADR-0050 (NVENC
  hot path), ADR-0072 (the program pipeline shared by Go Live and a
  recording), ADR-0075 (sound on the program pipeline, section 5),
  ADR-0083 (splitting a recording).
- **Code:** `crates/application/src/ports/encoding.rs` (`VideoEncoder`), `crates/application/src/services/program_output.rs`
  (`ProgramPipeline`, `ProgramOutputs`, `ProgramRate`),
  `crates/nvenc/src/encoder.rs` and `crates/nvenc/src/sys.rs`
  (`nvEncReconfigureEncoder`), `apps/desktop/src/recording/` (the
  launchers). Changes the frozen `ports/encoding.rs`, with the owner's
  approval of 2026-12-21.
- **Supersedes / superseded by:** amends ADR-0072 section 4 and
  ADR-0075 section 5 if accepted.

## Context

The owner chose (2026-12-21) that Record and Go Live running together
use one capture and the stream's encoder, as OBS's "same as stream"
does. Today the app runs two pipelines:

- Record: the primary display through Windows.Graphics.Capture, NVENC
  H.264 at constant quality (CQ 23) or rav1e, a fragmented MP4 with its
  recovery journal, the routed audio tracks (ADR-0074), pause and resume
  cut before the encoder (8.1b).
- Go Live: the program pipeline of ADR-0072, which composes the active
  scene, encodes it once and fans the packets out to the destinations
  and, in the application tests, to a recording.

Recording and streaming at once therefore cost two captures and two
encoders, and the file holds the display while the stream holds the
scene.

The program pipeline can already carry a recording (ADR-0072,
ADR-0075). Three things keep the app's Record off it:

1. **Rate control.** The output that starts the pipeline picks the rate
   (ADR-0072 section 4). A stream that joins a recording gets constant
   quality with no bitrate bound, which a platform may refuse or which
   may exceed the upload; Instant Delay (section 17) needs a bounded
   stream bitrate too.
2. **Pause.** A recording pauses by holding frames back before the
   encoder. On a shared encoder the stream needs those frames.
3. **Parity.** The app's Record also writes the recovery journal, names
   files from the pattern, records up to eight tracks and falls back to
   rav1e. Each must hold on the program pipeline before the app moves.

NVIDIA's programming guide for NVENC 13.0 says that "some settings such
as rate control mode, average bitrate, resolution etc. can be changed
on-the-fly" (section 3.8.5), through `nvEncReconfigureEncoder` with
`NV_ENC_RECONFIGURE_PARAMS` (section 8.4). That call keeps the session,
can force the next frame to be an IDR (`forceIDR`) and can reset the
rate control state (`resetEncoder`). It fails for changes to the GOP
structure, the maximum size, the picture-type decision, the bit depth or
the chroma format. rav1e has no such call.

## Decision

### 1. An encoder can switch its rate while it runs

`VideoEncoder` gains one method:

```rust
/// Switch to `mode` from the next frame on, which is a keyframe when
/// `keyframe` is set. Everything else in the configuration stays.
///
/// # Errors
///
/// `EncoderError::UnsupportedConfig` when this encoder cannot change its
/// rate while it runs (the default); another error when the switch
/// failed, after which the encoder keeps its previous rate.
fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
    Err(EncoderError::UnsupportedConfig(...))
}
```

`config()` reports the rate in use after a switch. `ProgramLauncher`
gains `rate_control(rate)`: the rate control its encoder uses for a
recording or for a stream, or `None` when its encoder cannot switch
(the default), so the pipeline knows which mode to ask for.

- **NVENC** implements it with `nvEncReconfigureEncoder`: the settings
  of the new rate applied to the preset's configuration as at open (only
  the rate control and the adaptive quantization that follows it
  change), with `resetEncoder` set. The GOP, the size and the format do
  not change, so none of the guide's refused changes is asked for.
  Measured on this machine's GPU (driver API 13.1): without the reset, a
  session switched from constant quality to CBR at 1000 kb/s spent about
  520 kb/s for six seconds, paying back the earlier pictures' bits; with
  it, 1004 kb/s in H.264 and 1027 kb/s in HEVC from the first second.
  After the reset the driver starts the next picture as an IDR, asked
  for or not, so every switch makes a keyframe; the codec configuration
  record stays the same. `forceIDR` is not used.
- **rav1e** and every other encoder keep the default: unsupported.

### 2. While a stream runs, the encoder uses the stream's rate

The rule of ADR-0072 section 4 becomes: the encoder uses the stream's
rate while a stream is an output, and the recording's otherwise.

- A recording alone: constant quality, as today.
- A stream alone, or a recording joining a stream: the stream's rate
  (constant bitrate at its bitrate, ADR-0072 section 4), as today.
- A stream joining a recording: the pipeline asks the encode thread to
  switch the encoder to the stream's rate before its next frame, waits
  up to two seconds for it (the canvas delivers a frame every slot, a
  repeated one when nothing changed), then attaches the stream, which
  asks for a keyframe and starts on it as it does today; that keyframe
  is the first frame at the new rate. The stream's layout declares the
  stream's bitrate. The recording goes
  on through the switch in the same file: only the rate changes, not the
  sequence parameters, so the file's codec configuration stays valid.
- The stream leaving a running recording: the pipeline asks for the
  switch back to the recording's constant quality (NVENC makes a
  keyframe there anyway, see section 1) and does not wait for it, so a stalled encoder never holds up the
  stream's stop; the encode thread logs how it went.

If a switch fails, the stream does not start, says why, and the
recording goes on at its rate; a failed switch back leaves the recording
at the stream's bitrate and is logged.

### 3. The app moves Record only where the encoder can switch

The app puts Record on the program pipeline when the pipeline's video
backend switches rates (NVENC). With rav1e it keeps today's two
pipelines, so 9.6c does not depend on an encoder that cannot switch.
Record then records what Go Live streams: the composed active scene,
not the primary display.

### 4. Pause on the program pipeline

- Without a stream, a paused recording holds frames back before the
  encoder, as `Recording` does today (8.1b), so the file has no gap and
  nothing is encoded for nobody.
- While a stream runs, Pause is not offered: the button says that a
  recording cannot pause while live, as OBS does with "same as stream".
- Go Live while a recording is paused is refused and says to resume
  first. These two rules keep one place where a pause cuts the picture.

### 5. Parity before the switch in the app

The app's Record moves only when the recording output of the program
pipeline does what the app's Record does today, each checked by a test:
the fragmented MP4 and its recovery journal, the file name pattern, the
routed audio tracks (the engine's 16 taps hold eight recorded tracks
and the streamed mix), pause and resume (section 4) and the stop report.
Splitting (ADR-0083) and the disk space monitor (ADR-0084) are not in
the app yet and follow on whichever pipeline records.

### 6. Order of work

1. This ADR, the port method with its default, the pipeline's switch on
   join and leave, tested over fake encoders.
2. The NVENC implementation, with a live test on an NVIDIA GPU: a
   session at constant quality switched to constant bitrate and back,
   the frame after the switch an IDR, the bitrate in the new bound.
3. Pause on the program pipeline (section 4) and the parity list
   (section 5).
4. The app's Record on the program pipeline with NVENC.

## Options considered

### A second encoder session for the recording

Keeps both rates and lets each output pause on its own, at the cost of
a second encode of every frame, which is what 9.6c removes. Kept as the
rav1e path (section 3), rejected as the rule.

### Restart the encoder when a stream joins

A new session emits new sequence parameters mid-file, which the
fragmented MP4's single codec configuration does not describe. Rejected.

### Always the stream's rate, as OBS's "same as stream"

The recording would be at the stream's bitrate even when nothing is
streamed. Simpler, but it lowers every recording's quality for a case
that does not apply. Rejected.

### Pause at the packet level while live

Drop the recording's packets from Pause and resume at a keyframe forced
on Resume. Possible, but the audio cuts on whole AAC packets, with a
decoder transient at each cut, and the file's timeline needs a second
rebasing beside the stream's. Left for later; OBS does not offer it
either.

## Consequences

- With NVENC, recording and streaming at once cost one capture and one
  encoder, and the file holds the scene that is streamed.
- A recording that a stream joins changes from constant quality to the
  stream's bitrate for the stream's length; a viewer of the file sees
  the quality change at those points.
- Record alone records the composed active scene instead of the primary
  display. A scene with one display source looks as before.
- Pause is unavailable while live, and Go Live waits for a paused
  recording to resume.
- With rav1e, nothing changes: two pipelines.
- The frozen `ports/encoding.rs` gains `VideoEncoder::switch_rate`;
  implementations outside this repository keep compiling through the
  default.

## Compliance and license notes

No new dependency. The `NV_ENC_RECONFIGURE_PARAMS` field order is taken
from the MIT-licensed crate `nvenc` 0.1.0 on docs.rs
(`src/sys/structs.rs`, read, not downloaded), as for the other NVENC
structures (owner decision D11, ADR-0018), with size, alignment and
offsets asserted at compile time. The structure embeds
`NV_ENC_INITIALIZE_PARAMS`, which that crate (API 13.0) makes 1800 bytes
and the 12.1 `bindgen` test of `nvidia-video-codec-sdk` 0.4.0 1808: the
13.0 size is followed, which puts the flags word at offset 1808, and the
hardware agrees (the reset bit takes effect there and not at 1816).
Neither source read shows the bit positions: `resetEncoder` as bit 0 is
measured, not read, and `forceIDR` is not used (no position tried gave
an IDR). `nvenc` 0.1.0's function table declares
`nvEncReconfigureEncoder` without its parameter pointer; `bindgen`'s and
NVIDIA's guide pass it, and so does the binding.

## Verification

Step 1, over fakes:

- `crates/application/src/services/program_output/tests.rs`: a stream
  joining a recording switches the encoder once to its bitrate, before a
  frame, and starts on a keyframe at the new rate; its layout and video
  declare that bitrate; the recording runs through both switches without
  a gap; the stream's stop asks for the switch back to constant quality
  without waiting, and it lands on the next frame. A launcher whose
  encoder cannot switch, and an encoder that refuses, leave the
  recording running and refuse the stream with a sentence for the user.
  A recording that joins a stream keeps the stream's rate, and goes back
  to constant quality when the stream leaves.
- `crates/streaming/tests/live_pipeline.rs`: the record-then-go-live
  integration test switches once, with frames fed while it goes live.

Step 2, on this machine's NVIDIA GPU (driver API 13.1):

- `crates/nvenc/tests/nvenc_live.rs`
  (`the_rate_switches_while_the_session_runs`): H.264 and HEVC sessions
  at constant quality switch to CBR and back; an IDR starts each switch,
  the GOP goes on from there, the codec configuration record is
  unchanged, and the driver writes nothing past either structure.
- `tests/tests/nvenc_clips_live.rs`
  (`a_switch_to_cbr_on_the_fly_spends_the_target_on_noise`): 640x360
  noise, six seconds per phase: H.264 at constant quality 8766 kb/s,
  switched to CBR 1000 kb/s 1004 kb/s, switched back 6836 kb/s; HEVC
  2697, 1027 and 2696 kb/s.

Step 3, pause, over fakes and a manual clock
(`program_output/tests.rs`): half a second paused leaves two seconds of
video and of each of two audio tracks without a gap, to the sample; a
pause is refused while live, Go Live is refused while paused with
"Resume the recording before going live." (`live/tests.rs`), and a
second pause or resume is refused.

Step 4, the app's Record on the program pipeline with NVENC, on this
machine (Windows 11, NVIDIA GPU), headless through the recorder service
and the app's launcher (`apps/desktop/src/recording/program_live.rs`,
ignored by default, release build, run three times; the first run
failed on a wrong expected duration, since fixed): the primary
display at 1080p30, 2 s recorded, 1 s paused, 2 s, then an in-process
stream sink joins for 3 s with a 2500 kb/s cap and leaves, then 2 s.
The stream joined in 2 to 14 ms, its first packet was a keyframe and
it received 2560 to 2573 kb/s; the encoder switched to CBR and back to
constant quality; the files held 9.00 to 9.03 s of the 10 s that ran
(270 or 271 frames, 0 lost), and in the two passing runs the journal
ended with a durable record that matches the file. No audio endpoint was opened.

Not verified: Record and Go Live pressed in the app's window, the
recorded tracks with real devices on this path, a real ingest, rav1e
(which keeps two pipelines), macOS and Linux.
