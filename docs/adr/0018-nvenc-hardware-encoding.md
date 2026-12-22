# ADR-0018: NVENC hardware encoding, and H.264/HEVC in fragmented MP4

- **Status:** accepted (2026-12-12). Implemented: the pure modules,
  the run-time loader, `sys.rs`, the session, the encoder, the
  `EncodingPort` backend and the H.264/HEVC muxer. The owner approved
  the FFI source below. Verified on an RTX 3090 Ti (see "Verification").
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.6b and 5. Implements a backend of
  [ADR-0005](0005-encoder-abstraction.md) on the shared Direct3D 11
  device of [ADR-0017](0017-gpu-texture-interop.md). Extends the muxer of
  [ADR-0010](0010-fragmented-mp4-muxer.md).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0050 (one copy per packet and no allocation per
  frame in the readout); ADR-0052 (adaptive quantization and lookahead
  in the mapping table).

## Context

The only encoder today is rav1e (ADR-0009): software AV1, far from real
time at 1080p60. The GPU path of ADR-0017 ends with NV12 textures on one
Direct3D 11 device. The encoder must read them there, without a copy to
the CPU, and the muxer must store what it produces.

Constraints:

- **Layering (ADR-0002).** The encoder is an adapter. It may use the
  `openrecord-gpu` crate (the `GpuInterop` layer of ADR-0017) but no
  other adapter. `openrecord-encoding` is `#![forbid(unsafe_code)]` and
  stays so.
- **No SDK on disk.** Nothing may be downloaded: no NVIDIA Video Codec
  SDK, no `nvEncodeAPI.h`, no import library. The driver ships
  `nvEncodeAPI64.dll` in System32; it can be loaded at run time.
- **The ABI is C structs.** The API is a table of function pointers that
  take large versioned structures. A wrong field offset corrupts memory
  instead of returning an error.
- **Every platform builds.** Linux and macOS CI must still compile and
  test the crate; NVENC exists there too, but this decision covers
  Windows only.
- **Containers.** The muxer writes AV1 only. H.264 and HEVC need their
  own sample entries (`avc1`/`avcC`, `hvc1`/`hvcC`) and samples with
  length prefixes instead of Annex B start codes.
- **This machine.** NVIDIA RTX 3090 Ti (Ampere: H.264 and HEVC encode,
  no AV1 encode), driver 621.40, `nvEncodeAPI64.dll` present. No
  ffprobe; Media Foundation's H.264 decoder and the Store HEVC extension
  are installed.

## Decision

### A new adapter crate, `openrecord-nvenc`

`crates/nvenc` (package `openrecord-nvenc`, layer `Adapter`) holds the
NVENC backend. It depends on `openrecord-application`,
`openrecord-media-core`, `async-trait`, `bytes` and `tracing` and, on
Windows only, `openrecord-gpu` and `windows`.

- Pure modules compile and are unit-tested on every platform: Annex B
  and parameter-set parsing, `avcC`/`hvcC` building, the mapping of
  `VideoEncoderConfig` to NVENC settings, decoding-timestamp synthesis,
  and the mapping of `NVENCSTATUS` codes to `EncoderError`.
- The FFI, the library loader and the session are `cfg(windows)`. Only
  these modules may use `unsafe`; every block states why it is sound.

### Runtime loading and API version

- `LoadLibraryExW("nvEncodeAPI64.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)`,
  then `GetProcAddress` for `NvEncodeAPIGetMaxSupportedVersion` and
  `NvEncodeAPICreateInstance`. The library stays loaded for the life of
  the process (`OnceLock`).
- The crate speaks NVENC API 13.0. The driver must report a maximum
  version of at least `(13 << 4) | 0`. The SDK 13.0 Read Me requires
  driver 570 or newer. On this machine (driver 621.40) the library
  reports API 13.1 (`library::tests`).
