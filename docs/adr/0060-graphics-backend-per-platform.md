# ADR-0060: Graphics backend per platform

- **Status:** proposed
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1b (graphics backend), 2.1d.2b (scene
  compositor and fan-out), 2.1e.2b (hardware encoders); ADR-0002
  (hexagonal architecture), ADR-0006 (capture abstraction), ADR-0011 (CPU
  converter), ADR-0017 (GPU texture interop and the shared Direct3D 11
  device), ADR-0018 (NVENC), ADR-0028 (program preview of the active
  scene); ADR-0030 (GPU program preview, proposed on branch
  `feat/gpu-preview`, not merged) and ADR-0034 (preview exposure,
  proposed on branch `feat/preview-exposure`, not merged); ADR-0061
  (media pipeline), ADR-0062 (hardware encoder backends).
- **Supersedes / superseded by:** none. This ADR extends ADR-0017 to
  Linux and macOS; nothing ADR-0017 decided for Windows changes.

## Context

ADR-0017 (accepted) gave Windows one Direct3D 11 device per pipeline,
owned by `openrecord-gpu`: Windows.Graphics.Capture, the compositor
(`D3d11Compositor`) and NVENC (ADR-0018) share it, textures travel as
`FrameStorage::Gpu` frames carrying a
`GpuTextureHandle { backend: "d3d11", resource }`, and every use of the
immediate context goes through `ContextGuard` over
`ID3D11Multithread`. The device is created with
`D3D11_CREATE_DEVICE_BGRA_SUPPORT` only
(`crates/gpu/src/d3d11/device.rs`). ADR-0017 measured, on the RTX 3090
Ti: about 0.1 ms in the capture callback on the GPU path against 3.3 to
6.5 ms for a CPU readback, 201 µs of GPU composite plus 86.3 µs of NV12
conversion for four layers at 1920×1080, 446 + 195 µs at 3440×1440, and
40 to 70 µs of CPU submit per frame.

`TASK.md` 2.1b is still open because nothing decides the graphics
backend of Linux and macOS, how the UI preview receives frames, what
happens with several GPUs or a lost device, where shaders come from on
each backend, or what a later move to Direct3D 12 or Vulkan on Windows
would cost.

The UI renderer is not ours to choose. GPUI 0.3 picks one per platform;
the trace below comes from `cargo tree` and the GPUI sources in the
local cargo registry (commands in References):

- **Windows:** `gpui_renderer_d3d11`, reached through
  `gpui_platform_windows`. It creates its own Direct3D 11 device on the
  first adapter `EnumAdapters` returns, compiles its HLSL at build time
  with `fxc.exe`, and its `draw_surfaces` does nothing.
- **Linux:** `gpui_renderer_wgpu` (Apache-2.0) on wgpu 31.0.1, instance
  backends Vulkan and GL. Adapters are ordered by the `GPUI_DEVICE_ID`
  environment variable, then the compositor's GPU, then discrete before
  integrated, and tested against the window surface. Surface primitives
  are ignored (`PrimitiveBatch::Surfaces(_surfaces) => {}`). `cargo tree
  --target aarch64-apple-darwin -i wgpu` and the same for
  `x86_64-pc-windows-msvc` print nothing: wgpu is not built on macOS or
  Windows.
- **macOS:** `gpui_platform_apple`'s Metal renderer on `objc2-metal`
  0.3.2, not wgpu. The device is
  `MTLCopyAllDevices().min_by_key((isRemovable, !isLowPower))`, which
  prefers a built-in, low-power GPU on a Mac with two. Shaders are
  compiled at build time with `xcrun metal` unless the `runtime_shaders`
  feature is on. It is the only GPUI renderer that draws `surface()`
  elements: a `CVPixelBuffer` in
  `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange` only, wrapped through
  `CVMetalTextureCache`.

So the UI device is never the pipeline device: GPUI creates and keeps
its own, and may even sit on another adapter.

wgpu-hal 31.0.1 (read in the local cargo registry) can import a
DMA-BUF into a Vulkan texture (`texture_from_dmabuf_fd`, with
`VK_KHR_external_memory_fd`, `VK_EXT_external_memory_dma_buf` and
`VK_EXT_image_drm_format_modifier` as optional extensions), but a
comment in that function limits it to single-plane DMA-BUFs, and there
is no export. NV12 has two planes and the Linux encoder path (VA-API,
ADR-0062) needs a DMA-BUF it can import.

Capture inputs off Windows:

