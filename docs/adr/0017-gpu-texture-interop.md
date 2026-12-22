# ADR-0017: GPU texture interop: device ownership, GpuTextureHandle contract, synchronization, threading

- **Status:** accepted (2026-12-12). Implemented on the GPU track: the
  shared device and its guard, texture pools, GPU capture delivery, the
  Direct3D 11 compositor, and NVENC reading its textures (ADR-0018).
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.6b. Builds on
  [ADR-0006](0006-capture-abstraction.md),
  [ADR-0008](0008-windows-display-capture.md) and
  [ADR-0011](0011-cpu-converter-and-recording-pipeline.md). Amends
  [ADR-0002](0002-hexagonal-architecture.md) with one new layer.
- **Supersedes / superseded by:** supersedes the "zero-copy GPU frames
  later" deferral of ADR-0008; ADR-0008 stays accepted for everything
  else.
- **Amended by:** ADR-0060 (the same device rules on Linux and macOS; if
  accepted, the Windows device is also created with
  `D3D11_CREATE_DEVICE_VIDEO_SUPPORT`, falling back to the flag listed
  here; the one shared device stands).

## Context

Windows capture copies every frame to the CPU (ADR-0008): 5.48 ms mean
per 3440×1440 frame in release, most of it waiting for the GPU at `Map`.
A GPU compositor and a hardware encoder are next (NVENC, ADR-0018). Both
want the frame where it already is, on the GPU.

Constraints:

- **Layering (ADR-0002).** Capture, compositor and the NVENC encoder
  are adapters, and adapters must not depend on each other. All three
  need the same Direct3D 11 device, the same texture pool and the same
  texture type.
- **One concrete type behind the handle.** `GpuTextureHandle` carries an
  `Arc<dyn Any + Send + Sync>`. A downcast only succeeds against one
  concrete Rust type from one crate. `Cargo.lock` already holds the
  `windows` crate in four versions (0.57, 0.61, 0.62, 0.101), whose COM
  wrappers are distinct types, so the type must come from one crate
  that every consumer shares.
- **media-core** is `forbid(unsafe_code)` and may only use `thiserror`.
  It cannot hold Direct3D code.
- **Direct3D 11 threading.** The device is free-threaded. "The use of a
  device context is not thread-safe". Capture runs on a WGC thread-pool
  thread, the compositor on the canvas thread and the encoder on its own
  thread. All of them must use the one immediate context.
- **WGC surface lifetime.** Applications "should not save references to
  the underlying Direct3D surface after the frame has been checked
  back in". The frame pool has 2 buffers. Downstream holds up to about
  5 frames: capture queue 3, canvas pending 1, one in conversion.
- **This machine.** It has several adapters: an NVIDIA RTX 3090 Ti, an
  AMD Radeon iGPU and a Parsec virtual display adapter (ADR-0015). No
  Direct3D 11 debug layer is installed, and none will be (it would
  change the system).

## Decision

### A new `GpuInterop` layer and the `openrecord-gpu` crate

`crates/gpu` (package `openrecord-gpu`) owns all Direct3D 11 code shared
by adapters. It sits in a new layer, `GpuInterop`, in
`xtask/src/architecture.rs`. This amends ADR-0002:

- `GpuInterop` may depend on `MediaCore` only. Its third-party
  allow-list is `thiserror`, `tracing` and `windows`.
- `Adapter`, `CompositionRoot` and `IntegrationTests` may depend on
  `GpuInterop`.
- `Domain`, `MediaCore`, `Application` and `Ui` may not. The UI never
  sees a texture through this crate; a GPUI preview is a separate
  decision.
- The crate root is `deny(unsafe_code)`. Only the `d3d11` module allows
  it, with `clippy::undocumented_unsafe_blocks` warning and a
  `// SAFETY:` comment on every block (the ADR-0008 policy). On Linux
  and macOS only the error types (`GpuError`) compile; the `d3d11`
  module is Windows-only.

`windows` 0.101 becomes a `[workspace.dependencies]` entry with default
features off (`std` listed explicitly by each user), so the crates that
share textures cannot drift to another version.

