# ADR-0238: HDR static metadata as data, and full-range NV12 canvases

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.8b (HDR, P010, PQ/HLG, tone mapping, full
  range and GPU conversion); ADR-0105 (P010, PQ, HLG, the BT.2390 tone
  mapping, the CPU reference and its Direct3D 11 passes); ADR-0011 (the
  CPU NV12 converter); ADR-0017 (the Direct3D 11 compositor and its
  parity tolerances).
- **Code:** `crates/media-core/src/hdr_metadata.rs` (`MasteringDisplay`,
  `ContentLightLevel`, `HdrMetadata`), `ColorPrimaries::chromaticities`
  in `crates/media-core/src/color.rs`;
  `crates/compositor/src/hdr/light_level.rs` (`ContentLightMeter`,
  `frame_light`), `HdrOptions::with_metadata` in
  `crates/compositor/src/hdr/mod.rs`; the full-range coefficients in
  `crates/compositor/src/cpu.rs`, `YuvMatrix::luma_offset` in
  `crates/gpu/src/d3d11/compose.rs` and
  `crates/gpu/src/d3d11/shaders/to_nv12.hlsl`; tests in
  `crates/compositor/tests/d3d11_full_range.rs` and
  `crates/compositor/tests/d3d11_hdr_parity.rs`.
- **Supersedes / superseded by:** none. It lifts the "full-range NV12
  remains refused" limit of ADR-0105 and fills its follow-up "read
  mastering metadata for the PQ source peak".

## Context

ADR-0105 gave Open Record the HDR pixel pipeline: P010 to and from 8-bit,
PQ and HLG, BT.2020 to BT.709 primaries, the BT.2390 EETF down to SDR,
on the CPU and on Direct3D 11. Two pieces were left out:

- **Static HDR metadata.** An HDR10 recording or stream carries, beside
  its colour space, the colour volume of the display it was mastered on
  (SMPTE ST 2086) and its content light level (MaxCLL and MaxFALL,
  CTA-861.3). Encoders write them as SEI messages (HEVC, H.264) or
  metadata OBUs (AV1), containers as `mdcv` and `clli` boxes (ISOBMFF)
  or Matroska elements. Nothing in the workspace described them, and
  the tone mapping always assumed a 1000 cd/m² source peak.
- **Full range on 8-bit canvases.** The CPU converter, the CPU scene
  compositor and the Direct3D 11 compositor refused full-range canvases:
  the NV12 shader added a fixed 16 to luma. The P010 conversions already
  took either range.

## Decision

### Metadata in the stream's own integer units, in media-core

`MasteringDisplay`, `ContentLightLevel` and `HdrMetadata` live in
`openrecord-media-core`, beside `ColorSpace`, so encoders, muxers,
capture and the compositor can all hold them without depending on each
other. They are data only: no bitstream or box is written here.

Values are kept in the units the bitstreams carry, so a value read from
a stream and written back is unchanged and comparisons are exact:

- chromaticities as `u16` steps of 0.00002 (50 000 is 1), as in the
  HEVC and H.264 mastering display SEI, the ISOBMFF `mdcv` box and the
  HDR10 structures of NVENC and DXGI;
- mastering peak and black as `u32` steps of 0.0001 cd/m², as in the
  HEVC SEI and `mdcv` (DXGI's peak in whole cd/m² and AV1's fixed-point
  forms are derived from these when a writer needs them);
- MaxCLL and MaxFALL as `u16` whole cd/m², 0 meaning unknown, as in
  CTA-861.3, the HEVC content light level SEI and `clli`.

Primaries are kept in the order red, green, blue; a writer that needs
another order (the HEVC SEI lists green, blue, red) reorders them.

Checks on construction: every coordinate at most 1 and every `y` above 0
(a chromaticity with `y = 0` has no luminance), a peak above 0 and at
most 10 000 cd/m² (the top of PQ), a black below the peak, and MaxFALL
not above MaxCLL when MaxCLL is known (a frame average cannot exceed its
brightest pixel). `MasteringDisplay::from_nits` builds one from a known
primaries set; its codes for P3-D65 at 1000 cd/m² are the
`G(13250,34500) B(7500,3000) R(34000,16000) WP(15635,16450)
L(10000000,1)` that HDR10 encoders commonly write, and for BT.2020
`G(8500,39850) B(6550,2300) R(35400,14600)`.

`ColorPrimaries::chromaticities` moves the primaries table of ADR-0105
into media-core, and the HDR reference reads it from there, so the
metadata and the gamut matrices share one table.

### The source peak of the tone mapping

`HdrMetadata::content_peak_nits` gives the light the BT.2390 EETF
should bring down to SDR white, in this order:

1. MaxCLL, when known and not above the mastering peak: it is the
   brightest pixel actually present, so the roll-off spends no headroom
   on light the content never reaches;
2. the mastering display peak, when MaxCLL is unknown or claims more
   than the display could show (such a MaxCLL is not believed);
3. none, and `HdrOptions::with_metadata` keeps the 1000 cd/m² default of
   ADR-0105.

The mastering black is not used: ADR-0105's EETF keeps both blacks at
zero, and adding a black lift is a separate decision.

### Measuring MaxCLL and MaxFALL

`ContentLightMeter` measures the frames it is given, P010 with the PQ
transfer only, as CTA-861.3 defines the levels: each pixel's light is
the largest of its linear R, G, B in cd/m², in the stream's own
primaries (chroma repeated over its 2×2 block, as the decoders of
ADR-0105 take it); MaxCLL is the brightest pixel of the stream, MaxFALL
the brightest frame average. Results are rounded up to whole cd/m², so
the stated MaxCLL is never below a pixel's light. HLG frames are refused:
their display light depends on the display's peak, and HLG streams do
not usually carry these levels. A stream of black frames reads (0, 0),
which CTA-861.3 takes as unknown.

