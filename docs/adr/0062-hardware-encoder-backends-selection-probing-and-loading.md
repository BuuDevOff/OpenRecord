# ADR-0062: Hardware encoder backends: selection, probing and loading

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1e.2b (Media Foundation, AMF, Quick Sync,
  VA-API and VideoToolbox backends), 2.1e.2, the openh264 audit item of
  section 2; ADR-0005 (encoder ports), ADR-0007 (encode loop), ADR-0009
  (software AV1 with rav1e), ADR-0017 (GPU texture interop), ADR-0018
  (NVENC); ADR-0060 (graphics backend per platform), ADR-0061 (media
  pipeline); `docs/licensing/codec-patents-and-redistribution.md`
  (codec patents).
- **Supersedes / superseded by:** none. ADR-0018 stays the decision for
  NVENC on Windows; this ADR places it in the selection order and adds
  the other backends.

## Context

ADR-0005 defines the encoder ports (`EncodingPort`, `VideoEncoder` with
`feed`, `drain`, `flush`, `request_keyframe`, `input_storage`;
`RateControlMode`, `GopConfig`, `LatencyMode`, `QualityPreset`;
`BackendKind` and `BackendDescriptor`). Two backends exist: rav1e
(ADR-0009), which encodes 1080p60 at under 4 frames per second with
more than 500 drops (`docs/benchmarks.md`), and NVENC H.264 and HEVC on
Windows reading the compositor's Direct3D 11 textures (ADR-0018):
59.1 to 60.0 frames per second at 1080p60, 0 dropped, latency p95 under
10 ms, process CPU 1 to 4 %, CBR within about 3 % of target.

`TASK.md` 2.1e.2b asks for Media Foundation, AMF, Quick Sync, VA-API
and VideoToolbox. The owner's rules: load at run time, download no SDK,
link no vendor library at build time, read every vendor fact from a
public page and record which. The development machine has an RTX 3090
Ti and an AMD Radeon iGPU on Windows 11; there is no Intel GPU, no
Linux and no macOS machine.

When this ADR was drafted, `git log --oneline main..wf/encoding-output`
printed nothing. When it was integrated, later on 2026-12-13, that
branch held four unmerged commits (`9b7b473`, an encode hot-path bench;
`f095622`, canvas pacing on arrival; `dcad1c0`, NVENC packets copied
once into an arena; `c747743`, per-frame encode timing), none of them
a new backend, and `git ls-tree wf/encoding-output docs/adr/` still
listed no ADR after 0031, so no backend ADR from that branch exists to
cite or narrow.

Limits of the frozen encoder port that shape this ADR:
`BackendDescriptor` describes a backend, not each codec it offers;
HDR is one `supports_hdr` flag; `VideoEncoderConfig` has
`input_pixel_format` and `color_space` but no HDR mastering metadata;
`BackendKind` mixes vendors and APIs (`HardwareAmd` next to
`HardwareVaApi`), so a Media Foundation encoder on an AMD adapter has no
exact kind; `EncodedPacket` has no disposable flag.

## Decision

### 1. Selection order

The encoder is chosen when a session opens (ADR-0061). Which adapter
runs it follows the single rule of ADR-0060 section 3 (a pinned
adapter, else the first adapter in high-performance order whose chain
below opens a hardware encoder, else software). On that adapter the
first backend in the order below that probes successfully for the
requested profile wins; the chosen backend and the reason each earlier
one was skipped are logged and shown.

| Platform | GPU vendor | Order |
| --- | --- | --- |
| Windows x64 | NVIDIA | NVENC (ADR-0018) → Media Foundation hardware MFT on that adapter → software |
| Windows x64 | AMD | AMF → Media Foundation hardware MFT on that adapter → software |
| Windows x64 | Intel | Media Foundation hardware MFT on that adapter → software (oneVPL deferred, section 4) |
| Windows x64 | other, or Windows on Arm | Media Foundation hardware MFT → software |
| Linux | NVIDIA | NVENC (synchronous only on Linux; loading there is a follow-up to ADR-0018) → software |
| Linux | AMD, Intel, other | VA-API → software |
| macOS | any | VideoToolbox hardware → VideoToolbox software, unless the user required hardware → software |