### One shared device per pipeline

The composition root, or a test harness, creates one
`openrecord_gpu::d3d11::D3d11Device` and passes it as
`Arc<D3d11Device>` to capture, compositor and encoder.

- `D3d11Device::create(AdapterPreference)`:
  - `Default`: the first DXGI adapter, through `D3D_DRIVER_TYPE_HARDWARE`
    with no adapter;
  - `Vendor(id)`: the first hardware adapter of that PCI vendor (0x10DE
    for NVIDIA, wanted by NVENC), enumerated with
    `IDXGIFactory1::EnumAdapters1`. An explicit adapter requires
    `D3D_DRIVER_TYPE_UNKNOWN`. Software adapters are skipped;
  - `Warp`: the WARP software rasterizer, for tests only.
- Flags: `D3D11_CREATE_DEVICE_BGRA_SUPPORT` (WGC needs it). Feature
  levels 11_1 then 11_0.
- `ID3D11Multithread::SetMultithreadProtected(TRUE)` on the immediate
  context (protection is off by default).
- Every device gets a process-unique `DeviceId`. Every texture records
  the `DeviceId` of the device that made it.
- `adapter()` reports the adapter name, PCI vendor and device ids, LUID
  and whether it is software, so logs and tests can say which GPU ran.
- `removed_reason()` wraps `GetDeviceRemovedReason`.
- The WinRT `IDirect3DDevice` that WGC needs is built on demand
  (`winrt_device()`), at open and at `Recreate`, and not stored: the
  `windows` crate gives the WinRT wrapper no `Send`/`Sync`, and storing
  it would need an `unsafe impl` that this design does not need.

One device removes all cross-device synchronization: no shared NT
handles, keyed mutexes or fences. NVENC opens its session on this device
and encodes its textures (ADR-0018). WGC creates its frame pool from it.
Multi-GPU and cross-adapter sharing are future work.

### The `GpuTextureHandle` contract

The `GpuTextureHandle` struct does not change. For Direct3D 11:

- `backend` is `"d3d11"` (`openrecord_gpu::d3d11::BACKEND`).
- `resource` is an `Arc<openrecord_gpu::d3d11::PooledTexture>`: the
  `ID3D11Texture2D`, its `DeviceId`, width, height, DXGI format, and a
  weak reference back to its pool.

Rules:

- A published texture is **read-only**. Any number of clones of the
  handle may read it, on any thread, through the context guard.
- Its pool reuses it only after the **last clone drops**. The weak
  back-reference means a frame may outlive its pool; the texture is then
  simply released.
- A consumer checks `backend` and the `DeviceId`. A frame from another
  backend or device is refused with the consumer's "invalid frame" error.
- media-core's old wording, "one consumer at a time", is corrected. It
  was already false: the canvas loop keeps its last canvas frame and
  repeats it through `with_pts`, which clones the handle.

Compatible additions to media-core (no field or variant changes):

- `FrameStorage { Cpu, Gpu { backend } }` and `VideoFrame::storage()`;
- `GpuTextureHandle::new(backend, Arc<T>)` and
  `GpuTextureHandle::downcast_ref::<T>()`.

### Storage negotiation

Two defaulted trait methods are added in the application layer:
`FrameConverter::output_storage()` and `VideoEncoder::input_storage()`.
Both default to `FrameStorage::Cpu`, so existing implementations are
unchanged.

`Recording::start` keeps its signature. After opening the encoder, and
before opening the container or the capture, it compares the two. On a
mismatch it returns `RecordingError::InvalidPlan`.

GPU or CPU is chosen by which adapters the caller builds:

| Stage | CPU path (unchanged) | GPU path |
|---|---|---|
| capture | `WindowsCapturePort::new` (readback) | `WindowsCapturePort::with_gpu(clock, device)` |
| converter | `CpuConverter` | `D3d11Compositor` |
| encoder | `Rav1eBackend` | `NvencBackend` (step 3, ADR-0018) |

### Immediate-context threading

Every use of the shared immediate context goes through
`D3d11Device::lock_context()`, which returns a `ContextGuard`:

