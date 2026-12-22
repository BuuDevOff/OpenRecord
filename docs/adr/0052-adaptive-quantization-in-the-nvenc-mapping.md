# ADR-0052: Adaptive quantization and lookahead in the NVENC mapping

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3; ADR-0018 (NVENC hardware encoding, whose
  mapping table this amends).
- **Supersedes / superseded by:** none

## Context

ADR-0018 maps `VideoEncoderConfig` to NVENC and leaves everything else as
the preset sets it. Read back on an RTX 3090 Ti with driver API 13.0,
no preset turns adaptive quantization (AQ) on: P1, P3, P4, P6 and P7
with each of the three tunings, for H.264 and HEVC. The only bit any of
them sets is `enableLookahead`, which H.264 P6 and P7 with high-quality
tuning set over 16 and 28 pictures. Spatial AQ moves bits within a picture towards flat areas,
where blocking shows first. Temporal AQ moves bits across pictures
towards the ones later pictures reference. Both are bit fields of
`NV_ENC_RC_PARAMS`, which `crates/nvenc/src/sys.rs` held as one word
with no named bits.

The bit positions come from the `bindgen` accessors of
`nvidia-video-codec-sdk` 0.4.0 (MIT, generated from the API 12.1
header), read on docs.rs under owner decision D11. The same page gives
the later `NV_ENC_CAPS` values. `nvenc` 0.1.0, the 13.0 source of the
layouts, has no bit-field accessors. Two observations agree with these
positions on the 13.0 driver:
- The lookahead bit (5) reads back set exactly where a lookahead depth
  is set.
- Clearing the spatial AQ bit (3) changes the stream.

That lookahead holds up to 28 pictures. The encoder has `1 + B + 2`
bitstream buffers and four copy textures. Before this decision, H.264 P6
and P7 with high-quality tuning returned `EncoderBusy` after three
pictures and gave no packet.

## Decision

Two rows are added to the ADR-0018 table:

| `VideoEncoderConfig` | NVENC |
| --- | --- |
| `rate_control` | spatial AQ (`enableAQ`, strength left to the driver) under every mode but `ConstantQuantization` |
| `latency` and `rate_control` | temporal AQ (`enableTemporalAQ`) with high-quality tuning (`Balanced`, `HighQuality`) and `VariableBitrate` or `ConstantQuality`, when `NV_ENC_CAPS_SUPPORT_TEMPORAL_AQ` is set |

The mapping replaces the preset's AQ bits. A GPU without temporal AQ
encodes without it: AQ changes where bits go, not what the stream is,
so it is not a reason to refuse.

The mapping also turns the presets' lookahead off (`enableLookahead`
cleared, depth 0) until the encoder and the compositor can hold that
many pictures. Lookahead then becomes an explicit setting with its
buffers counted. The presets' other bits are kept.

`sys.rs` names every bit of the word (`rc_flag`), the multi-pass values
and the lookahead and temporal-AQ caps, so the rest of 7.3 (lookahead,
minimum and maximum QP, multi-pass) can use them later.

## Consequences

- Recordings and streams from NVENC use spatial AQ: on the same pictures
  it changes the stream (about 4.7 % fewer bytes at 640 x 360 CBR, for
  H.264 and HEVC). The quality gain is not measured: no PSNR or SSIM
  comparison exists in the repository yet.
- Spatial AQ costs encoder throughput. Measured back to back with AQ on
  and off in alternation (`h_aq_cost`), the 1080p H.264 low-latency
  case drops from about 257 to 174 fps and the 2160p cases by up to 2 %.
  This was measured with another process holding the GPU at 100 %.
- Temporal AQ changes the HEVC stream. The H.264 stream is the same with
  it as without it while lookahead is off. It is never on under CBR,
  where the rate controller has the least room to follow it.
- Every preset with every latency mode now gives a packet per picture,
  H.264 P6 and P7 with high-quality tuning included (70 cases checked
  live). Those two presets lose the lookahead they had.
- The live NVENC tests run with AQ on, including the CBR rate test and
  the Media Foundation decode of every clip.

## Alternatives considered

- **Keep the presets' AQ.** They turn it off, which leaves flat areas,
  such as dark game scenes and slides, to block first.
- **Expose AQ in `VideoEncoderConfig`.** The port would carry an NVENC
  notion. The software AV1 encoder has its own equivalents. A later
  profile ADR (the rest of 7.3) is the place for user-facing tuning.