Software means: rav1e (ADR-0009) for AV1 at sizes it sustains, and on
Windows the Microsoft H.264 encoder MFT for H.264. openh264 is not in
the chain: its licensing and binary distribution are the owner's open
question (`TASK.md` section 2); nothing here decides it.

Vendor SDKs come before Media Foundation where both exist because they
expose what the encoder can do (capabilities, B-frames, usage presets,
query timeouts) while Media Foundation only guarantees the properties
its hardware certification tests (section 6). On Windows on Arm, Media
Foundation is the only hardware path this ADR plans; vendor SDK
availability there was not checked.

A backend never changes during a recording or a stream; a failure ends
that session's outputs (ADR-0061).

### 2. Capability probing from the driver

No static capability table. Each backend asks the driver, once per
adapter and driver version per process, and fills `BackendDescriptor`
(per-codec details wait for the port proposal of section 12).

| Backend | How it probes |
| --- | --- |
| NVENC | encode GUIDs and `NV_ENC_CAPS_*` through the caps call, as ADR-0018 does (for example `NV_ENC_CAPS_SUPPORT_10BIT_ENCODE`) |
| AMF | the encoder component's `AMFCaps`: `AMF_VIDEO_ENCODER_CAP_MAX_THROUGHPUT` (16×16 macroblocks), `CAP_NUM_OF_STREAMS`, `CAP_NUM_OF_HW_INSTANCES`, `CAP_MAX_BITRATE`, `CAP_BFRAMES`, `CAP_QUERY_TIMEOUT_SUPPORT`, `CAP_PRE_ANALYSIS`, frame size ranges and, for AV1, alignment |
| Media Foundation | `MFTEnum2` in `MFT_CATEGORY_VIDEO_ENCODER` with `MFT_ENUM_FLAG_HARDWARE`, the output subtype (`MFVideoFormat_H264`, `MFVideoFormat_HEVC` or `MFVideoFormat_AV1`) and `MFT_ENUM_ADAPTER_LUID` set to the pipeline adapter; then, on the activated MFT, `MF_SA_D3D11_AWARE`, the media types it accepts, and each codec property it reports as supported |
| VA-API | the encode entry points of each profile (`vaQueryConfigEntrypoints`, with an array of `vaMaxNumEntrypoints()` entries), then `vaGetConfigAttributes` for rate control (`VA_RC_CBR`, `VA_RC_VBR`, `VA_RC_CQP`, `VA_RC_ICQ`, `VA_RC_QVBR`), render-target formats (`VA_RT_FORMAT_YUV420_10` for 10-bit), maximum reference frames and packed headers; unsupported attributes come back as `VA_ATTRIB_NOT_SUPPORTED` |
| VideoToolbox | `VTCopyVideoEncoderList` (macOS 10.8+) and `VTCopySupportedPropertyDictionaryForEncoder` (macOS 10.13+) for the size, codec and encoder specification |

A probe that fails is a skipped backend with a reason, never a crash.

### 3. Loading at run time, no SDK download, no vendor link

| Backend | Library | Entry | Bindings |
| --- | --- | --- | --- |
| NVENC | `nvEncodeAPI64.dll` from System32 (ADR-0018) | as ADR-0018 | as ADR-0018 |
| AMF | `amfrt64.dll` (`AMF_DLL_NAME` for 64-bit Windows in `Factory.h`), loaded dynamically with `LoadLibraryW` as the AMF API reference asks; the reference says the runtime comes with the Windows AMD driver | `AMFQueryVersion`, then `AMFInit(version, &factory)` with the 1.5.3.0 version of `Version.h` | written by hand for the interfaces used, from the MIT headers |
| Media Foundation | `Mfplat.dll` and the MFTs the system registers; operating-system components | `MFTEnum2`, `MFCreateDXGIDeviceManager` | the `windows` crate already in the workspace, with Media Foundation features |
| VA-API | libva and libva-drm, opened with `dlopen` through `libloading` | display from the pipeline GPU's DRM render node, then the calls of section 2 | written by hand from the VA-API 2.23.0 documentation |
| VideoToolbox | system framework | `VTCompressionSessionCreate` and the calls of section 2 | `objc2-video-toolbox` and `objc2-core-media` (proposed, section 11) |