- **Linux:** the ScreenCast portal (interface version 6) hands out a
  PipeWire stream after `CreateSession`, `SelectSources`, `Start` and
  `OpenPipeWireRemote`; version 6 deprecates the node id for targeting in
  favour of the `pipewire-serial` property. A PipeWire buffer carries one
  data block per video plane, each with a chunk giving offset, size and
  stride (PipeWire 1.6.12 documentation). PipeWire's DMA-BUF page (in
  the 1.7.0 development documentation; the stable URL returned 404)
  describes the negotiation: the producer offers DMA-BUF formats first,
  each with a mandatory modifier list it does not fixate itself, and a
  shared-memory format as fallback; the consumer reads the chosen
  modifier, imports one plane per data entry (extra entries may carry
  synchronization file descriptors), and ignores the size fields. When
  both sides support it, explicit synchronization adds a sync-timeline
  metadata block with acquire and release points: the consumer waits on
  the acquire point before reading and signals release when done.
- **macOS:** ScreenCaptureKit (macOS 12.3 and later) delivers sample
  buffers; `SCStreamConfiguration.pixelFormat` accepts `BGRA`, `l10r`,
  `420v` (video range) and `420f` (full range).

## Decision

### 1. One native media device per pipeline, on every platform

`openrecord-gpu` owns one media device per pipeline. Capture,
compositor, preview pass and encoder of that pipeline use it; the UI
never sees it (ADR-0002).

| Platform | Media device | `GpuTextureHandle::backend` | What `resource` holds | Capture input | Encoder input |
| --- | --- | --- | --- | --- | --- |
| Windows | Direct3D 11 (ADR-0017, unchanged) | `"d3d11"` | `ID3D11Texture2D` and its pool lease | Windows.Graphics.Capture textures | registered or wrapped texture (ADR-0018, ADR-0062) |
| Linux | Vulkan through `ash` | `"vulkan"` | `VkImage`, its memory, the exported DMA-BUF file descriptors, the DRM format modifier and each plane's offset and pitch, and the pool lease | PipeWire DMA-BUF imported as a `VkImage` | VA-API surface imported from the same DMA-BUF (ADR-0062) |
| macOS | Metal through `objc2-metal` | `"metal.iosurface"` | a retained, IOSurface-backed `CVPixelBuffer` and one `MTLTexture` per plane | the sample buffer's pixel buffer, one texture per plane | a buffer from the compression session's pool (ADR-0062) |

The tags `"d3d11"`, `"vulkan"` and `"metal.iosurface"` are the examples
`openrecord-media-core` already documents for `GpuTextureHandle`; this
ADR fixes them as the only three.

- **Windows.** The device of ADR-0017 stays. ADR-0017 lists
  `D3D11_CREATE_DEVICE_BGRA_SUPPORT` as its creation flag; Microsoft's
  page for `MFCreateDXGIDeviceManager` asks for a device created with
  `D3D11_CREATE_DEVICE_VIDEO_SUPPORT` before Media Foundation can share
  it (ADR-0062). This ADR therefore extends that line of ADR-0017: when
  it is accepted, `openrecord-gpu` creates the device with both flags,
  and if creation fails with the second one, creates it with the first
  only and records that Media Foundation encoders cannot share the
  device. ADR-0017's decision (one shared device) is unchanged; the
  owner decides whether this flag change needs its own note in
  ADR-0017's successor.
- **Linux.** A Vulkan device created through `ash`, requiring
  `VK_KHR_external_memory_fd`, `VK_EXT_external_memory_dma_buf` and
  `VK_EXT_image_drm_format_modifier`. The last one needs Vulkan 1.2, or
  Vulkan 1.1 with `VK_KHR_image_format_list`, or the older extension set
  its reference page lists. It is what lets us import an image from a
  modifier and per-plane layouts, and export an image whose modifier and
  layout the Vulkan device chooses. The compositor writes NV12 into an
  exportable image; the encoder imports it. A device without these
  extensions runs the CPU path of ADR-0011 with shared-memory PipeWire
  buffers, and the diagnostics say so.
- **macOS.** A Metal device through `objc2-metal`. Textures are views of
  IOSurface planes (`makeTexture(descriptor:iosurface:plane:)`, macOS
  10.11 and later). The compositor draws straight into pixel buffers
  taken from the VideoToolbox session's pool, which Apple describes as
  the source buffers best suited to that session.

### 2. One device per pipeline: the rule, made checkable

