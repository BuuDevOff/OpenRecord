# ADR-0052: Adaptive quantization in the NVENC mapping

- **Status:** proposed
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3; ADR-0018 (NVENC hardware encoding, whose
  mapping table this amends).
- **Supersedes / superseded by:** none

## Context

ADR-0018 maps `VideoEncoderConfig` to NVENC and leaves everything else as
the preset sets it. The P4 low-latency preset leaves adaptive
quantization (AQ) off: its rate-control bit fields read back as 0 on an
RTX GPU with driver API 13.0 (`nvenc_live`). Spatial AQ moves bits within a picture towards flat areas,
where blocking shows first. Temporal AQ moves bits across pictures
towards the ones later pictures reference. Both are bit fields of
`NV_ENC_RC_PARAMS`, which `crates/nvenc/src/sys.rs` held as one word
with no named bits.

The bit positions come from the `bindgen` accessors of
`nvidia-video-codec-sdk` 0.4.0 (MIT, generated from the API 12.1
header), read on docs.rs under owner decision D11. The same page gives
the later `NV_ENC_CAPS` values. `nvenc` 0.1.0, the 13.0 source of the
layouts, has no bit-field accessors.

## Decision

Two rows are added to the ADR-0018 table:

| `VideoEncoderConfig` | NVENC |
| --- | --- |
| `rate_control` | spatial AQ (`enableAQ`, strength left to the driver) under every mode but `ConstantQuantization` |
| `latency` and `rate_control` | temporal AQ (`enableTemporalAQ`) with high-quality tuning (`Balanced`, `HighQuality`) and `VariableBitrate` or `ConstantQuality`, when `NV_ENC_CAPS_SUPPORT_TEMPORAL_AQ` is set |

The mapping replaces the preset's AQ bits and keeps its other bits. A GPU
without temporal AQ encodes without it: AQ changes where bits go, not
what the stream is, so it is not a reason to refuse.

`sys.rs` names every bit of the word (`rc_flag`), the multi-pass values
and the lookahead and temporal-AQ caps, so the rest of 7.3 (lookahead,
minimum and maximum QP, multi-pass) can use them later.

## Consequences

- Recordings and streams from NVENC use AQ. The quality gain is not
  measured: no PSNR or SSIM comparison exists in the repository yet.
- Temporal AQ is never on under CBR, where the rate controller has the
  least room to follow it.
- The live NVENC tests run with AQ on, including the CBR rate test and
  the Media Foundation decode of every clip.

## Alternatives considered

- **Keep the presets' AQ.** They turn it off, which leaves flat areas,
  such as dark game scenes and slides, to block first.
- **Expose AQ in `VideoEncoderConfig`.** The port would carry an NVENC
  notion. The software AV1 encoder has its own equivalents. A later
  profile ADR (the rest of 7.3) is the place for user-facing tuning.