A missing library or entry point means the backend is absent on that
machine. The exact libva shared-object names are to be confirmed when
the Linux adapter is written; no page read for this ADR names them.

### 4. Quick Sync: through Media Foundation first, Intel VPL deferred

Intel's specification now calls the library Intel VPL; `TASK.md` still
says oneVPL. Both names mean the same dispatcher and runtimes here.

- On Windows, an Intel adapter is reached through whatever hardware MFT
  `MFTEnum2` returns for its LUID; the code is the Media Foundation
  backend, shared with every vendor.
- On Linux, Intel is reached through VA-API.
- oneVPL directly is deferred until a measurement on Intel hardware
  shows the Media Foundation path missing a needed control (lookahead,
  for example). The specification (2.17.0) requires applications to
  initialize through the dispatcher's `MFXLoad()` and
  `MFXCreateSession()` and advises against calling the runtime's
  `MFXQueryImplsDescription` directly. The dispatcher is MIT (libvpl)
  but is C; using it means building it from vendored source, which
  needs a download, or
  porting its documented search to Rust: the Driver Store for Intel
  adapters, the executable's folder, `PATH`, then `ONEVPL_SEARCH_PATH`
  on Windows, for `libmfx64-gen.dll` (or the legacy `libmfxhw64.dll`).
  That choice is left to the owner. When adopted: API 2.10 or later for
  importing a Direct3D 11 texture (`mfxSurfaceD3D11Tex2D`, shared import
  preferred, copy permitted, internal memory management only), filtered
  by `DXGIAdapterIndex`, `EncodeFrameAsync` with `MFXVideoCORE_SyncOperation`.

### 5. Input surfaces (ADR-0060)

| Backend | Input |
| --- | --- |
| NVENC | the NV12 texture, registered (ADR-0018) |
| AMF | `AMFContext::InitDX11` with the pipeline's `ID3D11Device` (it accepts an existing device), then `CreateSurfaceFromDX11Native` to wrap each NV12 texture in an `AMFSurface`. Whether wrapping copies is not stated; it is measured. AMF locks the device with `LockDX11`; how that combines with `ContextGuard` (ADR-0017) is verified with the Direct3D debug layer before the backend ships |
| Media Foundation (hardware) | an `IMFDXGIDeviceManager` from `MFCreateDXGIDeviceManager`, given the pipeline device with `ResetDevice` (the device needs `D3D11_CREATE_DEVICE_VIDEO_SUPPORT`, ADR-0060) and sent with `MFT_MESSAGE_SET_D3D_MANAGER` when `MF_SA_D3D11_AWARE` is set; samples wrap the NV12 texture in a DXGI surface buffer (the wrapping call's page was not read) |
| Media Foundation (software H.264) | CPU NV12 frames (its inputs: I420, IYUV, NV12, YUY2, YV12), which costs a readback of the NV12 texture; that readback is unmeasured (the BGRA capture readback ADR-0017 measured took 3.3 to 6.5 ms per frame) |
| VA-API | a VA surface created from the DMA-BUF the Vulkan compositor exports (descriptor type from `va_drmcommon.h`, which the documentation site does not list; to read before implementation). Synchronization between the Vulkan queue and VA-API is to be verified on hardware |
| VideoToolbox | pixel buffers from `VTCompressionSessionGetPixelBufferPool`, drawn into by the Metal compositor; the pool is fetched again when session properties change, as Apple's page warns it may |

Every backend starts with 8-bit NV12; section 8 covers 10-bit.

### 6. Pipelining, mapped onto `feed`, `drain` and `flush`

The encode loop of ADR-0007 does not change. Each adapter maps its
model onto the port; `EncoderBusy` keeps ADR-0007's rule (drain, retry
once, then skip the frame and count it).

- **NVENC:** stays synchronous (ADR-0018). The 13.0 guide offers an
  asynchronous mode on Windows 10 and later in WDDM mode only
  (`enableEncodeAsync`, completion events registered with
  `NvEncRegisterAsyncEvent`, a secondary thread waiting on them, at
  least 1 + B input and output buffers, 4 + B in its section 6.1). It is
  adopted only if S-05 or S-06 shows the synchronous calls using more
  than half of the frame period (8.3 ms at 60 fps).
