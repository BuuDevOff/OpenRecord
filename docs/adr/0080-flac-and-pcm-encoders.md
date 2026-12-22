# ADR-0080: FLAC and PCM encoders in Rust

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.4b (the FLAC and PCM part). Code in
  `crates/audio-codecs/src/flac.rs`, `crates/audio-codecs/src/lpcm.rs`,
  `crates/audio-codecs/src/pcm.rs` (`PcmSample`, `I24`) and
  `crates/audio-codecs/src/lib.rs` (the registry). Tests in
  `crates/audio-codecs/src/flac/tests.rs`, `crates/audio-codecs/src/lpcm.rs`
  and `crates/audio-codecs/tests/flac_pcm_ffmpeg.rs`. Builds on
  [ADR-0022](0022-multitrack-audio-encoding-and-output.md) (the audio
  encoder port, its timing contract and `PcmTimeline`).
- **Amended by:** ADR-0098 (PCM gets a `WAVEFORMATEX` codec
  configuration record, replacing "no codec configuration record");
  ADR-0226 (LPC subframes, replacing "No LPC", and a FLAC decoder in the
  crate in place of the unit tests' reader).

## Context

The container matrix places FLAC and PCM tracks, but nothing encodes
them. Both are simple enough to write without a native library or a new
dependency. The encoding port is frozen: `AudioEncoderConfig` carries a
codec, a sample rate, a channel count and a bitrate, but no bit depth or
sample format, which PCM and FLAC need.

## Decision

### One backend per sample layout

The registry (`AudioCodecRegistry`) offers five portable backends next
to Media Foundation AAC, on every host, listed after AAC:

| Backend | Codec | Samples |
|---|---|---|
| `software.flac.s16` | FLAC | 16-bit |
| `software.flac.s24` | FLAC | 24-bit |
| `software.pcm.s16le` | PCM | signed 16-bit, little-endian |
| `software.pcm.s24le` | PCM | signed 24-bit, little-endian, 3 bytes |
| `software.pcm.f32le` | PCM | 32-bit float, little-endian |

The backend identifier carries the layout the config cannot. Each opens
with `codec` set to its codec, 1 to 8 channels, and up to 655,350 Hz
(FLAC) or 384,000 Hz (PCM); the bitrate is ignored.

### Input conversion

Input goes through `PcmTimeline` as for AAC (gaps become silence, overlaps
are dropped), now generic over `PcmSample`: `i16` (float × 32,767,
saturated, as before), `I24` (float × 8,388,607, saturated; 16-bit input
shifted by 8) and `f32` (floats pass through, so values above full
scale are kept; values that are not numbers become 0 and are counted).

### PCM packets

Packets of 1024 sample frames (`PCM_PACKET_SAMPLES`), the last one
shorter, each stamped with its first sample. No codec configuration
record: the container writer needs the layout, which the backend
identifier gives.

### FLAC frames

- A fixed-blocksize stream of 4096-sample blocks (`FLAC_BLOCK_SAMPLES`),
  the last one shorter; one packet per frame, stamped with its first
  sample (no delay).
- Subframes: constant, verbatim, or fixed predictor of order 0 to 4,
  whichever an estimate of the size says is smallest; residuals Rice
  coded in up to 2^8 partitions, with 5-bit parameters when one exceeds
  14; wasted bits stripped; stereo frames take the cheapest of
  left/right, left/side, right/side and mid/side. No LPC: it would
  compress more, at the cost of a quantised-coefficient search.
- Frame header with CRC-8, frame with CRC-16, frame numbers in the
  UTF-8-like coding; sample rates outside the table are coded in the
  header (kHz, Hz or tens of Hz) when they fit.
- `codec_config()` is `fLaC` followed by the STREAMINFO block (flagged
  as the last metadata block), so it followed by every packet is a
  `.flac` file. Matroska's `CodecPrivate` takes it as is; MP4's `dfLa`
  takes it without the 4-byte marker. Before `flush` the frame sizes and
  the sample count are 0 ("unknown", as RFC 9639 allows); after it they
  are filled in, for writers that can rewrite their header. The MD5
  signature is all zeros ("not computed").

## Consequences

- FLAC and PCM tracks can be encoded on every platform, with no native
  code; the container writers still refuse them (out of this change).
- A caller picks the layout by backend, not by config; a future port
  revision that carries a sample format could replace the five
  identifiers with two.
- Verified: a decoder in the unit tests checks both CRCs and every field
  on tones, noise, square waves, 1 to 8 channels and odd block sizes and
  rates; FFmpeg (with CRC checks on) decodes the FLAC files and reads
  the raw PCM back bit for bit, at 16 and 24 bits, 1, 2, 6 and 8
  channels, 44.1, 48 and 96 kHz. Without FFmpeg on PATH that test prints
  `SKIPPED` and passes, unless `OPENRECORD_REQUIRE_FFMPEG=1`.
- Not done: LPC subframes, the MD5 signature, and the channel order of
  5.1 and 7.1 (FLAC defines one; the engine's has not been compared).