- Failures are clear and typed:
  - no DLL: `EncoderError::InitializationFailed("NVENC is not
    available: nvEncodeAPI64.dll was not found in System32 (an NVIDIA
    driver 570 or newer is required)")`;
  - an older driver: the same error kind, naming both versions;
  - in both cases `NvencBackend::describe_backends` returns no NVENC
    descriptor, so callers fall back to the CPU path.

### The FFI

`crates/nvenc/src/sys.rs` declares only the structures, constants,
GUIDs and entry points that the backend uses, for API 13.0.

- Source: transcribed from the MIT-licensed crate `nvenc` 0.1.0
  (`src/sys`), read on docs.rs, for field order, structure versions and
  GUIDs. Sizes, offsets and enum values were checked against the
  `bindgen` layout tests of `nvidia-video-codec-sdk` 0.4.0 (MIT, API
  12.1), also read on docs.rs. Where they differ the `bindgen` values
  are used: `nvenc` 0.1.0 omits two `NV_ENC_CAPS` values, so its later
  caps are shifted, and its two status enums disagree on
  `INVALID_EVENT`/`INVALID_PARAM`. Its MIT notice is kept in the file
  header. The crate is not a dependency: its function table keeps
  `nvEncGetEncodeCaps`, `nvEncGetInputFormats` and
  `nvEncGetSequenceParams` private, `NV_ENC_LOCK_BITSTREAM`'s
  `outputTimeStamp` and `pictureType` are private, and its safe layer
  panics.
- Safety net:
  - every structure version is computed with the header's
    `NVENCAPI_STRUCT_VERSION` rule, so a version mismatch is reported by
    the driver as `NV_ENC_ERR_INVALID_VERSION`;
  - compile-time `size_of`/`offset_of` assertions pin the layout;
  - three structures grew 8 bytes between API 12.1 and 13.0, so every
    structure handed to the driver is followed by 256 bytes of slack
    (`Guarded<T>`), zero in production;
  - a live smoke test (`nvenc_live::smoke`) fills that slack with
    `0xA5` canaries and fails if any call changes it, and checks fields
    it can predict (versions, profile GUIDs, enums, caps, the preset,
    the SPS colour fields). No code builds on the FFI before this gate
    passes.

### Session: synchronous mode on the shared device

- `nvEncOpenEncodeSessionEx` with `NV_ENC_DEVICE_TYPE_DIRECTX` and the
  `ID3D11Device` of the pipeline's `D3d11Device` (ADR-0017). No second
  device, no shared handles.
- Synchronous mode (`enableEncodeAsync = 0`):
  - `feed`: under the context guard, register the texture if new, map
    it, `nvEncEncodePicture`. `NV_ENC_ERR_NEED_MORE_INPUT` means the
    picture is queued (B-frames).
  - `drain`: outside the guard, `nvEncLockBitstream` with
    `doNotWait = 0` in submission order, copy the payload into `Bytes`,
    unlock, unmap, and drop the frame's texture.
  - `flush`: an end-of-stream picture (`NV_ENC_PIC_FLAG_EOS`), then
    drain everything.
- Bitstream ring: `1 + B-frames + 2` buffers, at least the guide's
  `1 + N_B`. When every buffer is in flight, `feed` returns
  `EncoderError::EncoderBusy`; the encode loop drains and retries.
- The encoder thread may block in `drain` on the GPU for one submitted
  picture. This is bounded and documented in
  `docs/architecture/threading.md`.
- Asynchronous mode (completion events and a second thread, Windows
  only) is deferred. Measured latency decides whether it is needed.

### Input textures

- Inputs are `VideoFrame::Gpu` NV12 frames whose handle is a `"d3d11"`
  texture of the same device (checked with `PooledTexture::from_handle`).
  CPU frames are refused with `EncoderError::InvalidFrame`.
  `VideoEncoder::input_storage` reports `Gpu { backend: "d3d11" }`, so
  `Recording::start` refuses a CPU converter in front of it (ADR-0017).