- Every GPU frame inside a pipeline was allocated on, or imported into,
  the pipeline's device. On Windows `openrecord-gpu` already gives each
  device a process-unique `DeviceId` at creation and stamps it on every
  pooled texture (`PooledTexture::device_id`); the Vulkan and Metal
  devices get the same identity. The adapter LUID that `AdapterInfo`
  carries names the adapter, for the choice of section 3; it cannot tell
  two devices on one adapter apart, so it is not the device identity.
- A converter, compositor or encoder that receives a handle with a
  foreign tag or from another device refuses it
  (`CompositorError::Unsupported`, `EncoderError::InvalidFrame`). There
  is no implicit copy anywhere.
- Crossing devices is an explicit stage in the pipeline plan, with its
  copy counted in the statistics: today a GPU-to-CPU readback (5.48 ms
  mean for the Windows.Graphics.Capture readback, measured for ADR-0008
  and quoted in ADR-0017), later possibly a shared handle (not decided
  here).
- Frames are leased from pools; the lease returns when the last `Arc`
  of the handle drops. ADR-0061 sizes the pools for several consumers.

### 3. Adapter choice, several GPUs and hybrid laptops

- **The rule.** This is the only place the pipeline adapter is chosen;
  ADR-0062 refers to it.
  1. If the user pinned an adapter, use it.
  2. Otherwise walk the adapters in high-performance order and take the
     first one whose encoder chain (ADR-0062) opens a hardware encoder
     for the requested profile.
  3. If no adapter has one, take the first adapter in that order with
     the software encoder.
  Capture is then asked for the chosen adapter.
- On Windows the order comes from
  `IDXGIFactory6::EnumAdapterByGpuPreference` with the high-performance
  preference (Windows 10 1803 and later): external, then discrete, then
  integrated GPU. Elsewhere it is discrete before integrated.
  `AdapterPreference` in `openrecord-gpu` gains a by-LUID choice next to
  `Default`, `Vendor(id)` and `Warp`, used for pinning.
- On the development machine this picks the RTX 3090 Ti and NVENC for
  H.264 and HEVC. For AV1, which that GPU cannot encode (ADR-0062), it
  picks the AMD iGPU if its probe finds an AV1 encoder, before falling
  back to rav1e.
- When the capture API delivers frames on another adapter than the
  encoder's, the pipeline inserts the explicit copy stage of rule 2 and
  shows it. The development machine has an RTX 3090 Ti and an AMD Radeon
  iGPU, so this case can be exercised there; no hybrid laptop is
  available.
- The UI device is never assumed to equal the pipeline device (GPUI
  picks its own, see Context). The preview path of section 5 works
  across devices.
- On Linux the Vulkan physical device must be the GPU whose render node
  VA-API opens. How the two are matched is to be verified on hardware;
  no Linux machine is available.
- On macOS, Apple silicon has one GPU. On an Intel Mac with two, the
  media device is the GPU the VideoToolbox hardware encoder probe
  (ADR-0062) accepts frames from; untested, no Mac available.
  `isRemovable` and `isLowPower`, which GPUI's choice uses, are marked
  deprecated by Apple, which says they do not apply to Apple silicon.

### 4. Device loss

- **Detection.** Direct3D 11: the removed reason
  (`D3d11Device::removed_reason` already reads it, and
  `D3d11Device::error` reports a failed call on a removed device as
  `GpuError::DeviceRemoved`). Vulkan: the device-lost result of any
  submit or wait.
  Metal: removal notifications through `MTLCopyAllDevicesWithObserver`
  (`removalRequested`, `wasRemoved`); Apple warns that calls on the
  device can fail before the `wasRemoved` notification arrives, so a
  failed call is treated as a loss too.
- **Policy.** Device loss ends that pipeline instance, not the process.
  The compositor returns an error and the encoder returns
  `EncoderError::DeviceLost`; ADR-0061's failure policy then ends every
  output fed by that device, and muxers finalize what they hold, valid
  up to the last checkpoint (ADR-0013). No device is recreated in the
  middle of a recording: restarting on a new device means new files, a
  user action until a later ADR decides otherwise. The preview, which
  writes nothing durable, recreates its device the next time it is shown
  (ADR-0028).

### 5. How the UI preview receives frames

- **Windows and Linux: readback.** A preview pass on the pipeline
  device scales and converts the program to BGRA at the preview's size
  and reads it back; the UI uploads it as an image. ADR-0030's figures
  for this on Windows at 1080p: 0.5 ms of GPU work, frame returned in
  2.0 ms from a GPU texture. Neither GPUI renderer on these platforms
  draws external surfaces, so there is no zero-copy path without
  changing GPUI.