- **AMF:** `feed` calls `SubmitInput`; `AMF_INPUT_FULL` means, per the
  API reference, that no more input may be submitted until an output has
  been retrieved, so the adapter drains once and retries, then returns
  `EncoderBusy`. `drain` calls `QueryOutput` until `AMF_REPEAT` (queue
  empty), with `AMF_VIDEO_ENCODER_QUERY_TIMEOUT` at 0 so it never
  waits. `flush` calls `Drain` and collects until `AMF_EOF`. Components
  are thread-safe, but one thread is enough here.
- **Media Foundation hardware MFTs** are asynchronous: the adapter sets
  `MF_TRANSFORM_ASYNC_UNLOCK` (else `MF_E_TRANSFORM_ASYNC_LOCKED`),
  sends `MFT_MESSAGE_NOTIFY_START_OF_STREAM`, and counts
  `METransformNeedInput` and `METransformHaveOutput` events read from
  the MFT's event generator (`BeginGetEvent` and `EndGetEvent`, as the
  asynchronous MFT page describes). `feed` spends one input credit or returns
  `EncoderBusy` (`ProcessInput` without a credit fails with
  `MF_E_NOTACCEPTING`); `drain` calls `ProcessOutput` once per
  `HaveOutput`; `flush` sends `MFT_MESSAGE_COMMAND_DRAIN` and waits for
  `METransformDrainComplete`; closing calls `IMFShutdown`. The event
  callback only updates counters and wakes the encode thread.
- **VA-API:** the adapter keeps a small ring of surfaces and coded
  buffers (three, measured); a frame is submitted and collected later,
  so encoding overlaps the next compose.
- **VideoToolbox:** frames are submitted and come back on
  VideoToolbox's output callback, which pushes into the adapter's queue
  for `drain`; `flush` completes pending frames.

Each adapter copies the bitstream into `Bytes` once per packet (as
NVENC does) and emits Annex B for H.264 and HEVC; Media Foundation's
`MFVideoFormat_H264` samples already carry start codes and one complete
picture each.

### 7. Rate control, GOP and latency

| Port | NVENC | AMF | Media Foundation (`CODECAPI_*`) | VA-API | VideoToolbox |
| --- | --- | --- | --- | --- | --- |
| `ConstantBitrate` | as ADR-0018 | `RATE_CONTROL_METHOD_CBR` | `CBR` mode, `AVEncCommonMeanBitRate`, `AVEncCommonBufferSize` | `VA_RC_CBR` | keys not read yet |
| `VariableBitrate` | as ADR-0018 | `PEAK_CONSTRAINED_VBR` | `PeakConstrainedVBR`, mean and `AVEncCommonMaxBitRate` | `VA_RC_VBR` | keys not read yet |
| `ConstantQuality` | as ADR-0018 | `QUALITY_VBR` (for AV1, QVBR needs pre-analysis) | `Quality` mode, `AVEncCommonQuality` 1 to 100 | `VA_RC_ICQ` or `VA_RC_QVBR` | keys not read yet |
| `ConstantQuantization` | as ADR-0018 | `CONSTANT_QP` | `AVEncVideoEncodeQP` | `VA_RC_CQP` | `UnsupportedConfig` until a key is read |
| `ZeroLatency` | as ADR-0018 | usage `ULTRA_LOW_LATENCY` | `AVLowLatencyMode` on (no reordering delay: each input yields one output) | no B-frames, one frame in flight | `RealTime` true |
| `LowLatency` | as ADR-0018 | usage `LOW_LATENCY` | `AVLowLatencyMode` on | no B-frames | `RealTime` true |
| `Balanced` | as ADR-0018 | usage `TRANSCODING` (three frames before the first output) | low latency off | B-frames per `GopConfig` | `RealTime` true |
| `HighQuality` | as ADR-0018 | usage `HIGH_QUALITY` | low latency off | B-frames per `GopConfig` | `RealTime` false |
| `keyframe_interval_frames` | as ADR-0018 | forced IDR every N frames (see below) | `AVEncMPVGOPSize` | sequence parameters | keys not read yet |
| `max_b_frames` | as ADR-0018 | `B_PIC_PATTERN` when `CAP_BFRAMES`, more than one reference and no long-term references | `AVEncMPVDefaultBPictureCount` when supported (not tested by certification, so the output is checked) | when maximum reference frames allows | keys not read yet |