- Textures are registered once (`NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX`,
  `NV_ENC_BUFFER_FORMAT_NV12`) and cached by texture pointer while the
  cache holds a COM reference. All are unregistered when the encoder
  drops. The compositor's output pool hands out the same few textures
  again and again, so registration happens a handful of times per
  session.
- The encoder keeps the frame's `PooledTexture` alive while the texture
  is mapped or in flight. The pool reuses it only after that.
- A texture that is still mapped when it is submitted again (the canvas
  repeats its last frame while B-frames are pending) is first copied
  into an encoder-owned NV12 texture.
- Ordering: the compositor flushes its passes on the same immediate
  context before publishing the frame. The live decode check verifies
  that no stale or torn frame reaches the bitstream.

### Configuration mapping

| `VideoEncoderConfig` | NVENC |
| --- | --- |
| `codec` | H.264 or HEVC; anything else is `UnsupportedConfig` |
| `input_pixel_format` | NV12 only (P010 later) |
| `preset` | UltraFast P1, Fast P3, Balanced P4, HighQuality P6, Placebo P7 |
| `latency` | ZeroLatency ultra-low-latency tuning, LowLatency low-latency tuning, Balanced and HighQuality high-quality tuning |
| `ConstantBitrate` | CBR, VBV buffer = bitrate × `buffer_ms` |
| `VariableBitrate` | VBR with average and maximum |
| `ConstantQuality` | VBR with `targetQuality`, no bitrate target |
| `ConstantQuantization` | constant QP for I, P and B |
| `gop.keyframe_interval_frames` | `gopLength` and `idrPeriod` |
| `gop.max_b_frames` | `frameIntervalP = B + 1` when the caps allow it, else `UnsupportedConfig`; B-frames are not used as references |
| `color_space` | VUI primaries, transfer, matrix and full-range flag |

- The base is `nvEncGetEncodePresetConfigEx(preset, tuning)`; the
  table overrides it. Profiles: H.264 High, HEVC Main.
- Caps are checked when the session opens: minimum and maximum size,
  B-frames. `ZeroLatency` with B-frames is refused.

### Bitstream, timestamps and codec configuration

- Packets are Annex B, as the driver writes them.
- `is_keyframe` is true for IDR pictures. `inputTimeStamp` is the
  submission index; `outputTimeStamp` maps each packet back to the
  frame's own `pts`.
- `dts` of the i-th packet (decode order) is the `pts` of the i-th
  submitted frame minus the reorder delay (`max_b_frames` frame
  durations). For the canvas loop's constant-rate frames this keeps
  `dts` increasing and at most `pts`; without B-frames `dts == pts`.
  Where the canvas left slots empty (a stall), `dts` is the
  `pts` of the frame submitted `max_b_frames` places earlier, the same
  value at a constant rate, so both properties hold there too.
- `codec_config()` is ready as soon as the session opens, because
  `Recording::start` reads it before the first frame. It is built from
  `nvEncGetSequenceParams`:
  - `avcC`: profile, compatibility and level from SPS bytes 1 to 3,
    `lengthSizeMinusOne = 3`, the SPS and PPS; for the High profiles,
    `chroma_format` and bit depths from a parse of the SPS;
  - `hvcC`: the 12-byte `general_profile_tier_level` from the SPS
    (emulation prevention removed), `chromaFormat`, bit depths, the
    temporal layer fields, and arrays of VPS, SPS and PPS.
- `request_keyframe` sets `NV_ENC_PIC_FLAG_FORCEIDR |
  NV_ENC_PIC_FLAG_OUTPUT_SPSPPS` on the next picture.

### Error mapping

- A failing call first checks the device: when `GetDeviceRemovedReason`
  reports a removal, the error is `EncoderError::DeviceLost`.
