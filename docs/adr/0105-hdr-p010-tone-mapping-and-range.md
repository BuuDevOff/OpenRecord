# ADR-0105: P010, PQ and HLG, tone mapping to SDR, and full range

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.8b (HDR, P010, PQ/HLG, tone mapping, full
  range and GPU conversion); ADR-0011 (the CPU NV12 converter, limited
  range only); ADR-0017 (the shared Direct3D 11 device and the CPU
  reference each GPU pass is tested against).
- **Code:** `crates/compositor/src/hdr/` (the CPU reference:
  `transfer.rs`, `gamut.rs`, `tone_map.rs`, `ycbcr.rs`, `p010.rs`,
  `HdrConversion` in `mod.rs`), `crates/compositor/src/d3d11_hdr.rs`
  (`D3d11HdrConverter`, `p010_params`), `crates/gpu/src/d3d11/hdr.rs`
  (`P010Engine`), `crates/gpu/src/d3d11/shaders/p010.hlsl`,
  `crates/compositor/tests/d3d11_hdr_parity.rs`.
- **Supersedes / superseded by:** none.

## Context

Everything in the pipeline so far is 8-bit SDR: capture delivers BGRA,
the compositor renders BT.709 or BT.601 limited-range NV12 (ADR-0011,
ADR-0017). `PixelFormat::P010` and the H.273 transfer functions for PQ
and HLG already exist in `openrecord-media-core`, but nothing produces or
reads P010 pixels, and the converter refuses full range.

HDR capture sources, HDR encodes and an SDR preview of HDR content all
need the same pieces: the P010 layout, the PQ and HLG curves, a way to
bring HDR light down to SDR, gamut conversion between BT.2020 and
BT.709, and limited or full quantization at 10 bits. Several of these
are choices rather than facts (which tone-mapping operator, where SDR
white sits, how out-of-gamut colours are handled); this ADR records
them. No HDR display is available to judge the result by eye.

## Decision

### One resolved conversion, computed by the CPU and the GPU alike

`HdrConversion` resolves a pair of colour spaces once (matrix, 10-bit
quantizer, curves, tone-mapping constants, primaries matrix, HLG
constants). The CPU reference (`p010_to_rgb8`, `rgb8_to_p010`) computes
with it in `f64`; the Direct3D 11 passes receive the same values as
constants (`p010_params`) and run the same steps in `f32`. The GPU is
tested against the CPU on WARP with a tolerance stated before measuring
(max |Δ| ≤ 1 on every 8-bit channel and 10-bit sample), as ADR-0017
does for the compositor.

### P010 layout and chroma

- 16-bit little-endian samples holding the 10-bit code in their high
  bits (`code << 6`); `height` luma rows, then `height / 2` rows of
  interleaved Cb, Cr, all `stride` bytes apart. Width and height even.
- Chroma is treated as centred in its 2×2 block (H.273 chroma location
  1), as the NV12 converter already does: encoding averages the four
  R'G'B' values of a block, decoding repeats the sample over the block
  (no interpolation). Streams signalling location 0 (left, the MPEG-2
  and BT.2020 default) are shifted by a quarter chroma sample; a
  filtered upsampler is later work.

### Transfer functions

- PQ: SMPTE ST 2084 with its exact rational constants; display light in
  nits up to 10 000.
- HLG: BT.2100 with `a = 0.17883277`, `b = 1 − 4a`, `c = 0.5 − a ln 4a`,
  scene light normalized to `0..=1`, and the OOTF
  `Fd = Lw · Ys^(γ−1) · E` with `γ = 1.2 + 0.42 log10(Lw / 1000)` and black
  at zero. `Lw` defaults to 1000 nits (`HdrOptions::hlg_peak_nits`).
- SDR: the BT.709 transfer is decoded with the BT.1886 EOTF (gamma 2.4,
  black at zero), since that is the display it is made for; sRGB with
  the IEC 61966-2-1 curve. The BT.709 OETF is provided for completeness.

### Where SDR white sits

SDR white is 203 nits of display light (`HdrOptions::sdr_white_nits`),
HDR reference white of ITU-R BT.2408. Encoding SDR into PQ or HLG places
it there (PQ code 573 and HLG code 721 in 10-bit limited range, the 58 %
and 75 % of BT.2408) without expanding highlights (no inverse tone
mapping). Decoding HDR divides display light by the same 203 nits.

### Tone mapping: the BT.2390 EETF on the largest channel

HDR is brought to SDR with the reference EETF of ITU-R BT.2390: a
Hermite spline in the PQ domain normalized to the source peak, the
identity below the knee `KS = 1.5 · maxLum − 0.5` (clamped to zero),
reaching the target peak exactly at the source peak. The target peak is
SDR white; both blacks are zero, so there is no black lift.

- The source peak of PQ is `HdrOptions::pq_source_peak_nits`, 1000 nits
  by default, until mastering metadata (MaxCLL, mastering display) is
  read from streams; HLG uses its display peak; SDR sources are not
  mapped (source peak = target peak).
- The curve is applied to the largest of the linear R, G, B (in the
  source primaries) and every channel is scaled by the same factor, so
  hue and saturation are kept. Applying it per channel would desaturate
  and shift hues; applying it to luminance can push saturated colours
  past the target. The bound holds in the source primaries only: the
  BT.2020 to BT.709 matrix that follows can lift a channel up to about
  1.66 times SDR white, which is then clipped.
