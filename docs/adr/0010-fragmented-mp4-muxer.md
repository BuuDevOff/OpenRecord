# ADR-0010: Fragmented MP4 muxer written in-house

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.1, 7.8, 8.1. Consumes the packets of
  [ADR-0005](0005-encoder-abstraction.md) and
  [ADR-0009](0009-software-av1-encoder.md).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0022 (the muxer also writes files with several
  tracks; a file with exactly one video track is written as before).

## Context

Encoded packets have to end up in a file that players and editors open,
and a recording must survive a crash or a power cut. A classic MP4 writes
its sample index (`moov`) at the end: if the process dies first, the file
is unreadable. The options:

- **FFmpeg's libavformat**: complete and battle-tested, but LGPL/GPL
  depending on the build, a large C dependency to ship and sign on three
  platforms, and its I/O model does not fit our bounded, owned threads.
- **Existing Rust crates** (`mp4`, `mp4-rust`, `mp4san`, `re_mp4`):
  either read-only, unmaintained, missing AV1 or fragmentation, or
  allocate the whole file in memory.
- **Writing the boxes ourselves**: ISO BMFF is a small, stable format.
  The subset we need (one track, fragments, AV1 sample entry) is a few
  hundred lines, testable byte by byte, with no new dependency.

## Decision

Write ISO BMFF in-house, in the `openrecord-muxing` crate, behind a
synchronous `MuxingPort` / `ContainerWriter` port in
`openrecord-application`.

- **Fragmented MP4 is the recording container.** An init segment
  (`ftyp` major brand `iso6`, compatible `iso6`, `mp41`, `av01`; `moov`
  with `mvex`/`trex`) is written when
  the first keyframe arrives, then one fragment (`moof` + `mdat`) per GOP.
  A fragment is cut earlier when it would exceed the maximum fragment
  duration (2 s by default), and is written as soon as the next packet
  closes it. A crash loses the fragment in progress: about 2 s of
  continuous video. A source that delivers frames only on change
  (Windows.Graphics.Capture) can keep a fragment open longer, so a
  time-based flush or a constant-rate canvas clock is a prerequisite of
  crash resistance (`TASK.md` 8.2a).
- `tfhd` uses `default-base-is-moof`; `trun` carries the data offset and
  each sample's duration, size and flags, plus signed composition offsets
  (version 1) only when a sample has one.
  `mdat` switches to the 64-bit `largesize` form above 4 GiB.
- The track starts at zero: the first packet's decoding time is the
  origin. Decoding times must strictly increase; the stream must start
  with a keyframe.
- **AV1 binding** (AV1 Codec ISO Media File Format Binding): the `av01` sample entry carries an
  `av1C` record built from the encoder's 4-byte header plus the sequence
  header OBU taken from the first keyframe. Temporal delimiter OBUs are
  stripped from samples, as the binding requires. The entry also carries
  a `colr` box (`nclx`) with the ITU-T H.273 code points and range of the
  track's color space, matching what the encoder signals in the
  bitstream.
- The writer owns its `Box<dyn Write + Send>` sink. The port is
  synchronous because the mux loop runs on its own thread
  (ADR-0007); there is nothing to await.
- `ffprobe` validates our files in CI: the Linux runner installs ffmpeg
  and sets `OPENRECORD_REQUIRE_FFPROBE=1`, which turns a missing
  `ffprobe` into a failure instead of a skip.

## Consequences

- The box code is ours to maintain and fuzz (`TASK.md` 7.x fuzzing).
- Audio tracks, H.264/HEVC sample entries (`avcC`, `hvcC`), Matroska and
  WebM, and remuxing a finished fragmented file into a classic MP4 with
  `moov` first are later items.
- Fragments are the recovery unit of section 8: a reader can stop at the
  last complete `moof` + `mdat` pair.

## Verification

- 14 unit tests in `openrecord-muxing`: box framing, `largesize`, OBU
  parsing and LEB128, temporal delimiter stripping, sequence header
  extraction, one fragment per GOP, the `av1C` record, zero-based
  timestamps and split long GOPs, rejected streams and calls.
- `tests/tests/av1_fmp4.rs`: 60 rav1e frames at 160×90 muxed into a
  4,125-byte file of 2 fragments and 2 s.
- CI run on commit `f953534` (Ubuntu, ffmpeg 8.0.1,
  `OPENRECORD_REQUIRE_FFPROBE=1`): the test's assertions on the JSON
  report of `ffprobe -count_frames` pass: `av1`, 160×90, `30/1`, all 60
  frames decoded, duration within 50 ms of 2 s. The report itself is not
  in the log, because cargo captures the output of passing tests.
  Windows and macOS skip the decode check because their runners have no
  ffprobe.
- The same test also asserts that ffprobe reads BT.709 primaries, transfer
  and matrix and limited (`tv`) range.

## Revisions

- 2026-12-12: corrected the crash-loss bound (it holds for continuous
  frames only) and the wording of the CI evidence; added the `colr` box.
- 2026-12-12: [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md)
  keeps frames continuous with a constant-rate canvas, which bounds the
  loss for on-change sources too, and adds a scanner for the readable
  prefix of a cut file.
