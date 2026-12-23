# ADR-0303: HDR sources brought down to the SDR program

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.8 (SDR/HDR negotiation, colour spaces,
  transfer functions, tone mapping, pixel formats) and 4.8b; ADR-0105
  (P010, PQ, HLG and the BT.2390 tone mapping), ADR-0238 (HDR metadata as
  data), ADR-0193 (video files), ADR-0271 (cameras and capture cards),
  ADR-0008 and ADR-0017 (display capture on the CPU and the GPU).
- **Code:** `crates/media-core/src/hdr/` (the arithmetic, and
  `P010ToBgra` in `to_sdr.rs`), `crates/capture/src/video_file.rs` and
  `crates/capture/src/video_file/ten_bit.rs` (the negotiation with Media
  Foundation), `crates/capture/src/windows/device_capture.rs`; tests in
  `crates/capture/tests/hdr_video_file.rs`;
  `crates/capture/src/windows/hdr_display.rs` (which displays are in HDR
  and their SDR white), `ScrgbToBgra` in
  `crates/media-core/src/hdr/scrgb.rs` and its Direct3D 11 pass,
  `ScrgbEngine` in `crates/gpu/src/d3d11/scrgb.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0105 and ADR-0238 gave Open Record the HDR pixel pipeline, on the CPU
and on Direct3D 11, and nothing in the app used it. The program is SDR:
its canvases, encoders and files are BT.709. Its sources are not always.

An HDR10 or HLG video file was asked for as 8-bit NV12, which the
system's HEVC and AV1 decoders give without converting the brightness.
The PQ curve was then drawn as if it were SDR: washed out and gray. VP9
was worse: its decoder takes NV12 for a 10-bit file, then hands P010
over, and the 16-bit samples were read as 8-bit ones. A capture card in
an HDR mode took the same path.

A display with HDR switched on is composed by Windows in scRGB: linear
light in half floats, 1 for 80 cd/m², with SDR windows drawn at the white
level the user set (often 200 cd/m² or more). Windows.Graphics.Capture was
asked for 8-bit BGRA, which cuts that off at 1: the desktop comes out
burnt.

## Decision

**Sources come down to SDR where they are read**, once per picture,
before the scene inputs. Every view of the program (previews, Record, Go
Live, the virtual camera) then shares one SDR picture, and neither the
scene model nor the compositors change.

**Negotiation.** A video track or device mode whose native media type
names the PQ or HLG transfer is asked for as P010 first, then NV12, then
RGB32; every other one as before. The pixels are then described by the
type the decoder really outputs, read again when it changes, and not by
the type that was asked for.

**Colour.** Primaries, transfer, matrix and range are read from the
output type, then from the native type (Media Foundation leaves the
matrix of an HDR10 file out, for instance), and guessed last: HDR without
primaries is BT.2020, BT.2020 without a matrix uses its own. MaxCLL,
MaxFALL and the mastering display set the peak the tone mapping brings
down to SDR white, by the rules of ADR-0238; without them it is 1000
cd/m².

**HDR desktops.** When a capture opens, DXGI says whether the display (or
the one a window is on) is in HDR, and the display configuration gives its
SDR white level. An HDR one is captured in `R16G16B16A16Float`. Light is
divided by the white level, so SDR windows come back exactly as they were
drawn; a brighter pixel is brought down to white with its hue kept. The
BT.2390 roll-off is not used here: it would darken every SDR window to make
room for highlights. The zero-copy path does this in one pixel shader pass
in place of its copy, the readback path on the CPU.

**One arithmetic.** The transfer curves, matrices, tone mapping and
`HdrConversion` move from the compositor to `openrecord-media-core`,
which the capture adapters may use; the compositor re-exports them.
`HdrConversion::decode_pixel` stays the reference. `P010ToBgra` computes
the same in `f32` from tables, split over up to eight threads, and a test
keeps it within one code of the reference over the whole code range, for
PQ at three peaks, HLG, full range and SDR.

Measured in a release build on one thread of a busy Ryzen 9 machine: 23
ns per pixel for PQ, 28 for HLG, 5 for 10-bit SDR. That is 48 ms of
processor time for a 1080p PQ picture and 190 ms for a 2160p one, shared
by the threads.

## Alternatives considered

### Carry P010 to the compositors and decode it on the GPU

- Pros: `D3d11HdrConverter` exists; no processor time.
- Cons: every compositor, preview, filter and the CPU path would have to
  take a second source format, each decoding the same picture again;
  Media Foundation hands these pictures over in memory, so they are
  uploaded either way. Worth doing if HDR files at 2160p60 matter.

### Media Foundation's own converter

- Pros: no code; the reader converts P010 to RGB32.
- Cons: it does not tone map in this setting: the result is the same
  washed-out picture.

## Consequences

- HDR10 and HLG files and capture card modes look right in an SDR
  program. Highlights are rolled off, colours outside BT.709 are clipped.
- A window or display in HDR keeps its colours for what SDR applications
  draw, and loses the detail of highlights above SDR white.
- A display switched to or from HDR during a capture keeps its former
  path until the source is reconnected. Desktop Duplication, used only
  where Windows.Graphics.Capture is missing, still captures in 8 bits.
- An HDR program (HDR recordings and streams) is not part of this: no
  canvas is HDR and no encoder is given metadata.
- Tested on this machine with the system's HEVC, VP9 and AV1 decoders on
  three small clips of known codes, and with synthetic P010 samples for
  devices. The scRGB pass is compared with the CPU on WARP, and
  Windows.Graphics.Capture was seen to give half-float surfaces the pass
  draws. No HDR capture card was opened and no HDR display was captured. Where a decoder is not
  installed, the test checks the refusal and skips.

## Compliance and license notes

No new dependency. The clips are generated by FFmpeg from its own test
sources; `crates/capture/tests/fixtures/hdr/README.md` says how.

## References

- ITU-R BT.2100, BT.2390, BT.2408; SMPTE ST 2084, ST 2086; CTA-861.3.
- Microsoft, `MF_MT_TRANSFER_FUNCTION`, `MF_MT_VIDEO_PRIMARIES`,
  `MF_MT_MAX_LUMINANCE_LEVEL` and the source reader.
