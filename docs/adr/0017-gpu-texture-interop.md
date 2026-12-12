# ADR-0017: GPU texture interop: device ownership, GpuTextureHandle contract, synchronization, threading

- **Status:** proposed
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
  and macOS the crate compiles to an empty library.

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
| converter | `CpuConverter` | `D3d11Compositor` (step 2) |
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
  context therefore stays private to `openrecord-gpu`: the only way to
  reach it is through a live guard.
- The mutex is not reentrant. Helpers that run commands (readback,
  timers, passes) take `&ContextGuard` rather than locking themselves.
  Resource creation goes through the free-threaded device, off the
  guard.
- The guard is never held across a blocking wait on another stage
  (channel send, encoder bitstream lock, a query wait in a callback).
- Each pass binds the pipeline state it needs and unbinds its views
  when done (step 2).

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
- `CpuConverter` refuses GPU frames, as before. A GPU frame reaches only
  a GPU converter, and `Recording::start` refuses plans whose converter
  output and encoder input storage disagree.
- `openrecord-gpu` is the one place where Direct3D 11 interop code is
  reviewed. `cargo deny check` is unaffected: no new crates.io package.
- Correctness of the shared immediate context rests on
  `ID3D11Multithread` protection and on every user going through the
  guard. Without a debug layer, a 4-thread stress test that checks
  pixel content is the evidence.
- The copy-then-close order relies on WGC's documented check-out pattern
  plus `Flush`. A live test reads a delivered texture back and checks it
  is a real desktop image.
- Follow-up: the GPU compositor (step 2), NVENC (ADR-0018), and multi-GPU
  and hybrid laptops, which are not verified here.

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

## Compliance and license notes

No new third-party crate. `windows` 0.101 (MIT OR Apache-2.0) is
already recorded in `NOTICE`; only its feature list grows.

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
- NVIDIA, NVENC Video Encoder API Programming Guide 13.0 (session on a
  Direct3D 11 device):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/index.html>