- The guard holds a Rust `Mutex` and calls `ID3D11Multithread::Enter`;
  dropping it calls `Leave`, then releases the mutex.
- `Enter`/`Leave` also serialize the Direct3D 11 work that WGC and the
  NVENC driver issue on their own threads. Microsoft documents this use:
  "Enter and Leave to encapsulate graphics commands that must be
  executed in a specific order".
- The guard is not `Send` (it holds a `MutexGuard`), so `Leave` always
  runs on the thread that called `Enter`.
- The `windows` crate marks `ID3D11DeviceContext` as both `Send` and
  `Sync`. That is a property of the bindings, not a thread-safety
  guarantee, so the compiler does not enforce exclusive use. The
  context therefore stays private to `openrecord-gpu`: it is reached
  only through `ContextGuard::context`, by reference. Like any COM
  interface the reference can be cloned; nothing in the workspace keeps
  a clone past its guard, and review must keep it that way.
- The mutex is not reentrant. Helpers that run commands (readback,
  timers, passes) take `&ContextGuard` rather than locking themselves.
- Resource creation goes through the free-threaded device and needs no
  guard. Some helpers still create resources while holding one (a
  readback's staging texture, an upload texture, the NVENC encoder's
  copy of a texture it still holds); that is allowed and only lengthens
  the hold.
- The guard is never held across a blocking wait on another stage
  (channel send, encoder bitstream lock, a query wait in a callback).
- Each compositor operation starts with `ClearState`, binds the pipeline
  state it needs, and calls `ClearState` again when done, so no view,
  shader, state or buffer of the compositor stays bound.

### What "zero-copy" means here

No GPU-to-CPU readback and no CPU-to-GPU upload on the hot path. There
is exactly **one GPU-to-GPU copy per captured frame**, because the WGC
surface cannot be kept.

In `FrameArrived` on the GPU path:

1. Take a texture from the session's BGRA pool (`B8G8R8A8_UNORM`,
   `BIND_SHADER_RESOURCE`) at the frame's `ContentSize`.
2. Under the context guard, `CopySubresourceRegion` the `ContentSize`
   box from the WGC surface, then `Flush`. Flushing submits the copy
   before the buffer goes back to WGC.
3. `Close` the WGC frame.
4. Submit `VideoFrame::Gpu { Bgra8, SRGB }` with the drop-newest
   producer.

Pool sizing:

- `frame_queue_capacity + 3` textures, created lazily. This covers the
  queue, the canvas's pending frame, one frame in conversion and the
  canvas's last frame.
- The pool may grow to twice that when downstream holds more. Textures
  above the base size are released when they come back.
- When the pool is exhausted, the **new** frame is dropped and counted,
  exactly like a full queue (`DropNewestProducer::record_drop`). The
  drop count reaches the next accepted frame.
- A size or format change starts a new generation. Textures of the old
  generation are released when their last clone drops, never reused.

`WindowsCapturePort::new` keeps the CPU readback path, its code and its
live test.

### Device loss

- `CopySubresourceRegion` and `Flush` return nothing. A removed device
  therefore surfaces only from calls that return an `HRESULT`: WGC
  calls (`TryGetNextFrame`, `Surface`, `Recreate`), texture creation in
  the pool, and query or map calls.
- On any such failure the capture checks `GetDeviceRemovedReason`. It
  emits the existing `CaptureEvent::DeviceLost`, once per session, when
  the error is `DXGI_ERROR_DEVICE_REMOVED`, `_HUNG`, `_RESET` or
  `DXGI_ERROR_DRIVER_INTERNAL_ERROR`, or when the device reports a
  removed reason.
- A lost device found while opening a GPU-delivery session is
  `CaptureError::DeviceLost { recoverable: false }`: reopening the same
  port would reuse the same device.
- Downstream stages map device loss to their own errors (ADR-0018 for
  NVENC). The recording fails. Fragments already complete stay readable
  (ADR-0013).
- Recreating the device and reopening the stages transparently is out of
  scope.
- Device loss cannot be forced here without changing the system, so only
  the error classification is unit-tested.

