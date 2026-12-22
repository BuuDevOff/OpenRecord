# ADR-0097: Check encoder settings by name and map them to rav1e

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3 (bitrate control, quality presets,
  CBR/VBR/CQP, GOP and keyframes, B-frames, encoder latency); ADR-0005
  (encoder port), ADR-0009 (rav1e), ADR-0050 (latency mode and pacing),
  ADR-0052 (the NVENC mapping), ADR-0090 (one encoder for Record and Go
  Live).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0245 (rav1e takes a constant bitrate, held over
  its buffer through rav1e's reservoir, with no filler; option A is
  taken).

## Context

The encoder port carries every 7.3 setting in `VideoEncoderConfig`: a
rate-control mode with its parameters, a GOP (keyframe interval,
B-frames, scene cuts), a quality preset and a latency mode. The port is
frozen. `BackendDescriptor::accepts_video_config` answers yes or no, so
the rav1e backend refused a config with "outside the capability matrix"
and gave no hint of the field to change.

The rav1e mapping also had gaps, found by reading rav1e 0.8.1:

- In bitrate mode rav1e reads `quantizer` below 255 as the highest
  quantizer its rate control may pick, and its default is 100. The VBR
  mapping left the default, so a low bitrate on busy pictures overshot:
  150 kbit/s asked on 128x72 noise gave 1361 kbit/s.
- A VBR average of 0 sets rav1e's bitrate to 0, which turns rate control
  off: the session silently encoded at quantizer 100.
- Quality and QP above 51 were clamped without a word.
- `min_quantizer` was set for constant QP, but rav1e reads it only in
  bitrate mode.
- rav1e has one quality mode: a flat base quantizer with fixed offsets per
  frame type. It has no CRF and no strict QP.
- rav1e has no peak cap. Its one-pass rate control follows the average
  over a reservoir of 1.5 GOPs (12 to 240 frames).
- A slow preset looks up to 30 frames ahead (40 at speed 0) whatever the
  latency mode, except zero latency, which already used 1.

## Decision

1. **A settings check in `openrecord-application`**
   (`services::encoder_settings`). It is additive; the port is unchanged.
   - `video_setting_refusals(descriptor, limits, config)` returns every
     refused setting as a typed `SettingRefusal` with an English
     sentence.
   - `check_video_settings` turns them into one
     `EncoderError::UnsupportedConfig`: "`<backend>` refuses: reason;
     reason".
   - `EncoderLimits` holds the bounds a backend has beyond its
     descriptor: smallest size, longest keyframe interval, highest
     bitrate, and whether the VBR peak is held.
   - The conventions are those of the NVENC mapping. A keyframe interval
     of 0 means every frame. Quality and QP run from 0 to 51. A variable
     bitrate needs `0 < average <= peak`. Zero latency allows no
     B-frames. Frame rates are checked against the descriptor's maximum.
2. **rav1e validates through that check.**
   - `Rav1eBackend::limits()` is 16x16 and up, a keyframe interval up to
     `i32::MAX / 3`, a bitrate that fits an `i32` in bit/s, and no peak
     held.
   - `open_video_encoder` returns the same reasons as
     `Rav1eVideoEncoder::new`.
3. **The rav1e mapping:**

   | Setting | rav1e option |
   | --- | --- |
   | VBR | `bitrate` = average and `quantizer` = 255, uncapped. The peak is checked but not held. The reservoir stays rav1e's: 1.5 GOPs, 12 to 240 frames. |
   | Constant quality *q*, constant QP *q* | `quantizer` = 5*q*, rav1e's flat quantizer (0 to 255). The two modes give the same stream. |
   | CBR | Refused, as in ADR-0009: rav1e has no strict constant bitrate. |
   | Keyframe interval *n* | `max_key_frame_interval` = max(*n*, 1). `min_key_frame_interval` = *n*, or min(*n*, 12) with scene cuts on. |
   | Scene cuts off | `scene_detection_mode = None` |
   | B-frames | Refused: `low_latency` keeps presentation order. |
   | Preset | Speed 10, 9, 7, 4, 0 from UltraFast to Placebo. |
   | Zero latency | Lookahead 1 and one thread, unchanged. |
   | Low latency | Lookahead capped at 10, the fastest presets' own. |
   | Balanced, high quality | The preset's lookahead. |

## Options considered

### Option A: map CBR onto rav1e's bitrate mode with a reservoir from the buffer

The VBV buffer in milliseconds could set `reservoir_frame_delay`. That
is still an average over a window, with no filler data and no per-frame
bound. Calling it CBR would promise a constant rate that rav1e does not
hold. Rejected; streams use VBR with the peak equal to the average, as
`plan.rs` already does.

### Option B: refuse a VBR whose peak rav1e cannot hold

Every VBR would then be refused, since rav1e holds no peak at all.
Rejected; the limit `holds_peak_bitrate: false` states it instead, so a
settings page can say so.

### Option C: add a reason-giving method to `BackendDescriptor`

That would be simpler, but the port is frozen, and new descriptor fields
would break every struct literal. Rejected for a separate module.

## Consequences

- Each refusal names the setting. The UI and logs can show "constant
  bitrate is not offered (offered: variable bitrate, constant quality,
  constant QP)" instead of a bare "unsupported".
- VBR streams from rav1e now come close to their average: 177 kbit/s for
  150 asked and 632 for 600, over 3 s of 128x72 noise at 30 fps. The
  stream bytes change for every VBR user of rav1e. Constant-quality
  output is unchanged, since 5*q* equals the previous `q * 255 / 51`.
- Low latency on a slow preset now holds 13 frames before a packet, not
  23 at the Balanced preset. The fastest preset is unchanged at 13.
- The NVENC mapping still validates on its own. Moving it onto the shared
  check is left to its owner; the conventions already agree.
- Configs that rav1e refused with a raw `InvalidConfig` are now refused
  with a sentence: sizes below 16x16 and intervals above `i32::MAX / 3`.

## Compliance and license notes

No new dependency. The rav1e behaviour was read from the rav1e 0.8.1
(BSD-2-Clause) and av-scenechange 0.14.1 (MIT) sources already in
`Cargo.lock`.

## References

- Application tests (`services::encoder_settings`, 8): each refused
  setting is named, zero latency refuses B-frames, and the error names
  the backend and every reason.
- rav1e tests (`software_av1::rate_tests`, 13): they encode synthetic
  128x72 pictures on the CPU.
  - Keyframes fall at intervals 0, 1, 5, 7 and 30.
  - A cut from a moving gradient to a still picture is keyed at frame 20
    only with scene cuts on. New noise in every frame reads as flashes,
    not one cut.
  - Noise at quality 10, 25 and 40 gives 58859, 38046 and 12397 bytes.
  - Constant quality and QP 28 give the same packets.
  - VBR averages fall within 100 to 200 kbit/s and 450 to 750 kbit/s for
    targets of 150 and 600.
  - The lookahead is checked per latency mode.
  - The refusals are checked by name.
- Not measured: picture quality (PSNR, SSIM) per preset or quality
  value, and VBR on real content or at real sizes.