- Media Foundation's certification requires rate-control mode, quality,
  quality versus speed, mean and maximum bit rate, buffer size, GOP
  size, encode QP and force keyframe; low-latency mode, minimum and
  maximum QP, B-picture count and others are optional, so they are
  probed and an unsupported request is `UnsupportedConfig`.
- **AMF keyframes:** a picture type is forced per frame on the surface
  (`AMF_VIDEO_ENCODER_FORCE_PICTURE_TYPE`), and the H.264 encoder guide
  of release v1.5.3 makes `AMF_VIDEO_ENCODER_IDR_PERIOD` 0 a condition
  for using it. The adapter therefore schedules IDRs itself, every
  `keyframe_interval_frames` and on `request_keyframe`, and sets the SPS
  and PPS insertion flags on those frames. To verify on the AMD iGPU.
- **Keyframe on request:** NVENC as ADR-0018; AMF as above; Media
  Foundation `AVEncVideoForceKeyFrame`; VA-API through the adapter's own
  picture parameters (the fields were not read); VideoToolbox through a
  per-frame option whose page was not read.
- **VA-API owns more:** it takes sequence, picture and slice parameter
  buffers (`VAEncSequenceParameterBufferH264` and its siblings), and
  `va_enc_h264.h` defines packed header types for SPS, PPS and slice
  headers. The adapter builds the GOP structure itself, per codec; when
  a driver needs the headers from the application was not on the pages
  read. It is the largest of these backends.

### 8. AV1, 10-bit, P010 and HDR

- **AV1** is offered wherever the probe finds it: NVENC on GPUs that
  have it (the NVIDIA support matrix lists AV1 encode on GeForce RTX 40
  and not on the RTX 3090 Ti), AMF's `AMFVideoEncoderHW_AV1` (sizes 256
  to 8192 by 128 to 4352; one of its alignment modes codes 1080p as 1082
  lines, which verification must check against a 1080-line output),
  Media Foundation MFTs registered
  for `MFVideoFormat_AV1`, VA-API's `VAProfileAV1Profile0`, and
  VideoToolbox if its encoder list has one. On this machine the RTX
  3090 Ti has none; the AMD iGPU is unknown until probed.
- **10-bit and HDR are not in the first version of any backend.** The
  compositor outputs 8-bit NV12 (ADR-0017). 10-bit needs a P010 path
  end to end (`MFVideoFormat_P010`; `AMF_SURFACE_P010`, 16 bits stored
  per sample with the upper 10 used; NVENC's 10-bit buffer format;
  `VA_RT_FORMAT_YUV420_10`;
  `l10r` capture on macOS), HDR capture, colour description and
  mastering metadata (AMF has input and output colour profile, transfer
  characteristic, primaries and an HDR metadata buffer; some AMF AV1
  rate-control modes are 8-bit only), and the port additions of
  section 12. A later ADR decides it.

### 9. Session limits and shared encodes

- One encode per distinct profile, shared by every output with that
  profile (ADR-0061), keeps sessions few.
- Limits are not pre-counted from tables: a session that fails to open
  falls to the next backend for that profile and says why. Known
  figures, for the reader: the NVIDIA matrix lists 12 concurrent
  sessions for every GeForce row and one NVENC engine on the RTX 3090
  Ti (page undated, read 2026-12-13); AMF reports
  `CAP_NUM_OF_STREAMS` and `CAP_NUM_OF_HW_INSTANCES`; no limit was read
  for Media Foundation, VA-API or VideoToolbox.
- Sessions on one engine share its throughput; S-04 and S-07 measure
  the ceiling on this machine.

### 10. SDK versions and API levels: single source of truth

This table is the reference for every encoder backend; later ADRs
update it here rather than restate it.