The meter is a CPU reference in `f64`, as the rest of ADR-0105; a GPU
reduction is later work, when a recording measures its frames live.

### Full-range NV12 canvases

Full-range BT.709 and BT.601 get their own integer coefficients scaled
by 65536, from the same equations without the 219/255 and 224/255
scales of limited range: luma `Y = Kr·R + Kg·G + Kb·B`, chroma
`(B − Y) / (2(1 − Kb))` and `(R − Y) / (2(1 − Kr))`, centred on 128.
Rounded so that each luma row sums to 65536 (white is 255) and each
chroma row to zero (grays stay neutral):

| Matrix | Y               | Cb                       | Cr                      |
|--------|-----------------|--------------------------|-------------------------|
| BT.709 | 13933 46871 4732 | −7509 −25259 32768      | 32768 −29763 −3005      |
| BT.601 | 19595 38470 7471 | −11058 −21710 32768     | 32768 −27439 −5329      |

The black luma code (16 or 0) travels with the coefficients
(`Coefficients::luma_offset`, `YuvMatrix::luma_offset`); the NV12 shader
reads it from the fourth lane of its luma constants, which was unused,
so the constant buffer keeps its layout and limited range computes
exactly as before. The CPU canvas starts at the range's black. Chroma
codes above 255 (full-range blue's Cb, 255.5) are clamped, as the P010
quantizer of ADR-0105 clamps.

Frames keep their canvas colour space. Of the writers that follow,
NVENC (`video_full_range_flag`), rav1e (its pixel range) and the MP4
`colr` and Matroska colour writers already read the range; the Media
Foundation encoder sets no nominal range, so a full-range canvas must
not be sent to it until it does.

## Options considered

### Where the metadata lives

- **media-core (chosen):** every layer may hold it; it is a few integers
  with checks.
- **The encoding or muxing crate:** closer to the writers, but capture
  (an HDR source's metadata) and the compositor (the tone mapping) need
  it too and do not depend on those crates.

### Units

- **The bitstream's integer steps (chosen):** exact round trips and
  `Eq`/`Hash`.
- **Floating-point cd/m² and chromaticities:** what Matroska stores and
  what the tone mapper uses, but every write would round and two equal
  values could compare unequal. Getters give the numbers.

### Source peak

- **MaxCLL within the mastering peak (chosen).**
- **Always the mastering peak:** safe, but a 1000 cd/m² grade whose
  brightest pixel is 400 cd/m² would be compressed for highlights that
  never come.
- **Always MaxCLL:** trusts a value that tools sometimes write wrongly
  above what the mastering display could show.

### Full-range black on the GPU

- **The offset in the luma constants' fourth lane (chosen):** no new
  shader, no layout change.
- **A second compiled shader for full range:** more bytecode and states
  for one constant.

## Consequences

- An HDR source with metadata can be tone mapped for its real peak, and
  a future HDR10 recording can state its mastering display and measured
  content light level. Nothing in the app calls these yet: capture does
  not deliver HDR, the canvases are SDR NV12, and no encoder or muxer
  writes the metadata.
- Full-range NV12 canvases are drawn on the CPU and on Direct3D 11.
  The recording plan of the app still builds a BT.709 limited canvas; a
  saved canvas colour may say full (preferences store it), but Record
  and Go Live do not read the saved canvas set yet.
- Verified with tests: the metadata codes against the published HDR10
  values and their checks; the source-peak order; the meter's MaxCLL
  and MaxFALL on synthetic PQ frames, on saturated colours (largest
  channel, not luminance) and on SDR white encoded as PQ (about
  203 cd/m²); full-range codes of the primaries, white, black and gray
  for both matrices; on WARP, the fit conversion and a full-canvas scene
  layer bit-exact with the CPU converter at full range (and the fit
  conversion still bit-exact at limited range after the shader change), a scene equal to
  the CPU scene compositor (max |Δ| 0), and an HDR10 or HLG P010 source
  decoded on the device with the metadata's peak and drawn on a limited-
  and a full-range canvas, within the stated 2 codes of the CPU path
  (measured: HDR10 equal, HLG one sample of 18 432 off by 1).
- Not verified: any HDR display, HDR capture or HDR encode; the hardware
  GPU (only WARP was run; the compositor test that refused full range
  and now refuses a BT.2020 matrix also runs on the hardware adapter and
  was compiled, not run); a player's reading of full-range NV12 output.
- Follow-up: writers for the HEVC and H.264 SEI, the AV1 metadata OBUs
  and the `mdcv` and `clli` boxes, fed from `HdrMetadata` (the muxer's
  track configuration is a frozen port, so this needs an additive
  item); reading the metadata from HDR captures and decoded files; a
  GPU light-level reduction; the nominal range in the Media Foundation
  encoder; the saved canvas colour reaching Record and Go Live.

## Compliance and license notes

No new dependency. Units and definitions come from SMPTE ST 2086,
CTA-861.3, ITU-T H.265 (SEI payloads 137 and 144), ISO/IEC 14496-12
and ITU-R BT.2100 (full-range quantization); no code was copied.

## References

- SMPTE ST 2086:2018, Mastering Display Color Volume Metadata Supporting
  High Luminance and Wide Color Gamut Images.
- CTA-861.3-A, HDR Static Metadata Extensions (MaxCLL, MaxFALL).
- ITU-T H.265, annex D: mastering display colour volume and content
  light level information SEI messages.
- ISO/IEC 14496-12, `mdcv` and `clli` boxes.
- ITU-R BT.2100, BT.709, BT.601; ITU-R BT.2390 (the EETF).