### GPU compositor

`D3d11Compositor` (crate `openrecord-compositor`, Windows only)
implements `FrameConverter` on the shared device and reports
`FrameStorage::Gpu { backend: "d3d11" }`. The Direct3D passes live in
`openrecord_gpu::d3d11::ComposeEngine`, so the compositor crate keeps
`#![forbid(unsafe_code)]`. `CpuConverter` stays the fallback, and the new
`CpuSceneCompositor` is the CPU reference for scenes.

Inputs and output:

- Sources are `"d3d11"` BGRA8 or RGBA8 textures of the same device,
  checked against the size and format the frame claims, or CPU BGRA8 or
  RGBA8 frames. CPU frames are uploaded into reused textures; a frame
  drawn again is not uploaded again (as ADR-0030 does in the preview).
- The output is an NV12 texture of the canvas size, limited range,
  BT.709 or BT.601, from a pool. `DEFAULT_OUTPUT_TEXTURES` = 9 are kept:
  the canvas-to-encoder queue (4), the canvas's last frame, 2 inside the
  encoder, 1 being rendered and 1 spare. At most `MAX_OUTPUT_TEXTURES` =
  16 are alive.
- When every output texture is still held downstream, rendering fails
  with `CompositorError::Unsupported` and the recording stops. The canvas
  never waits on the pool. An encoder that holds more frames (look-ahead,
  B-frames) must size the pool with `with_output_textures`.

Two pipelines share the NV12 stage:

- **Fit** (`FrameConverter::convert`). An integer area average writes an
  `R8G8B8A8_UINT` canvas, black outside the placement. It uses the same
  source spans, sums and rounding as `CpuConverter`, so the result is
  bit-exact.
- **Scene** (`D3d11Compositor::compose(&Scene, sources, pts)`). Layers
  are drawn back to front onto an `R32G32B32A32_FLOAT` canvas cleared to
  the background color:
  - each layer is one draw of a fullscreen triangle, scissored to the
    layer's canvas bounds;
  - the pixel shader maps the pixel center back through rotation,
    destination rectangle and crop into source texels, and discards
    pixels outside the layer;
  - it samples with an area average when the layer is axis-aligned and
    downscaled, and bilinear otherwise, clamped to the crop;
  - it multiplies by the opacity; the hardware blend is `ONE`,
    `INV_SRC_ALPHA` (Normal on premultiplied color).
- Texels are premultiplied before filtering. For an unfiltered texel
  this is the same as the straight-alpha Normal formula. For filtered
  samples, transparent neighbours no longer darken the edge. This
  refines the design note that called for straight-alpha sampling.
- **NV12.** Render-target views `R8_UINT` on the luma plane and
  `R8G8_UINT` on the chroma plane, which the `DXGI_FORMAT` reference
  lists as valid NV12 plane views. The luma pass runs at full size; the
  chroma pass runs at half size and averages 4 pixels. Both use the
  integer BT.709 or BT.601 limited-range math of `CpuConverter`
  (coefficients scaled by 2^16, arithmetic `>> 16`). For scenes the same
  passes first quantize the float canvas with
  `floor(clamp(c, 0, 255) + 0.5)`.
- **Numerics.** Divisions, trigonometry and per-layer constants are
  computed on the CPU in `f32` and passed in constant buffers. Shaders are
  compiled with IEEE strictness. On the GPU only multiplies and adds
  remain, apart from the area filter's `sum / weight`. Rotations by whole
  quarter turns use exact cosine and sine. `CpuSceneCompositor` runs the
  same `f32` operations in the same order.
- **Shaders.** HLSL sources are in `crates/gpu/src/d3d11/shaders`. They
  are compiled at run time with `D3DCompile` from `d3dcompiler_47.dll`,
  which is loaded from System32 with
  `LoadLibraryExW(LOAD_LIBRARY_SEARCH_SYSTEM32)` on first use. A missing
  DLL is therefore an error when the compositor is created, not a
  failure to start the process. Bytecode is cached per process; the first
  compile took 31 to 40 ms here. No build-time shader tool and no
  compiled blobs in Git.
