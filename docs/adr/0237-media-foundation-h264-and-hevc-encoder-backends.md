# ADR-0237: Media Foundation H.264 and HEVC encoder backends

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.1c.2 (H.264 and HEVC on other GPUs) and 7.2b
  (AMF, Quick Sync, VA-API, VideoToolbox); ADR-0005 (encoder port),
  ADR-0018 (NVENC), ADR-0062 (hardware encoder backends: selection,
  probing and loading), ADR-0097 (the shared settings check), ADR-0002
  (crate layering).
- **Code:** `crates/encoding/src/media_foundation.rs` and
  `crates/encoding/src/media_foundation/` (`choice.rs`, `mapping.rs`,
  `timeline.rs` pure; `com.rs`, `enumerate.rs`, `encoder.rs`,
  `backend.rs` Windows only); the shared bitstream helpers in
  `crates/media-core/src/bitstream.rs`; tests in
  `crates/encoding/tests/mf_video_software.rs` and the modules' unit
  tests.
- **Supersedes / superseded by:** none. It implements the Media
  Foundation rows of ADR-0062 and records where it departs from them.

## Context

ADR-0062 plans a Media Foundation backend for every Windows GPU that has
no vendor SDK backend here, and Microsoft's software H.264 encoder MFT as
the Windows software fallback for H.264. NVENC (ADR-0018) and rav1e
(ADR-0009) were the only encoders. The development machine registers,
for NV12 input, these encoder MFTs (read with `MFTEnumEx`, none opened):
AMD's H.264 and HEVC MFTs (twice each), NVIDIA's H.264 and HEVC MFTs,
Microsoft's AVC and HEVC DX12 MFTs (vendor `VEN_1414`), all hardware and
asynchronous; Microsoft's software H.264 encoder (`CLSID_MSH264EncoderMFT`)
and the HEVC Video Extensions encoder (`HEVCVideoExtensionEncoder`, a
Store package, listed with no CLSID attribute).

The rules of this work: tests open only Microsoft's software MFTs, never
a hardware one; no new crate; the `avcC` and `hvcC` builders lived in
`openrecord-nvenc`, which another adapter may not depend on (ADR-0002).

## Decision

### 1. Two backends, hardware listed first

- `hardware.media-foundation` opens the hardware MFT of the pipeline
  adapter's PCI vendor (`MediaFoundationBackend::for_vendor`), else the
  first hardware MFT `MFTEnumEx` lists with
  `MFT_ENUM_FLAG_SORTANDFILTER` (by merit). Its descriptor's kind follows
  the vendor (`HardwareNvidia`, `HardwareAmd`, `HardwareIntel`, else
  `HardwareOther`), which is how AMD AMF and Intel Quick Sync encoders are
  reached when their drivers register MFTs.
- `software.media-foundation` opens Microsoft's software H.264 encoder,
  and for HEVC `CMSH265EncoderMFT` or the HEVC Video Extensions encoder
  (known by its friendly name, as the Store package registers no CLSID).
  No other vendor's software MFT is opened.
- `describe_backends` returns the hardware descriptor first, then the
  software one, so a caller that takes the first descriptor accepting
  its config uses a hardware MFT when one is registered and the
  Microsoft software encoder otherwise. `MediaFoundationBackend::choice`
  says which backend and MFT a codec negotiates to.

On this machine, with no vendor preference, H.264 negotiates to AMD's
H.264 MFT and HEVC to AMD's HEVC MFT; with `for_vendor(0x10DE)` to
NVIDIA's. Neither was opened.

### 2. Settings through `ICodecAPI`, before the media types

`mapping::plan` turns a `VideoEncoderConfig` (already accepted by the
shared check of ADR-0097 against the descriptor and `choice::limits`)
into `ICodecAPI` values:

| Port | `ICodecAPI` |
| --- | --- |
| `ConstantBitrate` | `AVEncCommonRateControlMode` CBR (0), `AVEncCommonMeanBitRate`, `AVEncCommonBufferSize` (bits: rate x buffer ms / 1000) |
| `VariableBitrate` | PeakConstrainedVBR (1), mean and `AVEncCommonMaxBitRate` |
| `ConstantQuality` | Quality (3), `AVEncCommonQuality` = 100 - q x 100 / 51, rounded |
| `ConstantQuantization` | Quality (3), `AVEncVideoEncodeQP` = QP |
| preset | `AVEncCommonQualityVsSpeed` 0, 33, 50, 75, 100 (a hint: skipped when unsupported) |
| keyframe interval | `AVEncMPVGOPSize`; 0 (every frame a keyframe) becomes 1 |
| B-frames | `AVEncMPVDefaultBPictureCount`, set only when above 0; none at `ZeroLatency` |
| latency | `AVLowLatencyMode` on at `ZeroLatency`, and at `LowLatency` without B-frames |
| keyframe on request | `AVEncVideoForceKeyFrame` before the next input |

Every value but the quality-versus-speed hint is required: an MFT that
does not support it, or refuses its value, refuses the open with
`UnsupportedConfig` naming the property. The output type carries the
subtype, size, rate, square pixels, progressive scan, `MF_MT_AVG_BITRATE`
(the target, or 0.1 bit per pixel for the quality modes) and the profile
(H.264 High, HEVC Main); it is set before the NV12 input type. Scene-cut
detection has no common property and is left to each MFT.

### 3. Frames, packets, timestamps and the record

- Input: CPU NV12 frames, rows copied into a tightly packed sample.
- Output: one Annex B access unit per sample, `is_keyframe` from
  `MFSampleExtension_CleanPoint`.