| Backend | Version read | Requirement | Source |
| --- | --- | --- | --- |
| NVENC | API 13.0 | driver 570 or newer (ADR-0018) | ADR-0018, NVENC programming guide 13.0 |
| AMF | headers of release v1.5.3 (published 2026-09-29); version macros in `Version.h`: 1.5.3.0 | AMD driver that ships `amfrt64.dll`; no minimum driver stated in the pages read | GPUOpen AMF repository |
| oneVPL (deferred) | specification 2.17.0 | API 2.10 for surface import, 2.15 for property queries | Intel VPL specification |
| Media Foundation | operating system | `MFTEnum2`: Windows 10; `MF_SA_D3D11_AWARE` and `CODECAPI_AVLowLatencyMode`: Windows 8; `EnumAdapterByGpuPreference`: Windows 10 1803 | Microsoft Learn |
| VA-API | documentation 2.23.0 | no minimum libva version is set yet; the Linux adapter sets it from the entry points it uses | Intel libva documentation |
| VideoToolbox | operating system | pixel buffer pool and encoder list: macOS 10.8; hardware encoder specification and `RealTime`: 10.9; supported property dictionary: 10.13 | Apple Developer |

The project's minimum OS versions are not decided here.

### 11. Headers, bindings and what we redistribute

- Nothing is redistributed: NVENC, AMF and Intel runtimes ship with
  the drivers, Media Foundation and VideoToolbox with the OS, libva and
  its drivers with the distribution.
- AMF and VA-API bindings are written by hand for the calls used. Only
  AMF's public headers (`amf/public/include`) are used; they carry an
  MIT licence, and bindings derived from them keep AMD's copyright and
  licence notice in the bindings file. The libva
  licence was not read for this ADR; it is loaded, not linked or
  shipped, and its headers are read only for layouts.
- Crates proposed, none added (`Cargo.toml` untouched; licences read
  from the local cargo registry): `objc2-video-toolbox` 0.3.2 and
  `objc2-core-media` 0.3.2 (Zlib OR Apache-2.0 OR MIT; not yet in
  `Cargo.lock`). `libloading` 0.8.9 (ISC) is already in `Cargo.lock` on
  Linux through `ash`. No new crate on Windows.

### 12. Frozen-port proposals

Nothing here edits `ports/encoding.rs`. For the owner:

- `BackendDescriptor`: per-codec entries (codec, size range, bit depths,
  B-frames, rate-control modes, alignment, session limit when the API
  reports one).
- `BackendKind`: separate the API (NVENC, AMF, Media Foundation,
  oneVPL, VA-API, VideoToolbox, software) from the GPU vendor.
- `VideoEncoderConfig`: HDR mastering metadata next to `color_space`.
- `EncodedPacket::disposable` and `VideoEncoder::max_inputs_held()`, as
  in ADR-0061.

### 13. Work per frame

| Backend | Input copy | Output copy | Threads beyond the encode thread |
| --- | --- | --- | --- |
| NVENC (measured, ADR-0018) | none | bitstream into `Bytes` | none |
| AMF | none expected (wrapped texture; to measure) | bitstream into `Bytes` | none |
| Media Foundation hardware | none expected (DXGI surface buffer; to measure) | bitstream into `Bytes` | whichever thread Media Foundation runs the event callback on |
| Media Foundation software H.264 | NV12 readback, unmeasured (the BGRA capture readback took 3.3 to 6.5 ms, ADR-0017) | bitstream into `Bytes` | none read for this MFT |
| VA-API | none (DMA-BUF import) | coded buffer into `Bytes` | none |
| VideoToolbox | none (pool buffer) | sample data into `Bytes` | VideoToolbox's callback thread |

### 14. Verification plan per backend

- **Pure parts on every platform**, unit-tested like ADR-0018's: the
  mapping of section 7 per backend, capability parsing, IDR scheduling
  for AMF, VA-API parameter and header building, Annex B handling.
- **AMF on the AMD Radeon iGPU (this machine):** a capability dump
  test, then live clip tests on the pattern of
  `cargo test --release -p openrecord-tests --test nvenc_clips_live cbr_spends -- --nocapture`
  (H.264, HEVC and AV1 when probed: CBR spend, keyframe on request,
  B-frames, timestamps, Media Foundation decode of the clips), then S-02
  with AMF:
  `OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1`
  with the backend selected. Test names to be written (`amf_*_live`).