- **macOS: shared surface.** The preview pass writes a full-range NV12
  IOSurface-backed `CVPixelBuffer` at the preview's size and hands it to
  GPUI's `surface()` element; the Metal renderer wraps it through
  `CVMetalTextureCache`, with no readback. The program's NV12 is limited
  (video) range, which that element does not accept, hence the separate
  pass. Whether this works when GPUI and the pipeline sit on two Metal
  devices is to be verified.
- The preview renders only while it can be seen (ADR-0034) and at most
  30 times a second (ADR-0028). When a program canvas runs, the preview
  is derived from its output rather than composed again (ADR-0061).

### 6. Shader sources and compilation

- **Direct3D 11:** HLSL, compiled at run time by `D3DCompile` from
  `d3dcompiler_47.dll` (31 to 40 ms for the first compile, ADR-0017).
  Unchanged.
- **Vulkan and Metal:** the compositor's shaders (fit, compose, NV12
  pack, preview) are written once in WGSL and translated at build time
  by `naga` 31.0.1 with its `wgsl-in`, `spv-out` and `msl-out` features.
  SPIR-V is embedded as is; the generated Metal source is compiled by the
  Metal device on first use and kept for the process, timed like
  `D3DCompile`. No `xcrun`, `glslc` or other tool outside Cargo is
  needed.
- The HLSL stays hand-written because it is the measured path; `naga`
  also has an HLSL back end, so a single WGSL source is possible later if
  the two drift apart.
- Every backend's output is compared with `CpuSceneCompositor`, the
  reference compositor (ADR-0028), on the same scenes.

### 7. Direct3D 12 or Vulkan on Windows: not now

What a move would change: a new handle tag; explicit fences instead of
`ID3D11Multithread` serialization; every encoder backend's input path
verified again (ADR-0062 would list each SDK's Direct3D 12 input; none
was read for this ADR); Windows.Graphics.Capture frames (ADR-0008) are
Direct3D 11 textures, so each would cross through a shared handle; the
preview stays a readback because GPUI renders with Direct3D 11.
Trigger to revisit: the CPU submit cost on canvas threads (40 to 70 µs
per frame today, ADR-0017) dominating in scenarios S-04 or S-07, or a
needed feature that only Direct3D 12 offers.

### 8. Work per frame

| Step | Windows (measured, ADR-0017, ADR-0018, ADR-0030) | Linux (planned, unmeasured) | macOS (planned, unmeasured) |
| --- | --- | --- | --- |
| Capture to pipeline | one GPU copy into a pool texture | DMA-BUF import, no copy when Vulkan supports the modifier; otherwise CPU path | IOSurface plane textures, no copy expected (to verify) |
| Compose and convert | 201 µs + 86.3 µs GPU, 4 layers at 1080p; 40 to 70 µs CPU submit | one compose pass and one NV12 pass into an exportable image | one compose pass and one NV12 pass into a pool pixel buffer |
| Encoder input | registered NV12 texture, no copy | VA-API import of the DMA-BUF, no copy | pool pixel buffer, no copy |
| UI preview | 0.5 ms GPU, readback, 2.0 ms per 1080p frame (ADR-0030) | readback | full-range surface, no readback |

No thread is added: GPU work runs on the canvas threads (ADR-0061) and
on the preview thread (ADR-0028). The queues are those of ADR-0061.

### 9. Crates proposed, none added

`Cargo.toml` is not touched by this ADR. Licences were read from each
crate's `Cargo.toml` in the local cargo registry:

| Crate | Version | Licence | Use | Already in `Cargo.lock` |
| --- | --- | --- | --- | --- |
| `ash` | 0.38.0+1.3.281 | MIT OR Apache-2.0 | Linux media device | yes, Linux, through `wgpu-hal` and `gpu-allocator` |
| `naga` | 31.0.1 | MIT OR Apache-2.0 | build-time shader translation | yes, Linux, through wgpu |
| `objc2-metal`, `objc2-io-surface`, `objc2-core-video`, `objc2-core-foundation` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS media device | yes, macOS, through GPUI |
| `objc2-core-media` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | sample buffers from ScreenCaptureKit and VideoToolbox | no |

ScreenCaptureKit bindings (`objc2-screen-capture-kit`) are not in the
local registry and their licence was not read; the macOS capture ADR
decides them.