- Timestamps: each frame goes in at its own time in 100 ns. The
  Microsoft H.264 encoder with B-frames stamps every output one frame
  duration later than its input; the first packet, always the first
  frame, gives that shift, and later packets are matched to the frame in
  flight nearest their time minus it, within half a frame, so every
  packet carries its frame's own `Timestamp`. Decoding times are the
  i-th fed frame's time minus `b_frames` frame durations, as for NVENC.
- Record: `MF_MT_MPEG_SEQUENCE_HEADER` of the output type, filtered to
  its parameter sets, built into `avcC` or `hvcC` by the helpers now in
  `openrecord_media_core::bitstream` (moved from `openrecord-nvenc`,
  which re-exports them and keeps its length-prefixed conversion, the
  only part that needs `bytes`). When an MFT gives no header at open
  (the HEVC Video Extensions encoder does not), a throwaway session of
  the same MFT and config encodes one grey frame and hands its record
  over, because consumers read the record right after open.

### 4. Synchronous and asynchronous MFTs

Synchronous MFTs (the Microsoft software encoders) follow the basic
processing model. Asynchronous MFTs (every hardware one) get
`MF_TRANSFORM_ASYNC_UNLOCK`, and their `METransformNeedInput`,
`METransformHaveOutput` and `METransformDrainComplete` events are read
without waiting (`MF_EVENT_FLAG_NO_WAIT`); `feed` waits at most two frame
durations for an input credit, reading outputs meanwhile, then returns
`EncoderBusy`; `flush` waits at most 10 s for the drain. A closed
session sends `MFT_MESSAGE_NOTIFY_END_STREAMING`, shuts the MFT down
through `IMFShutdown` and shuts down its activation object.

### 5. Where this departs from ADR-0062

- `MFTEnumEx` and the vendor ID, not `MFTEnum2` with
  `MFT_ENUM_ADAPTER_LUID`: two adapters of one vendor are not told
  apart, and the choice does not follow ADR-0060's pinned adapter.
- Hardware MFTs get CPU NV12 samples, with no `IMFDXGIDeviceManager`:
  no texture input yet, and each frame needs the readback ADR-0062
  section 5 counts for the software MFT.
- The descriptors are not probed: hardware MFTs are not activated to
  describe them. Both backends advertise NV12, the four rate controls,
  at most 4096 x 2304 and 120 fps; the hardware one offers no B-frames
  (the property is optional for them); the software one offers B-frames
  because the H.264 encoder takes them, although the HEVC Video
  Extensions encoder refuses them at open (`UnsupportedConfig`).
- Event polling with short sleeps instead of `BeginGetEvent` callbacks:
  simpler, and bounded, at the cost of up to 250 microseconds of extra
  latency per wait.

## Evidence

`cargo test -p openrecord-encoding --test mf_video_software` on Windows
11 (Microsoft software MFTs only; each stream decoded by ffmpeg 9.1 and
compared picture by picture with its input, 320 x 240 at 30 fps with
grain that changes every frame):

- H.264 CBR: 446 kbit/s for 400 and 1714 kbit/s for 1600 over 3 s,
  keyframes exactly every 30 frames with an SPS (High profile) before
  each IDR, the `avcC` record at open equal to the first keyframe's
  parameter sets, worst PSNR 32.0 dB, every picture closer to its own
  frame than to the next.
- H.264 with 2 B-frames (VBR): 58 of 60 packets out of presentation
  order, 38 B pictures by ffprobe, decoding times increasing and never
  after presentation times, worst PSNR 32.3 dB; with 6 frames skipped
  and up to 4 ms of jitter, every packet keeps its frame's time, checked
  against the packet ffprobe decodes each picture from.
- Keyframes on request at frames 13 and 27 with a 300-frame GOP, and
  every frame a keyframe at interval 0.
- Quality 12 against 40: 627,614 against 14,441 bytes, 40.3 against
  32.2 dB; QP 16 against 40: 1,059,312 against 13,923 bytes, 47.8
  against 32.0 dB.
- HEVC (HEVC Video Extensions): 807 kbit/s for 800, keyframes every 30
  frames and on request at 45 with a VPS, the `hvcC` record at open
  equal to the first keyframe's parameter sets, worst PSNR 32.1 dB.
- Refusals: AV1, an odd width, another backend's ID, a frame of another
  size or too short, a frame after `flush`.
- Negotiation: Media Foundation's two descriptors, then rav1e's.
- Unit tests: the choice and descriptors, the `ICodecAPI` plan, the
  timeline (shift, reorder, half-frame bound).

## Not verified

- Every hardware MFT: none was opened, so the asynchronous path, CPU
  NV12 into hardware MFTs, their `ICodecAPI` support and their records
  are untested; AMD AMF and Intel Quick Sync through Media Foundation
  included. A hardware session that fails to open is not retried on the
  software backend inside this port.
- B-frames on the HEVC Video Extensions encoder (refused), and HEVC on
  machines without that Store package (the test prints `SKIPPED`).
- A build on Linux or macOS: the pure modules are written to compile
  there, but no such build was run.
- The app does not offer these backends yet: `windows_encoders` in
  `apps/desktop/src/recording.rs` must push `MediaFoundationBackend`
  (after NVENC, before rav1e).
- 1080p and larger sizes, and the per-frame cost of the NV12 copy.

## Consequences

- Positive: H.264 and HEVC on any Windows machine, through the
  Microsoft software encoders, and a path to every vendor's hardware
  encoder without a vendor SDK; one more software H.264 fallback beside
  rav1e's AV1.
- Negative: hardware MFTs run without the GPU texture path and without
  verification; the descriptors are fixed, not probed.
- Follow-ups: open each hardware MFT on its vendor's machine (the tests
  of ADR-0062 section 14), `MFTEnum2` with the adapter LUID, the
  `IMFDXGIDeviceManager` texture input, and probed descriptors.