- **Media Foundation:** the same tests against each hardware MFT
  `MFTEnum2` returns for the NVIDIA and the AMD adapter, and against the
  software H.264 MFT; the property-support dump is kept in
  `docs/benchmarks.md`.
- **Quick Sync, VA-API, VideoToolbox:** no Intel, Linux or macOS
  hardware is available. They stay unverified, and `TASK.md` must say
  so, until someone runs the same tests on such a machine.
- **Scenarios:** S-02 per backend; S-05 and S-06 for the NVENC
  asynchronous decision (section 6); S-04 and S-07 for shared engines
  (section 9).

## Options considered

### Option A: vendor SDK first, Media Foundation next, software last (chosen)

- Pros: full controls and capabilities where a vendor SDK exists; one
  generic hardware path for every other Windows GPU; no SDK download.
- Cons: three Windows backends to maintain (NVENC, AMF, Media
  Foundation); each vendor's quirks (AMF's IDR scheduling, Media
  Foundation's optional properties).
- License: AMF headers MIT; OS components; no new crate on Windows.

### Option B: Media Foundation only on Windows

- Pros: one backend for every GPU.
- Cons: only certified properties are guaranteed; no capability query
  for B-frames or throughput; NVENC's measured path would be dropped.
  ADR-0018 already weighed this for NVIDIA.
- License: OS component.

### Option C: FFmpeg's encoders

- Pros: every backend at once.
- Cons: its licence depends on the build (`TASK.md` section 2), it
  adds a large native dependency, and frames would cross its own
  surface model.
- License: LGPL or GPL depending on the build.

### Option D: oneVPL now, through its C dispatcher

- Pros: full Quick Sync controls today.
- Cons: building the dispatcher needs its source (a download) or a Rust
  port; no Intel hardware to verify it.
- License: MIT.

## Consequences

- Positive: hardware encoding on every Windows GPU through Media
  Foundation, vendor controls on NVIDIA and AMD, and one design for
  Linux and macOS; capabilities always come from the driver.
- Negative: VA-API and AMF IDR scheduling are sizable adapter work;
  Quick Sync, VA-API and VideoToolbox cannot be verified here.
- Risks: AMF's device locking against `ContextGuard`; Media Foundation
  hardware MFTs differ per vendor driver; Vulkan-to-VA-API
  synchronization.
- Follow-ups: NVENC loading on Linux; the oneVPL choice; the 10-bit and
  HDR ADR; the port proposals of section 12; the tests of section 14;
  reading VideoToolbox's rate-control and keyframe keys before that
  adapter is written.

`TASK.md` 2.1e.2b stays open: this ADR decides the selection, probing,
loading and redistribution posture of the five backends, but none is
implemented and three cannot be verified here.

## Compliance and license notes

This is analysis for the owner, not legal advice. AMF's headers are
under an MIT licence and carry AMD's notice that it licenses no
standards-related intellectual property, naming MPEG-2, MPEG-4,
AVC/H.264, HEVC/H.265, AAC, VC-1 and MP3. The libvpl repository's
licence is MIT. Media Foundation and VideoToolbox are OS components;
NVENC, AMF and Intel runtimes are driver components; none is
redistributed. Codec patent questions, including H.264, HEVC and AV1
and their hardware encoders, are in
[codec patents and redistribution](../licensing/codec-patents-and-redistribution.md);
this ADR does not repeat them. openh264's licensing and binary
distribution remain the owner's decision. Nothing here changes the
project licence.

## References

Pages read with a web fetch on 2026-12-13:

- Microsoft Learn, Hardware MFTs (updated 2025-03-11):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/hardware-mfts>
- Microsoft Learn, Asynchronous MFTs (updated 2025-03-11):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/asynchronous-mfts>
- Microsoft Learn, H.264 Video Encoder (updated 2021-08-19):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder>
- Microsoft Learn, `MFTEnum2` (updated 2024-02-22):
  <https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mftenum2>
- Microsoft Learn, `MF_SA_D3D11_AWARE` (updated 2021-01-07):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/mf-sa-d3d11-aware>
- Microsoft Learn, `CODECAPI_AVLowLatencyMode` (updated 2021-06-08):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avlowlatencymode>
- Microsoft Learn, Video Subtype GUIDs (updated 2025-12-12):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/video-subtype-guids>
- Microsoft Learn, `MFCreateDXGIDeviceManager` (updated 2024-02-22):
  <https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfcreatedxgidevicemanager>
- AMD GPUOpen AMF, release v1.5.3 (published 2026-09-29):
  <https://api.github.com/repos/GPUOpen-LibrariesAndSDKs/AMF/releases/latest>
- AMF `Factory.h`, `Version.h` and `VideoEncoderVCE.h` (tag v1.5.3):
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/public/include/core/Factory.h>,
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/public/include/core/Version.h>,
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/public/include/components/VideoEncoderVCE.h>
- AMF API Reference, Video Encode API and AV1 Video Encode API (tag
  v1.5.3):
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/doc/AMF_API_Reference.md>,
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/doc/AMF_Video_Encode_API.md>,
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/v1.5.3/amf/doc/AMF_Video_Encode_AV1_API.md>
- Intel VPL specification 2.17.0: <https://intel.github.io/libvpl/latest/index.html>;
  sessions and dispatcher:
  <https://intel.github.io/libvpl/latest/programming_guide/VPL_prg_session.html>;
  surface sharing:
  <https://intel.github.io/libvpl/latest/programming_guide/VPL_prg_surface_sharing.html>;
  VideoENCODE:
  <https://intel.github.io/libvpl/latest/API_ref/VPL_func_vid_encode.html>;
  VideoCORE: <https://intel.github.io/libvpl/latest/API_ref/VPL_func_vidcore.html>;
  capabilities:
  <https://intel.github.io/libvpl/latest/API_ref/VPL_func_capabilities.html>
- libvpl licence (main): <https://raw.githubusercontent.com/intel/libvpl/main/LICENSE>
- VA-API 2.23.0 documentation, core API:
  <https://intel.github.io/libva/group__api__core.html>; `va.h`:
  <https://intel.github.io/libva/va_8h.html>; `va_enc_h264.h`:
  <https://intel.github.io/libva/va__enc__h264_8h.html>
- NVIDIA, NVENC Video Encoder API Programming Guide 13.0 (first 100,000
  characters read):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/index.html>
- NVIDIA, Video Encode and Decode GPU Support Matrix (undated):
  <https://developer.nvidia.com/video-encode-and-decode-gpu-support-matrix-new>
- Apple Developer, each read through its JSON form (the same path under
  `https://developer.apple.com/tutorials/data/documentation/`, ending in
  `.json`):
  - `VTCompressionSession` (macOS 10.8+):
    <https://developer.apple.com/documentation/videotoolbox/vtcompressionsession>
  - `VTCompressionSessionGetPixelBufferPool` (10.8+):
    <https://developer.apple.com/documentation/videotoolbox/vtcompressionsessiongetpixelbufferpool(_:)>
  - `kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder`
    (10.9+):
    <https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder>
  - `kVTCompressionPropertyKey_RealTime` (10.9+):
    <https://developer.apple.com/documentation/videotoolbox/kvtcompressionpropertykey_realtime>
  - `VTCopyVideoEncoderList` (10.8+):
    <https://developer.apple.com/documentation/videotoolbox/vtcopyvideoencoderlist(_:_:)>
  - `VTCopySupportedPropertyDictionaryForEncoder` (10.13+):
    <https://developer.apple.com/documentation/videotoolbox/vtcopysupportedpropertydictionaryforencoder(width:height:codectype:encoderspecification:encoderidout:supportedpropertiesout:)>

Not read (named here so nobody assumes they were): the NVENC
application note 13.0, AMF's HEVC encoder guide and header,
`va_drmcommon.h`, VA-API's packed-header attribute and the picture
parameter fields that mark an IDR, the libva shared-object names,
VideoToolbox rate-control and keyframe keys, the Media Foundation DXGI
surface buffer call.

Commands run in this worktree on 2026-12-13: `git log --oneline
main..wf/encoding-output` (no output, twice, while drafting; four
commits, `9b7b473`, `f095622`, `dcad1c0` and `c747743`, at
integration),
`git show wf/encoding-output:docs/adr/README.md` (no row after 0031)
and, at integration, `git ls-tree --name-only wf/encoding-output
docs/adr/` (no ADR after 0031).