## Options considered

### Option A: the native API of each platform, owned by `openrecord-gpu` (chosen)

- Pros: zero-copy NV12 from capture to encoder on all three platforms;
  Windows keeps its measured path; each encoder SDK is fed in the form
  it documents.
- Cons: three backends of compositor and interop code; Vulkan and Metal
  code is unsafe FFI.
- License: MIT OR Apache-2.0 (`ash`, `naga`), Zlib OR Apache-2.0 OR MIT
  (`objc2-*`).

### Option B: wgpu everywhere as the media device

- Pros: one API and one shader language; already compiled on Linux.
- Cons: DMA-BUF import is single-plane only and there is no export in
  wgpu-hal 31.0.1, so NV12 cannot reach VA-API or VideoToolbox without a
  copy; wgpu-hal 31.0.1 has Direct3D 12, GLES, Metal, Vulkan and no-op
  back ends but no Direct3D 11 one (its `src` folders), so Windows would
  leave the path ADR-0017 measured.
- License: MIT OR Apache-2.0.

### Option C: reuse GPUI's device

- Pros: the preview could be a texture in the UI's own device.
- Cons: no documented way through the `gpui` crate to obtain the
  renderer's device was found. The renderer crates do have public items
  (`gpui_renderer_wgpu`'s `WgpuContext` has public `device` and `queue`
  fields; `gpui_renderer_d3d11` has a `device_monitor`), but reaching
  them would bind the recording to the UI renderer's internals and frame
  loop, so a stalled UI would stall the recording (ADR-0002); GPUI may
  also choose another adapter than the encoder's.
- License: Apache-2.0 (GPUI).

### Option D: CPU frames off Windows

