# ADR-0245: Output encoder settings per backend, and a constant bitrate on rav1e

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3 (bitrate control, quality presets,
  CBR/VBR/CQP, GOP and keyframes, B-frames, encoder latency); ADR-0005
  (encoder port), ADR-0009 (rav1e), ADR-0018 and ADR-0052 (the NVENC
  mapping), ADR-0050 (latency mode and pacing), ADR-0062 (hardware
  backends), ADR-0097 (the settings check and the rav1e mapping).
- **Supersedes / superseded by:** amends ADR-0097 (rav1e's refusal of a
  constant bitrate, its option A)

## Context

ADR-0097 gave every backend one check that names each refused setting,
and mapped rav1e through it. Two things were still missing for a
settings page:

- **What each backend offers.** A page that lets the user type a
  bitrate, a quality, a keyframe interval and B-frames must know, per
  backend, which rate controls exist, the bounds of each field, how many
  B-frames are reordered and what each quality preset means there. The
  descriptor holds part of it, `EncoderLimits` another part, and the
  B-frame count and the preset mapping lived only inside each adapter.
- **A check per field while typing.** `video_setting_refusals` checks a
  whole `VideoEncoderConfig`, which needs a codec, a size and a frame
  rate the page does not edit, and it does not know a field that is
  empty or not a number.

rav1e also refused a constant bitrate (ADR-0097, option A rejected),
so a stream on the software path had to be set as a variable bitrate
with its peak at the average. Measuring both modes on the same clips
showed that rav1e's bitrate mode with its reservoir as long as the
buffer holds the rate over every window of that length much more
closely than the variable bitrate does:

| 6 s at 30 fps, 128x72 | Whole clip | One-second windows |
| --- | --- | --- |
| Noise, CBR 300 kbit/s, 1 s buffer | 300 | 198 to 392 |
| Noise, VBR 300 kbit/s | 302 | up to 646 |
| Noise, CBR 600 kbit/s, 1 s buffer | 600 | 388 to 786 |
| Noise, VBR 600 kbit/s | 594 | up to 1007 |
| Noise and gradient by turns, CBR 300, 1 s buffer | 270 | 21 to 589 |
| Same clip, CBR 300, 2 s buffer (2 s windows) | 298 | 255 to 388 |

## Decision

1. **`EncoderControls`** (`services::encoder_settings::output`) is the
   model of one backend: its descriptor and `EncoderLimits`, the most
   B-frames it reorders (read as 0 when the descriptor reorders none),
   and the native parameters of each `QualityPreset` as the backend
   names them. Each adapter builds its own:
   - rav1e: `Rav1eBackend::controls()`, no B-frames, presets
     `speed 10`, `9`, `7`, `4`, `0` from UltraFast to Placebo;
   - NVENC: `nvenc::controls(&probe)`, from the probe: the largest
     smallest size of the usable codecs, bitrates that fit NVENC's `u32`
     bit/s with the peak held, the fewest B-frames of the usable codecs,
     and the presets P1, P3, P4, P6, P7 of `config.rs`;
   - Media Foundation: its own lane (ADR-0062).
2. **`OutputVideoSettings`** is what the user picks: a rate control; a
   bitrate (the CBR target or the VBR average) and a VBR peak, in
   kbit/s; a quality (constant quality or QP, 0 to 51); a keyframe
   interval in whole seconds, 1 to 60; B-frames; a low-latency switch;
   a preset. `apply` writes them into a `VideoEncoderConfig`, keeping
   its codec, picture and scene-cut detection:
   - CBR has a one-second buffer (`CBR_BUFFER_MS`), as Go Live's streams.
   - The keyframe interval is the seconds times the frame rate, rounded
     up (2 s at 29.97 fps is 60 frames).
   - Low latency is `LatencyMode::LowLatency`; off, `Balanced`. Zero
     latency is not offered on the page: it costs rav1e its threads and
     NVENC its B-frames, which the page would have to explain.
   - The stream default is CBR 6000 kbit/s (VBR with that peak where CBR
     is not offered), a keyframe every 2 s, no B-frames, low latency,
     the Balanced preset.
3. **`OutputForm`** holds the fields as typed. `check` returns the
   settings, or every problem as a `FieldProblem` naming the field
   (`OutputField`) and the issue (`Empty`, `NotANumber`, `OutOfRange`
   with its bounds, `NotOffered`, `PeakBelowAverage`), in field order.
   Only the fields of the picked rate control are checked; the others
   keep the saved values, so a half-typed bitrate does not stop a switch
   to constant quality. The bounds come from the controls: bitrate 1 to
   the backend's highest, keyframe seconds 1 to the longest interval at
   the frame rate (at most 60), B-frames 0 to the backend's count.
   Whatever the form passes, the backend's own check takes, for any
   picture the backend takes: a test runs every rate control, preset,
   latency and bound on two backends at three frame rates through both,
   and another runs them through NVENC's own mapping and caps check.
   `OutputEncoder` pairs the controls with the frame rate the encoder is
   fed. Kept settings are **fitted** to the encoder in use before they
   are shown or used (`OutputVideoSettings::fit`): a rate control it
   lacks becomes its default's, bitrates, the keyframe interval and
   B-frames are held to its bounds, so settings kept on NVENC never
   reach rav1e as they were.