- **Format support.** `CheckFormatSupport` runs at creation: NV12
  (texture 2D, render target), `R8G8B8A8_UINT` (render target, shader
  load) and `R32G32B32A32_FLOAT` (render target, blendable, shader load).
  The plane views are probed on a 2×2 NV12 texture.
- **Context use.** Each `convert` or `compose` acquires its output
  texture first, then holds one `ContextGuard` for upload, passes,
  unbinding and `Flush`. It never waits on the GPU. Optional timestamp
  queries (`enable_gpu_timing`) are polled; `gpu_times(true)` waits and
  is meant for measurements only.
- **Errors.** A texture of another device or backend, or one whose size
  or format differs from what its frame claims, is
  `CompositorError::InvalidFrame`. Device loss is
  `CompositorError::Unsupported("GPU device removed (HRESULT ...) during
  <call>")`, with no new error variant. Any other GPU failure is also `Unsupported`. The
  recording then fails, as described under device loss.

Tolerance, stated before measuring:

- Fit against `CpuConverter`: bit-exact, max |Δ| = 0 on Y, Cb and Cr.
- Scene against `CpuSceneCompositor`: max |Δ| ≤ 1 on every sample outside
  the edge band. A sample is in the edge band when its pixel center lies
  within 1 px of the boundary of a layer rotated by other than a quarter
  turn; a chroma sample is in it when one of its four luma pixels is.
  Inside the band |Δ| ≤ 8 is allowed. Samples with |Δ| > 1 are at most
  0.5 % of all samples, and the mean |Δ| over all samples is at most
  0.25.
- Scenes are not required to be bit-exact. The Direct3D 11
  floating-point rules let add and multiply truncate instead of rounding
  to nearest (within 0.5 ULP), let a fused multiply-add be off by 1 ULP
  per step, and only require a division to be as accurate as a
  reciprocal followed by a multiply. Coverage of a pixel center that lies
  exactly on a rotated edge can also differ.

`crates/compositor/tests/d3d11_parity.rs` checks both, with synthetic
inputs only, on WARP and on the default hardware adapter. It is not
ignored, because WARP ships with every Windows installation. Results are
under Measurements.

## Options considered

### wgpu

- Pros: one API for Direct3D 12, Vulkan and Metal; safe Rust.
- Cons:
  - its backends do not take WGC's Direct3D 11 textures, nor give
    NVENC a Direct3D 11 input texture, without shared NT handles on a
    second device;
  - it adds a large dependency tree for a path that is Windows-specific
    today. Rejected for the Windows interop path.
- License: MIT OR Apache-2.0.

### Shared NT handles and keyed mutexes between per-adapter devices

- Pros: each adapter keeps its own device; the general multi-GPU
  answer.
- Cons: a second device, cross-device synchronization on every frame,
  and more failure modes, for no gain on one GPU. Kept for multi-GPU
  later.

### D3D11On12

- Pros: a path to a Direct3D 12 compositor later.
- Cons: NVENC and WGC both speak Direct3D 11, and the 11-on-12 layer
  adds its own synchronization and overhead. Rejected for now.

### Hand the WGC surface downstream without a copy

- Pros: no copy at all.
- Cons: forbidden by the WGC documentation once the frame is closed. The
  frame pool would have to grow to cover every frame in flight, and a
  slow encoder would stall capture. Rejected.

### Put the Direct3D code in `openrecord-capture`

- Pros: no new crate.
- Cons: the compositor and NVENC would depend on the capture adapter,
  an adapter-to-adapter dependency that ADR-0002 forbids without an
  exception. Each adapter would also need its own `windows` version
  discipline. Rejected in favour of an explicit layer.

## Consequences

- Capture can deliver `VideoFrame::Gpu` frames that never leave the GPU.
  The CPU readback path stays the fallback and stays tested.
- `CpuConverter` refuses GPU frames, as before (`Unsupported`), and
  `Recording::start` refuses plans whose converter output and encoder
  input storage disagree. Nothing checks before the first frame that the
  capture's storage suits the converter: a GPU capture paired with
  `CpuConverter` fails on its first frame.