- Pros: exists today (ADR-0011).
- Cons: the CPU converter takes 12.2 ms per frame to turn a 3440×1440
  capture into 1920×1080 I420 (`docs/benchmarks.md`; 14.0 ms in
  ADR-0017's run) and 36.6 ms at a 3440×1440 canvas (ADR-0017); the CPU
  scene compositor takes 105 ms per frame for a four-layer 1920×1080
  scene and 151 ms at 3440×1440 (ADR-0017); the CPU preview renderer
  takes 41.4 ms at 1920×1080 (`docs/benchmarks.md`). Scenes at 1080p60,
  16.7 ms per frame, are out of reach. It stays the fallback when the
  Vulkan extensions are missing.
- License: no new code.

### Option E: OpenGL with EGL DMA-BUF import on Linux

- Pros: older drivers.
- Cons: no export path to VA-API was evaluated, synchronization is
  implicit, and GPUI's own GL use is a fallback. Not evaluated further;
  no page was read for it.
- License: system libraries.

## Consequences

- Positive: one rule (one device, explicit crossings, three tags) for
  every platform; the encoder backends of ADR-0062 get the surface type
  they document; the preview never blocks the program.
- Negative: compositor and preview are written three times (HLSL, then
  one WGSL source for two backends); Linux and macOS performance is
  unmeasured; the Windows preview stays a readback until GPUI can draw
  external textures there.
- Risks: Vulkan modifier support differs per driver (fallback to CPU);
  IOSurface sharing across Metal devices is unverified.
- Follow-ups: Linux capture ADR (PipeWire DMA-BUF negotiation and how
  the Vulkan device waits on PipeWire's acquire point); macOS capture
  ADR (ScreenCaptureKit bindings and licence); the `VIDEO_SUPPORT` flag
  in `openrecord-gpu`; by-LUID adapter choice; a build step for `naga`;
  Linux and macOS test machines.

### Measurement plan

- Windows, compositor per layer count and size (exists):
  `cargo test --release -p openrecord-compositor --test d3d11_measure -- --ignored --nocapture`.
- Windows, scenario S-02 with GPU capture, compositor and NVENC
  (exists): `OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1`.
  S-05 (2560×1440) and S-06 (3840×2160) need the same test at those
  sizes; the size parameter is to be added.
- Windows, cross-adapter copy stage: `d3d11_measure` run on the AMD
  iGPU and a capture-to-encoder run across the two adapters, once the
  by-LUID choice exists.
- Linux and macOS: `vulkan_measure` and `metal_measure` tests mirroring
  `d3d11_measure`, and S-02 to S-04 on real hardware. To be written; no
  Linux or macOS hardware is available.

## Compliance and license notes

This is analysis for the owner, not legal advice. The crates proposed
are under MIT, Apache-2.0 or Zlib, all in the `deny.toml` allow list;
none is added by this ADR. Vulkan drivers, Metal, Core Video, IOSurface
and ScreenCaptureKit are system components that are loaded, not
redistributed. Khronos, Apple, Microsoft and freedesktop pages were
read for facts only; no specification text is copied here. Nothing in
this ADR changes the project licence.

## References

Pages read with a web fetch on 2026-12-13:

- Microsoft, `MFCreateDXGIDeviceManager` (updated 2024-02-22):
  <https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfcreatedxgidevicemanager>
- Microsoft, `IDXGIFactory6::EnumAdapterByGpuPreference` (updated
  2024-02-22):
  <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgifactory6-enumadapterbygpupreference>
- Khronos, `VK_EXT_image_drm_format_modifier` reference page (revision
  2, 2021-09-30):
  <https://docs.vulkan.org/refpages/latest/refpages/source/VK_EXT_image_drm_format_modifier.html>
- Khronos, `VK_EXT_external_memory_dma_buf` reference page (revision 1,
  2017-10-10):
  <https://docs.vulkan.org/refpages/latest/refpages/source/VK_EXT_external_memory_dma_buf.html>
- PipeWire 1.6.12, SPA buffers: <https://docs.pipewire.org/page_spa_buffer.html>
- PipeWire 1.7.0 development documentation, DMA-BUF sharing:
  <https://docs.pipewire.org/devel/page_dma_buf.html> (the stable
  `https://docs.pipewire.org/page_dma_buf.html` returned 404)
- XDG Desktop Portal, ScreenCast interface version 6:
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html>
- Apple, `SCStreamConfiguration.pixelFormat` (macOS 12.3+):
  <https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration/pixelformat>
- Apple, `SCStreamOutput` `stream(_:didOutputSampleBuffer:of:)` (macOS
  12.3+):
  <https://developer.apple.com/documentation/screencapturekit/scstreamoutput/stream(_:didoutputsamplebuffer:of:)>
- Apple, `MTLDevice.makeTexture(descriptor:iosurface:plane:)` (macOS
  10.11+):
  <https://developer.apple.com/documentation/metal/mtldevice/maketexture(descriptor:iosurface:plane:)>
- Apple, `MTLDevice.isRemovable` (deprecated in macOS 27):
  <https://developer.apple.com/documentation/metal/mtldevice/isremovable>
- Apple, `CVMetalTextureCache`:
  <https://developer.apple.com/documentation/corevideo/cvmetaltexturecache>
- Apple, `VTCompressionSessionGetPixelBufferPool` (macOS 10.8+):
  <https://developer.apple.com/documentation/videotoolbox/vtcompressionsessiongetpixelbufferpool(_:)>

Apple pages were read through their JSON form under
`https://developer.apple.com/tutorials/data/documentation/...json`.

Sources read in the local cargo registry (versions from `Cargo.lock`):
`gpui_renderer_d3d11` 0.3.0, `gpui_renderer_wgpu` 0.3.0,
`gpui_platform_apple` 0.3.0, `wgpu` and `wgpu-hal` 31.0.1, `ash`
0.38.0+1.3.281, `naga` 31.0.1, `objc2-*` 0.3.2.

Commands run in this worktree on 2026-12-13:

- `cargo tree -i wgpu --target x86_64-unknown-linux-gnu -e normal`:
  wgpu v31.0.1 ← `gpui_renderer_wgpu` v0.3.0 ← `gpui_platform_linux` ←
  `gpui_platform` ← `openrecord-ui` ← `openrecord-desktop`.
- `cargo tree --target aarch64-apple-darwin -i wgpu` and
  `cargo tree --target x86_64-pc-windows-msvc -i wgpu`: nothing to
  print.
- `cargo tree --target aarch64-apple-darwin -i objc2-metal@0.3.2`:
  ← `gpui_platform_apple` ← `gpui_platform_macos` ← `gpui_platform` ←
  `openrecord-ui`.
- `cargo tree --target x86_64-pc-windows-msvc -i gpui_renderer_d3d11 -e normal`:
  ← `gpui_platform_windows` ← `gpui_platform` ← `openrecord-ui`.
- `cargo tree --target x86_64-unknown-linux-gnu -i ash`: ash ←
  `gpu-allocator` 0.28.0 ← `wgpu-hal` 31.0.1 ← wgpu ←
  `gpui_renderer_wgpu`.