- With these defaults HDR reference white (203 nits) is compressed by
  the roll-off to about 159 nits, 0.90 of SDR white in signal terms (78 %
  in light), rather than landing on it. That is BT.2390's trade: headroom for highlights. A
  brighter `sdr_white_nits` or a lower source peak changes it.

### Gamut and output

Linear light is converted between primaries with matrices derived from
the chromaticities (they match the published BT.709-to-BT.2020 matrix of
BT.2087 and its inverse to four decimals). Colours outside BT.709 are clipped per channel after tone
mapping; no gamut compression. Decoded SDR is encoded with the inverse
BT.1886 EOTF and labelled BT.709 primaries, BT.709 transfer, RGB, full
range.

When both sides are SDR with the same primaries, R'G'B' is carried over
unchanged (ADR-0011's convention that sources are gamma-encoded video),
so 10-bit SDR round trips 8-bit content within one code.

### Range

Quantization follows the digital representation of BT.2100 at any depth
from 8 to 16 bits:
limited `Y = round((219 Y' + 16) · 2^(n−8))`,
`C = round((224 C' + 128) · 2^(n−8))`; full `Y = round((2^n − 1) Y')`,
`C = round((2^n − 1) C' + 2^(n−1))`; codes clamped to `0..=2^n − 1`.
Decoded values outside the nominal range are clipped after the matrix.
The P010 conversions take either range; the NV12 converter and the
Direct3D 11 NV12 passes stay limited range only (their offsets are in
the integer shader), so full-range NV12 remains refused. (ADR-0238 later
draws full-range NV12 canvases.)

## Options considered

### Tone-mapping operator

- **BT.2390 EETF (chosen):** published, documented step by step, the
  identity for mid-tones so SDR-range content is untouched, cheap on a
  GPU. Cons: a choice of knee that compresses reference white a little.
- **BT.2446 method A or C:** designed for HDR to SDR broadcast
  conversion with a perceptual luminance curve and chroma correction.
  More parameters and steps to verify without a display; later work if
  the BT.2390 result is judged too dim.
- **Reinhard or Hable curves:** simple, but not standards and they
  change mid-tones.

### Where to apply the curve

- **Largest channel, ratios kept (chosen).**
- **Each channel:** shifts hues of bright saturated colours.
- **Luminance (or ICtCp intensity):** keeps hue, but saturated colours
  can exceed the target and must be clipped afterwards.

### Where the reference lives

- **`openrecord-compositor` (chosen):** next to the NV12 converter
  (ADR-0011), and its GPU pass sits in `openrecord-gpu` like the other
  compositor passes.
- **`openrecord-media-core`:** every crate could use the curves, but it
  is the root crate of the workspace and holds types, not pixel loops.
  The curves can move there when another crate needs them.

## Consequences

- An HDR source or a P010 decode can be previewed and composited as SDR
  on the CPU or the GPU, and SDR canvases can be encoded as HDR10 or HLG
  P010 for a 10-bit encoder. Nothing in the app uses it yet: capture
  does not deliver HDR, the compositor's canvases are NV12, and encoder
  metadata (mastering display, MaxCLL) is not written.
- Verified: the curves against BT.2100/ST 2084 end points and the
  BT.2408 reference white, the primaries matrices against the published
  ones, the EETF's properties (identity below the knee, peak to peak,
  monotonic, continuous), and GPU/CPU parity on WARP (at most 4 values
  of up to 17 680 differing, by 1). Round trips: 8-bit SDR through
  10-bit SDR within 1 code; BT.709 video through BT.2020 PQ and back is
  exact before quantization, and after it each channel stays within what
  the 10-bit cell around the exact Y'CbCr allows, which moved dark
  channels of bright saturated colours by up to 13 codes in limited
  range and 11 in full range. HLG after quantization is checked on a
  gray ramp only (neutral and monotonic).
- Not verified: the look on a real HDR display or against a reference
  implementation's images; the hardware GPU path (only WARP was run);
  P010 frames from a real capture or decoder; the CPU reference's speed
  (it is `f64` per pixel and meant as a reference, not a real-time
  path).
- Follow-up: read mastering metadata for the PQ source peak; filtered
  chroma upsampling and chroma location 0; P010 canvases in the scene
  compositor; HDR metadata in the encoders and muxers.

## Compliance and license notes

No new dependency. The formulas come from ITU-R BT.2100, BT.2390,
BT.2408, BT.2087, BT.709, BT.1886, SMPTE ST 2084 and IEC 61966-2-1;
no code was copied.

## References

- ITU-R BT.2100, Image parameter values for high dynamic range
  television.
- SMPTE ST 2084:2014, High Dynamic Range EOTF of Mastering Reference
  Displays.
- ITU-R BT.2390, High dynamic range television for production and
  international programme exchange (the EETF).
- ITU-R BT.2408, Guidance for operational practices in HDR television
  production (HDR reference white).
- ITU-R BT.2087-0, Colour conversion from Recommendation ITU-R BT.709 to
  Recommendation ITU-R BT.2020.
- ITU-R BT.709, BT.1886, BT.2020; IEC 61966-2-1 (sRGB); ITU-T H.273
  (chroma sample location).