- `openrecord-gpu` is the one place where Direct3D 11 interop code is
  reviewed. `cargo deny check` is unaffected: no new crates.io package.
- Correctness of the shared immediate context rests on
  `ID3D11Multithread` protection and on every user going through the
  guard. Without a debug layer, a 4-thread stress test that checks
  pixel content is the evidence.
- The copy-then-close order relies on WGC's documented check-out pattern
  plus `Flush`. A live test reads a delivered texture back and checks it
  is a real desktop image.
- On Windows the compositor crate depends on `openrecord-gpu` (adapter to
  GpuInterop, allowed by the amendment above). The CPU compositors build
  and run on every platform.
- The scene compositor is not yet wired into the recording canvas, which
  calls `FrameConverter::convert` only. A canvas that composes scenes is
  later work, together with masks, chroma key and color correction.
- NVENC (ADR-0018) reads the compositor's textures: live 1080p60
  recordings of the screen keep 60 fps with no frame copied to the CPU
  (`docs/benchmarks.md`). The desktop app does not select the GPU path
  yet.
- Follow-up: multi-GPU and hybrid laptops, which are not verified here. GPU compositing on Linux and macOS is not designed
  yet.

## Measurements

Measured on 2026-12-12, release builds, on one machine: Windows 11 Pro
10.0.26300, NVIDIA GeForce RTX 3090 Ti (driver 621.40) as the shared
device, primary display 3440×1440 at 100 Hz. The desktop content was
whatever was on screen; other builds ran on the machine at the same
time, so absolute numbers carry noise.

`crates/capture/tests/wgc_gpu_live.rs` captures the primary display for
5 s with GPU delivery, then 5 s with CPU readback, in the same process.
The consumer drops each frame on receipt. "Callback" is the wall time of
the WGC frame callback from taking the frame to enqueuing it. "GPU copy"
is the GPU time of the `CopySubresourceRegion`, from timestamp queries
polled without waiting.

| Run | GPU path: callback mean / p95 / max | GPU copy mean / p95 / max | CPU path: callback mean / p95 / max |
|---|---|---|---|
| 1 | 0.112 / 0.163 / 0.639 ms (229 frames) | 0.080 / 0.130 / 0.131 ms | 6.52 / 7.88 / 8.75 ms (208 frames) |
| 2 | 0.105 / 0.135 / 0.650 ms (201 frames) | 0.103 / 0.215 / 0.246 ms | 3.85 / 5.71 / 9.37 ms (207 frames) |
| 3 | 0.101 / 0.133 / 0.570 ms (211 frames) | 0.104 / 0.214 / 0.232 ms | 3.33 / 3.68 / 4.48 ms (232 frames) |
| 4 | 0.119 / 0.154 / 0.662 ms (248 frames) | 0.070 / 0.108 / 0.117 ms | 3.87 / 4.82 / 5.68 ms (246 frames) |

Runs 1 to 3 predate two fixes that touch only error paths (the device-loss
hint at open, and a failed timing query); run 4 is the final code.

- No frame was dropped and no GPU copy went untimed in any run.
- `crates/capture/tests/wgc_live.rs` (CPU readback, unchanged), run in
  the same session: 117 frames in 3 s, readback mean 5.68 ms, max
  11.18 ms; at the final code, 132 frames, mean 5.78 ms, max 8.75 ms.
  The earlier reference for the same display is 5.48 ms mean and
  17.46 ms max.
- Per frame, the GPU path costs the capture thread about 0.1 ms against
  3.3 to 6.5 ms for readback in the same runs, and 5.5 ms for the
  reference: about 30 to 60 times less. The CPU memory traffic of
  readback (19.8 MB per 3440×1440 frame, about 2 GB/s at 100 fps) is
  gone.
- A consumer that keeps every frame stops at 12 textures (2 × (3 + 3))
  and the following 192 to 233 frames of 5 s were dropped and counted as
  pool exhaustion, with no further allocation.