4. **rav1e takes a constant bitrate.** The descriptor lists CBR. It maps
   to rav1e's bitrate mode with the quantizer uncapped, as VBR, and the
   reservoir (`reservoir_frame_delay`) set to the buffer in frames at the
   frame rate, rounded, within rav1e's 12 to 131072 frames. A buffer
   shorter than 12 frames is held over 12. The rate is held over windows
   of the buffer's length. There is **no filler**: a picture that costs
   less than its share spends less, so a still or simple picture
   undershoots, and there is no per-frame bound. AV1 padding OBUs could
   fill, but AV1 in ISOBMFF asks for samples without them, so the
   streams stay without filler.
5. **Where it lives.** The preferences port gains `output_video` and
   `save_output_video` (defaults: nothing kept, saving refused); the
   in-memory store keeps them. Settings > Output shows a Video encoder
   section under its facts, from `UiServices::output_encoder`: the
   offered rate controls, the fields of the one picked, B-frames where
   the encoder makes them, the presets with their native parameters and
   the low-latency switch, each field's problem under it while typing,
   Save, Enter and Use defaults. While no encoder is named the section
   says so and the page keeps "cannot be changed yet".
6. **Encoder latency per packet.** The encode loop timed each picture
   to its packet while at most 32 waited; rav1e holds 33 pictures at
   HighQuality and 43 at Placebo with low latency off, so their samples
   were lost. It times 64 now.
7. **Stated tolerance** (`a_constant_bitrate_holds_its_rate_over_its_buffer`):
   over 4 s of busy pictures (noise, 128x72, 30 fps) at 300 kbit/s with a
   one-second buffer, the whole clip is within 10 % of the target and
   every one-second window within 0.5 to 1.5 times it. Measured: 300
   kbit/s over the clip, windows from 198 to 392 kbit/s.

## Options considered

### Option A: keep refusing a constant bitrate on rav1e (ADR-0097)

Honest, but the variable bitrate it leaves holds the rate over 1.5 GOPs
only: its one-second windows reach 2.2 times the target on the same
clip, against 1.3 times with the buffer's reservoir. A stream wants the
bound of the buffer. Rejected; the absence of filler is stated instead.

### Option B: add AV1 padding OBUs to fill each window up to the rate

A true constant rate on the low side. The AV1 ISOBMFF binding asks that
samples carry no padding OBU, and enhanced RTMP carries the same
samples; the bytes would also count against the upload for nothing.
Rejected.

### Option C: add a B-frame count to `EncoderLimits`

`EncoderLimits` is built as a struct literal in other adapters (Media
Foundation's lane), so a new field breaks them. The count lives in
`EncoderControls` instead.

### Option D: check the page's fields through `video_setting_refusals`

It needs a codec, a size and a frame rate the page does not edit, and it
cannot tell an empty field from a zero. The form checks its fields
against the same controls, and a test shows the two checks agree.

## Consequences

- The Output page can offer, per backend, only what it takes, and name
  the field of each problem while the user types.
- A rav1e stream may now be opened at a constant bitrate; the app's
  stream plan (`apps/desktop/src/recording/plan.rs`) still asks rav1e
  for a VBR with its peak at the average, unchanged by this ADR.
- Not done here: the JSON preferences file does not keep the settings
  yet (its format was being changed by another lane), the composition
  root does not name the encoder in `UiServices::output_encoder`, and
  the recorder and Go Live do not open their encoder with the saved
  settings (`apps/desktop/src/recording/plan.rs` keeps its constants).
  Until then the section says the build names no encoder.
- NVENC still validates on its own (`crates/nvenc/src/config.rs`);
  moving it onto the shared check is left, as in ADR-0097. Its controls
  agree with it (tested).
- Encoder latency per packet: the encode loop's `feed_to_packet`
  histogram (ADR-0050) times each picture from `feed` to the drain that
  returns its packet, and `MediaMetrics::observe_encode` merges it when
  a loop stops. With 64 inputs timed, every packet of every rav1e preset
  is counted. The running figure is still merged only at the loop's
  stop.

## Compliance and license notes

No new dependency. rav1e's reservoir bounds (12 to 131072 frames) and
its rate-control behaviour were read from the rav1e 0.8.1 sources
(BSD-2-Clause) already in `Cargo.lock`.

## References

- Application tests (`services::encoder_settings::output`, 13): the
  controls per backend, the stream default, a round trip of saved
  settings, each field problem named, a rate control the backend lacks,
  only the picked rate control's fields checked, `apply`, validity, the
  form and the backend check agreeing over 420 cases, the output
  encoder, and kept settings fitted to another encoder and passing both
  checks at every bound. `encode_loop`: 100 inputs behind a 45-picture
  lookahead all timed. The in-memory store keeps the settings.
- NVENC tests (`backend::tests`, pure, no GPU): the controls from a
  probe, and 80 form cases through `config::settings` and `check_caps`.
- UI tests (`settings::output_encoder`, 8): the fields per rate control,
  each problem under its field in English and French, the form from the
  picks and the typed texts, the save notices, the labels, the read, and
  the page's facts once an encoder is named. The section was not drawn
  in a window.
- rav1e tests (`software_av1::rate_tests`): the buffer mapped to the
  reservoir; the stated CBR tolerance on a test clip with its keyframes;
  each preset's speed reaching rav1e (the backend's packets equal those
  of a context given the speed by hand, over a gradient and over noise,
  and no two presets alike); the Output form's settings reaching the
  packets (a keyframe every second at 30 fps: keyframes 0, 30, 60);
  the deepest delay (43 frames at Placebo) below the 64 inputs timed.
- Not measured: picture quality per preset; CBR on real content or at
  real sizes; an external decode of the CBR streams.