- When the session opens, failures are `InitializationFailed` with the
  driver's `nvEncGetLastErrorString` text (it holds no secret), except
  unsupported parameters, which are `UnsupportedConfig`. The GeForce
  limit on concurrent sessions surfaces here.
- While encoding: `NV_ENC_ERR_ENCODER_BUSY` and `NV_ENC_ERR_LOCK_BUSY`
  are `EncoderBusy`; device errors are `DeviceLost`; everything else is
  `BackendError { backend: "hardware.nvenc", .. }`.
- The recording fails; complete fragments stay readable (ADR-0013).
  Transparent recovery is out of scope.

### H.264 and HEVC in fragmented MP4

`Fmp4Writer` accepts AV1 (unchanged), H.264 and HEVC.

- Sample entries: `avc1` with `avcC`, `hvc1` with `hvcC`, each with the
  `colr` `nclx` box the AV1 entry already carries. The `ftyp`
  compatible brands are `iso6`, `mp41` and, for H.264, `avc1`.
- Samples: Annex B becomes 4-byte length prefixes. Access unit
  delimiters (H.264 type 9, HEVC type 35) and filler data (H.264 12,
  HEVC 38) are dropped. `avc1` and `hvc1` keep parameter sets in the
  sample entry only, so in-band SPS, PPS and VPS are compared byte for
  byte with the configuration record and then dropped. A mismatch is a
  `MuxError`, never silent.
- When B-frames make the first sample's composition offset positive, an
  edit list (`edts`/`elst`) with `media_time` equal to that offset makes
  presentation start at zero.
- Fallback, not needed: files with B-frames decode in Media Foundation
  with every picture in place (see "Verification").

### Selection

GPU or CPU is chosen by which adapters the composition root builds
(ADR-0017): `D3d11Compositor` and `NvencBackend` on the GPU path,
`CpuConverter` and `Rav1eBackend` on the CPU path. The CPU path is
unchanged and remains the fallback.

## Verification

On an RTX 3090 Ti, driver 621.40 (NVENC API 13.1), 2026-12-12:

- `nvenc_live::smoke`: H.264 and HEVC list their profile, P1 to P7 and
  NV12; AV1 is not listed (Ampere). Caps read: H.264 145x49 to
  4096x4096, 7 B-frames; HEVC 129x33 to 8192x8192, 5 B-frames, 10-bit.
  Encoding 12 pictures of 256x144 gives SPS, PPS (and VPS) and an IDR
  first, one packet per picture, increasing decoding times, and packets
  out of display order exactly when B-frames are on. The SPS signals
  BT.709 primaries, transfer and matrix, limited range. No canary byte
  changed.
- `nvenc_clips_live`: 60 frames of a moving bar, composed on the GPU,
  encoded, written as fragmented MP4 and decoded by Media Foundation,
  for H.264 and HEVC at 256x144 and 1920x1080, with and without
  B-frames. Every picture decodes at the canvas size with the bar edges
  exactly where its frame put them, including frame 20, which re-sends
  frame 19's texture.
- `hw_codec_fixtures` scans the committed 10-frame clips on every
  platform; ffprobe decodes them where `OPENRECORD_REQUIRE_FFPROBE=1`
  (the Linux CI runner). First run: GitHub Actions run 49011673119, ubuntu-latest, both
  clips decoded with codec, size, 10 frames, 0.333 s and BT.709 limited
  range as expected.
- Live 1080p60 recordings of the screen: `docs/benchmarks.md`.

## Options considered

### Media Foundation hardware encoder MFTs

- Pros: vendor-neutral (NVIDIA, AMD and Intel ship MFTs), documented by
  Microsoft, takes Direct3D 11 textures through a DXGI device manager.
- Cons: an extra asynchronous MFT event model and fewer controls (no
  NVENC presets or tuning). Behaviour differs per vendor driver.
- Verdict: future vendor-neutral option, together with AMD AMF and
  Intel QSV.

### The `nvenc` crate (0.1.0) as a dependency