- One delivered texture per run was read back after the capture: 3440×1440
  with 262 to 523 distinct colors in a sparse sample, so the copy carried
  the desktop image.
- On the same device, four 1024×1024 BGRA copies take about 49 µs of GPU
  time (`crates/gpu/tests/d3d11_device.rs`), and 1.7 ms on WARP.

### GPU compositor

Parity (`cargo test --release -p openrecord-compositor --test
d3d11_parity -- --nocapture`, also run in debug), on WARP ("Microsoft
Basic Render Driver", feature level 11_1) and on the RTX 3090 Ti:

- Fit, bit-exact on both adapters in every case:
  - BT.709 canvases: 3440×1440 onto 640×360, 1280×720 and 1920×1080;
    1920×1080 onto the same three; 1280×720 upscaled onto 1920×1080; a
    1080×1920 portrait pillarboxed onto 1280×720; 1001×777 onto 640×360;
    a CPU 1920×1080 frame through the upload path;
  - BT.601 and RGBA8: a BGRA source onto a BT.601 1280×720 canvas, and an
    RGBA8 source onto BT.709 1280×720 and BT.601 640×360 canvases;
  - a full-canvas 1:1 scene layer against `CpuConverter`.
- Scenes on a 1280×720 canvas:
  - (a) opaque 1:1 with a crop;
  - (b) half opacity and 4× downscaling over a colored background;
  - (c) a 30° rotation with opacity 0.8 over an alpha ramp;
  - (d) four overlapping layers: area downscale, bilinear upscale from a
    CPU frame, a −15° translucent checkerboard, and a cropped layer at a
    fractional position with opacity 0.6;
  - (e) a BT.601 canvas with RGBA8 sources, one layer turned 90° at
    opacity 0.7 and one turned 12.5° over an alpha ramp.
- Results:
  - WARP: |Δ| = 0 on every Y, Cb and Cr sample of all five scenes.
  - RTX 3090 Ti: |Δ| = 0 everywhere except one luma sample with |Δ| = 1
    in scene (d), outside the edge band.
- Negative controls, run once and not committed:
  - shifting the bilinear sample position by half a texel gave |Δ| = 72;
  - moving the left edge of the area footprint inward by 0.1 output px
    gave |Δ| = 13;
  - rounding the fit average up by one broke bit-exactness.
  All three failed the test. A shift of the bilinear position by 0.001
  texel stayed within the tolerance, as a perturbation that small should.

Time (`cargo test --release -p openrecord-compositor --test
d3d11_measure -- --ignored --nocapture`) on the RTX 3090 Ti:

- The fit source is a 3440×1440 BGRA texture. The scene has four
  layers: that texture over the whole canvas; a 1280×720 texture in a
  corner at 35 % of the canvas size; a 640×360 overlay with an alpha
  ramp, turned −15° at opacity 0.8; and a 400×200 crop of the first
  texture at 1:1, opacity 0.6, at a fractional position.
- Each case renders 30 warm-up frames, then 300 timed frames one at a
  time. GPU times come from timestamp queries; every sample on this
  adapter was a multiple of 32 ns.
- "CPU submit" is the wall time of `convert` or `compose` on the calling
  thread, before any wait.
- "Back to back" submits 300 frames without waiting, then reads the last
  one back. That waits until the GPU has run every frame, so the figure
  is GPU-bound throughput, readback included.

| Canvas | Case | GPU composite mean / p95 / max | GPU NV12 convert mean / p95 / max | CPU submit mean / p95 | Back to back per frame | CPU compositor per frame |
|---|---|---|---|---|---|---|
| 1920×1080 | fit | 37.2 / 37.9 / 39.9 µs | 19.4 / 19.5 / 27.6 µs | 49 / 83 µs | 85 µs | 14.0 ms (`CpuConverter`) |
| 1920×1080 | 4 layers | 201 / 206 / 225 µs | 86.3 / 88.1 / 91.1 µs | 70 / 102 µs | 331 µs | 105 ms (`CpuSceneCompositor`) |
| 3440×1440 | fit | 61.5 / 62.5 / 65.3 µs | 53.3 / 54.3 / 58.4 µs | 40 / 63 µs | 148 µs | 36.6 ms (`CpuConverter`) |
| 3440×1440 | 4 layers | 446 / 448 / 694 µs | 195 / 198 / 200 µs | 61 / 87 µs | 779 µs | 151 ms (`CpuSceneCompositor`) |

- Two more runs gave GPU means within 1 % of these. CPU submit means
  ranged from 42 to 65 µs. Back to back per frame ranged from 82 to 96,
  331 to 351, 148 to 163 and 739 to 797 µs. The CPU compositors took
  12.7 to 14.0, 102 to 111, 36.6 to 39.9 and 151 to 160 ms.
- The four-layer scene at 3440×1440 costs about 0.64 ms of GPU pass time
  per frame, under 4 % of a 60 fps frame, against 150 ms or more for the
  CPU reference.
- Back to back is above the sum of the two pass times. The timestamps
  cover only the passes, not the canvas clear, state changes or gaps
  between submissions, and the figure includes the final readback.
- The final readback took 50 to 53 ms in the 3440×1440 scene case. The
  GPU was therefore that far behind the CPU when the loop ended: the
  loop is GPU-bound.
- The scene's NV12 conversion costs more than the fit's (86 against
  19 µs at 1920×1080) because it reads the 16-byte float canvas rather
  than the 4-byte integer one.
- Shader compilation took 31 to 40 ms on first use in each process.
  Creating a compositor took 0.5 to 1.1 ms.
- Not measured: the AMD integrated GPU, WARP timing, P010 output.

## Compliance and license notes

No new third-party crate. `windows` 0.101 (MIT OR Apache-2.0) is
already recorded in `NOTICE`; only its feature list grows (for the
compositor: `Win32_Graphics_Direct3D_Fxc` and
`Win32_System_LibraryLoader`). `d3dcompiler_47.dll` is part of Windows
and is not redistributed.

## References

- Microsoft, Introduction to Multithreading in Direct3D 11:
  <https://learn.microsoft.com/en-us/windows/win32/direct3d11/overviews-direct3d-11-render-multi-thread-intro>
- Microsoft, `ID3D11Multithread`:
  <https://learn.microsoft.com/en-us/windows/win32/api/d3d11_4/nn-d3d11_4-id3d11multithread>
- Microsoft, `D3D11CreateDevice` (explicit adapter needs
  `D3D_DRIVER_TYPE_UNKNOWN`):
  <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice>
- Microsoft, `ID3D11Device::GetDeviceRemovedReason`:
  <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11device-getdeviceremovedreason>
- Microsoft, Handling device-removed scenarios:
  <https://learn.microsoft.com/en-us/windows/uwp/gaming/handling-device-lost-scenarios>
- Microsoft, Screen capture (frame check-out, `ContentSize`, `Recreate`):
  <https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture>
- Microsoft, DXGI formats and format support at feature level 11_0:
  <https://learn.microsoft.com/en-us/windows/win32/api/dxgiformat/ne-dxgiformat-dxgi_format>,
  <https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/format-support-for-direct3d-11-0-feature-level-hardware>
- Microsoft, `D3DCompile` and its compile flags:
  <https://learn.microsoft.com/en-us/windows/win32/api/d3dcompiler/nf-d3dcompiler-d3dcompile>,
  <https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/d3dcompile-constants>
- Microsoft, `LoadLibraryExW` (`LOAD_LIBRARY_SEARCH_SYSTEM32`):
  <https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw>
- Microsoft, `ID3D11Device::CheckFormatSupport`:
  <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11device-checkformatsupport>
- Microsoft, `D3D11_RENDER_TARGET_BLEND_DESC`:
  <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ns-d3d11-d3d11_render_target_blend_desc>
- Microsoft, rasterization rules (pixel centers) and floating-point rules:
  <https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-rasterizer-stage-rules>,
  <https://learn.microsoft.com/en-us/windows/win32/direct3d11/floating-point-rules>
- NVIDIA, NVENC Video Encoder API Programming Guide 13.0 (session on a
  Direct3D 11 device):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/index.html>
