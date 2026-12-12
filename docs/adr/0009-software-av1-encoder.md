# ADR-0009: Software AV1 encoder (rav1e) as the cross-platform fallback

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1e, 2.2, 7.1. Implements the port of
  [ADR-0005](0005-encoder-abstraction.md).
- **Supersedes / superseded by:** none

## Context

Every encoder so far was a fixture. A real encoder is needed before a
muxer can produce a file that `ffprobe` accepts, and that validation has
to run in CI. The candidates:

- **Hardware through OS frameworks** (Media Foundation, VideoToolbox,
  VA-API): fast and covered by the platform's codec licensing, but each
  only exists on one OS and needs real GPUs, which CI runners lack.
- **x264 / x265**: GPL. Incompatible with the Source Available license.
- **openh264** (BSD-2): H.264 patent royalties are only covered when
  Cisco's prebuilt binary is used; building it from source moves that
  obligation to us. `TASK.md` flags it for review.
- **rav1e** (BSD-2): pure Rust AV1, royalty-free codec, builds and runs
  everywhere, but too slow for real time at high resolutions.

## Decision

Adopt **rav1e 0.8.1** from crates.io as the software AV1 backend
(`Rav1eBackend`, id `software.rav1e`) in `openrecord-encoding`. It is the
fallback that runs on every platform and in CI. Real-time recording uses
hardware backends, starting with Media Foundation on Windows (a later
ADR).

- Default features are disabled: `asm` requires `nasm` at build time and
  `binaries` pulls the command-line tool. Only `threading` is enabled. The
  dev profile builds rav1e at `opt-level = 3`, so debug tests stay fast.
- Input is 8-bit 4:2:0 on the CPU, I420 or NV12, planes stored one after
  the other.
- No frame reordering (`low_latency`), so packets come out in
  presentation order with `dts = pts`. The capability matrix refuses
  strict CBR and B-frames rather than approximating them.
- Each frame's timestamp travels as rav1e opaque data and comes back on
  its packet. `EnoughData` maps to `EncoderBusy`, which the encode loop
  already handles by draining and retrying.
- The encoder port gains `codec_config()`. rav1e returns the fixed 4-byte
  `av1C` header with empty `configOBUs`; the muxer appends the sequence
  header OBU from the first keyframe.

## Consequences

- `cargo deny` needed two changes. Its graph is now limited to the six
  shipped targets, so `cfg(fuzzing)` dependencies (rav1e's
  `libfuzzer-sys`) are no longer checked. RUSTSEC-2024-0436 (`paste`,
  unmaintained, compile-time proc-macro) is ignored by ID with its reason.
- AV1 in MP4 and Matroska is well supported by `ffprobe` and modern
  players, so the muxer can be validated in CI with this backend.
- rav1e is not a real-time path at 1080p60 and above; the UI must not
  offer it as the default for live work.

## Verification

13 tests in `openrecord-encoding`: 24 frames at 128×72 encoded in order
with keyframes exactly on a 12-frame GOP, a forced keyframe honoured,
NV12 input, the `av1C` header, refused configs and mismatched frames
(3.5 s in a debug build). `cargo clippy -D warnings`, the architecture
check and `cargo deny check` are clean.