- Pros: MIT, targets API 13.0, loads the library at run time.
- Cons: the entry points and fields this backend needs are private
  (caps, input formats, sequence parameters, output timestamp, picture
  type); its safe layer panics; edition 2024 and `windows` 0.62, a fifth
  `windows` version in `Cargo.lock`.
- Verdict: not a dependency. Its layouts are the transcription source.

### `nvidia-video-codec-sdk`, `nvenc-sys`, `rave-nvcodec`, `shiguredo_nvcodec`

- Cons: they need CUDA (`cudarc`), link the library at build time, or
  run `bindgen` on local SDK headers, which this project cannot
  download.

### Asynchronous mode

- Pros: the encoder thread never blocks on the GPU.
- Cons: Windows-only completion events and a second thread per
  session; more states to get wrong.
- Verdict: deferred until latency measurements ask for it.

## Consequences

- Hardware H.264 and HEVC on NVIDIA GPUs, reading the compositor's
  textures directly. The recording use case is unchanged; only the
  adapters differ.
- The NVENC ABI is maintained by hand. A new API version means a new
  transcription, new layout assertions and the smoke test again.
- `openrecord-encoding` stays free of `unsafe`. The new unsafe code is
  confined to `crates/nvenc` (FFI and session).
- Not covered: other GPU vendors, NVENC on Linux, hybrid and multi-GPU
  systems, device-loss recovery, AV1 encode (Ada and newer), 10-bit,
  HDR metadata.
- Follow-up: wiring the GPU path in the desktop application, live
  pipeline measurements (ADR-0017 step 4), vendor-neutral encoders.

## Compliance and license notes

- `crates/nvenc/src/sys.rs` contains layouts transcribed from `nvenc`
  0.1.0 (MIT) and checked against `nvidia-video-codec-sdk` 0.4.0 (MIT).
  The notice is kept in that file, and `NOTICE` lists both.
- `nvEncodeAPI64.dll` is part of the NVIDIA display driver. It is loaded
  from System32 at run time and never redistributed.
- H.264 and HEVC are patent-encumbered formats. The hardware encoder is
  licensed with the GPU; distributing recordings is the user's matter.
- No new crates.io dependency: `windows` 0.101 gains the
  `Win32_System_LibraryLoader` feature in this crate, and dev-only Media
  Foundation features for the decode tests.

## References

- NVIDIA, NVENC Video Encoder API Programming Guide 13.0 (loading,
  sessions on DirectX devices, synchronous mode, `NEED_MORE_INPUT`,
  registering resources, EOS, sequence parameters, forcing IDR, buffer
  counts, threading, recommended settings):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/index.html>
- NVIDIA, NVENC Application Note 13.0 (capabilities per GPU generation):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-application-note/index.html>
- NVIDIA, Video Codec SDK 13.0 Read Me (driver 570 or newer):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/read-me/index.html>
- `nvenc` 0.1.0 source, MIT (transcription source of `sys.rs`):
  <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/structs.rs>,
  <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/version.rs>,
  <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/function_table.rs>
- Microsoft, `LoadLibraryExW` (`LOAD_LIBRARY_SEARCH_SYSTEM32`):
  <https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw>
- ITU-T H.264 (SPS syntax, 7.3.2.1.1; NAL unit header, 7.3.1; Annex B
  byte stream) and ITU-T H.265 (SPS syntax, 7.3.2.2;
  `profile_tier_level`, 7.3.3; NAL unit header, 7.3.1.2; Annex B). The
  parsers follow this syntax; they were not checked line by line against
  the published texts during this work.
- ISO/IEC 14496-15 (`avcC` and `hvcC` records) was not available to
  read. The record layouts follow their widely implemented form and
  are verified empirically: Media Foundation decodes the files on this
  machine (`nvenc_clips_live`), and ffprobe decodes the committed clips
  on the Linux CI runner (`hw_codec_fixtures`).
