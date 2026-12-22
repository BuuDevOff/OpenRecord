# ADR-0098: FLAC and PCM in Matroska

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.4b (the container side of FLAC and PCM) and
  7.5i (the codec and container matrix). Code in
  `crates/muxing/src/lossless.rs`, `crates/muxing/src/matroska.rs`,
  `crates/muxing/src/matroska_scan.rs`,
  `crates/audio-codecs/src/lpcm.rs` (`wave_format_ex`) and
  `crates/application/src/ports/muxing/compatibility.rs`. Tests in those
  files and in `crates/muxing/tests/lossless_mkv_ffmpeg.rs`. Builds on
  [ADR-0070](0070-classic-mp4-and-mov-writers.md) (the Matroska writer
  and the matrix) and [ADR-0080](0080-flac-and-pcm-encoders.md) (the
  encoders).

## Context

ADR-0080 encodes FLAC and PCM, but no writer took them: the matrix said
"not written" for every container. Matroska defines `A_FLAC` and
`A_PCM/INT/LIT` / `A_PCM/FLOAT/IEEE`, so it is the natural first home.

FLAC carries everything a writer needs in its `fLaC` record. PCM does
not: a PCM writer needs integer or float samples and their bit depth,
which `AudioTrackConfig` does not carry, and the muxing and encoding
ports are frozen. ADR-0080 had the backend identifier carry the layout,
but that identifier never reaches the muxer.

## Decision

### The PCM codec configuration record is a `WAVEFORMATEX`

`PcmEncoder::codec_config` returns the 18-byte `WAVEFORMATEX` of its
format (`wave_format_ex`): format tag 1 (`WAVE_FORMAT_PCM`) or 3
(`WAVE_FORMAT_IEEE_FLOAT`), channels, sample rate, average bytes per
second, block alignment, bits per sample, and 0 extra bytes,
little-endian. This replaces ADR-0080's "no codec configuration record"
for PCM. It reaches the muxer the same way the AAC and FLAC records do,
through `AudioTrackConfig::codec_config`, so no port changes. The record
is the one WAV files and Windows use, documented and unambiguous; a
private format would have had to be documented as well.

The muxer reads the plain form (16 or 18 bytes) and
`WAVEFORMATEXTENSIBLE` whose sub-format is PCM or IEEE float. It takes
integers of 16, 24 or 32 bits and floats of 32 or 64 bits; 8-bit samples
(unsigned in WAV) and padded samples (fewer valid bits than stored) are
refused. The block alignment and the bytes per second must agree with
the channels and bits.

### Matroska mappings

| Track | `CodecID` | `CodecPrivate` | `BitDepth` |
|---|---|---|---|
| FLAC | `A_FLAC` | the `fLaC` record as the encoder gives it | from STREAMINFO |
| PCM, integers | `A_PCM/INT/LIT` | none | 16, 24 or 32 |
| PCM, floats | `A_PCM/FLOAT/IEEE` | none | 32 or 64 |

Before anything is written, the record's rate and channels must equal the
track's (STREAMINFO for FLAC, the `WAVEFORMATEX` for PCM); a missing or
malformed record is refused with a sentence saying what is missing. A PCM
block must hold whole sample frames. Neither codec has a delay, so no
`CodecDelay` or `SeekPreRoll` is written.

The FLAC record is the one the encoder gives when it opens, with frame
sizes and sample count 0 ("unknown", as RFC 9639 allows): the Matroska
header is written before the stream ends, and players take it.

Each packet's duration counts its samples: PCM bytes over the frame size,
or the block size in a FLAC frame header (RFC 9639 §9.1.1). A short last
packet ends the `Duration` where its samples end.

### The matrix

FLAC and PCM become "yes" in MKV. MP4, fragmented MP4 and MOV stay "not
written" and now point to Matroska; WebM stays "no (format)" and points
to Matroska too. `Codec::encoded_by` names the encoders of ADR-0080
("Open Record (software, every platform)"). The tables of
`docs/formats.md` and ADR-0070 follow, as their test requires.

### Reading back

`scan_matroska` reads the document type, the tracks (codec ID, private
data, delay, rate, channels, bit depth) and the blocks of a written or
cut Matroska file, so tests check what was written without a demuxer. It
refuses laced blocks, which the writer never writes.

## Consequences

- A FLAC or PCM track goes into MKV next to any video or other audio
  track the writer takes, through `Muxer::open`.
- Verified: unit tests of the record parsers, the mappings, PCM frame
  checks, durations and cut files; `lossless_mkv_ffmpeg.rs` encodes tones
  with the real FLAC and PCM encoders, writes MKV through `Muxer::open`,
  reads it back with `scan_matroska` (payloads equal to the packets), and
  has FFmpeg decode it with CRC checks on. PCM comes back bit for bit as
  16-bit, 24-bit and 32-bit float, at 44.1, 48 and 96 kHz, 1, 2 and 6
  channels; FLAC at 16 and 24 bits decodes to exactly what the PCM
  encoder writes for the same input; a file with a FLAC and a PCM track
  decodes both. Without FFmpeg on PATH the decoder part prints `SKIPPED`
  unless `OPENRECORD_REQUIRE_FFMPEG=1`.
- Not done: FLAC and PCM in MP4 (`fLaC`/`dfLa`, `ipcm`/`fpcm` or `lpcm`)
  and MOV; recordings do not offer MKV yet, so no recording writes these
  tracks; players other than FFmpeg were not checked; Matroska recovery
  (ADR-0025) was not checked with these tracks.
- The channel order of 5.1 and 7.1 PCM and FLAC is still the engine's
  (ADR-0080): no channel mask is written, and the order was not compared
  with what players expect.
