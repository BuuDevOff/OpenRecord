# ADR-0128: Transfer counters per device and a bridge between two devices

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.6 and 4.6b; builds on
  [ADR-0017](0017-gpu-texture-interop.md) (one shared device, the
  `GpuTextureHandle` contract), [ADR-0008](0008-windows-display-capture.md)
  (the CPU readback fallback), [ADR-0030](0030-gpu-program-preview.md)
  (the preview's readback ring) and
  [ADR-0088](0088-media-pipeline-metrics.md) (media metrics).
- **Supersedes / superseded by:** none

## Context

ADR-0017 promises one GPU-to-GPU copy per captured frame and no CPU
round trip on the shared-device path. Nothing counted it: the capture
timed its copies, the preview timed its last read, and the CPU fallback
timed its readbacks, each in its own report. A test could not say "this
run moved nothing to the CPU", and a report could not say how many
copies a frame cost.

ADR-0017 also deferred cross-device sharing ("kept for multi-GPU
later"). Two stages that hold different `D3d11Device`s, such as a
capture device and a compositor device, had no way to pass a texture
except through CPU memory by hand.

## Decision

### Transfer counters

- `openrecord_gpu::TransferCounters` holds running totals: GPU copies
  and their bytes, uploads and readbacks with their bytes and the wall
  time the calling thread spent. Each record is one relaxed, saturating
  atomic add; no lock. It is platform-independent.
- Every `D3d11Device` owns one. `D3d11Device::transfers()` returns a
  `TransferStats` snapshot. `since()` gives the transfers of a run,
  `per_frame(frames)` the copies, CPU transfers, bytes and CPU time per
  frame, and `is_zero_copy()` whether nothing crossed to CPU memory.
- The primitives of `openrecord-gpu` record on the device that runs
  them, so their callers are counted without code of their own:
  `copy_region`, `copy_texture` and the new `copy_region_from` (a GPU
  copy of the region's bytes), `write_texture` and everything built on it
  (`upload_image`, `UploadSlot`, the compositor's CPU sources: an upload),
  `read_texture`, `read_p010` and the preview ring's read (a readback).
- Bytes are those of the region in its format: 4 per pixel for 8-bit
  BGRA/RGBA, 1.5 for NV12, 3 for P010, and so on. A format the crate does
  not size counts the copy with 0 bytes. Readbacks count the bytes copied
  into CPU memory, row padding included for a whole staging texture.
- `copy_region_from` copies a region off the source's origin with the
  same checks as `copy_region`. The capture's GPU delivery now uses it
  instead of its own `CopySubresourceRegion`, so no capture copy escapes
  the count.
- The WGC capture session's `WgcStats` keeps a `TransferCounters` of its
  own, since the readback path runs on a private device that is not a
  `D3d11Device`: one GPU copy per delivered frame on the zero-copy path,
  one readback per frame with its bytes and time on the readback path,
  which is the cost of the bounded CPU fallback. `WgcStats::transfers()`
  reads it. `DuplicationStats` (the DXGI Desktop Duplication fallback,
  ADR-0077) does the same for its readbacks.
- Nothing in the application layer changes. `VideoCaptureMetricsSnapshot`
  is built with struct literals in several crates, so a new field would
  break them; carrying transfers to `MediaMetrics` (ADR-0088) is a
  separate, additive step.

### Device bridge

`openrecord_gpu::d3d11::DeviceBridge::new(source, target, capacity)`
moves BGRA8 or RGBA8 textures of `source` into textures of a pool of
`target` (`capacity` kept, twice that alive at most):

- **Shared texture** when both devices report the same adapter LUID and
  a 2×2 probe opens on both. The bridge makes a texture with
  `D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX` (and shader-resource and
  render-target binding) on the source, takes its handle with
  `IDXGIResource::GetSharedHandle`, and opens it on the target with
  `ID3D11Device::OpenSharedResource`. Per frame: under the source's
  guard, `AcquireSync(0)`, copy the frame in, `ReleaseSync(1)`; then
  under the target's guard, `AcquireSync(1)`, copy it out into a pooled
  texture, `ReleaseSync(0)`, `Flush`. Two GPU copies, one on each
  device, and no CPU transfer.
- **CPU copy** otherwise, or when asked with `DeviceBridge::cpu_copy`:
  one `read_texture` on the source and one `write_texture` on the target
  per frame, both counted. `mode()` says which, with the reason for a
  fallback.
- One guard at a time: the source's guard is dropped before the
  target's is taken, so the bridge never holds two contexts. Each side
  flushes its copy before it releases the key.
- The key wait runs under the waiting side's own guard, because the
  keyed mutex orders that context's commands. This is an exception to
  ADR-0017's rule against holding a guard across a wait on another
  stage. It is bounded by the sync timeout, and within one bridge the
  key is always free when asked for, since the same call released it
  just before.
- Every key wait is bounded (`DEFAULT_SYNC_TIMEOUT_MS` = 500,
  `with_sync_timeout`). `AcquireSync` reports `WAIT_TIMEOUT` and
  `WAIT_ABANDONED` as success codes, which the `windows` crate's wrapper
  turns into `Ok`; the bridge calls the method through its vtable and
  turns both into `GpuError::Api`. A failed pass drops the shared
  texture, so the keys start over in step with a new one.
- The shared texture is re-made when the frame size or format changes;
  the target pool is re-made when the format changes.
- A texture of another device is `GpuError::WrongDevice`; NV12 and other
  formats are `GpuError::Invalid`; a bridge from a device to itself is
  refused (`Invalid`): one device shares its textures directly
  (ADR-0017). An exhausted target pool is `PoolExhausted`, before any
  copy.

The shared handle is the legacy (non-NT) kind. It needs no handle to be
closed and no new feature of the `windows` crate; NT handles
(`IDXGIResource1::CreateSharedHandle`) would need the `Win32_Security`
feature and buy cross-process sharing, which nothing here needs.

## Options considered

### Count in each adapter crate

- Pros: no change to `openrecord-gpu`.
- Cons: capture, compositor and NVENC would each count differently, and
  a copy issued through the shared helpers would need a second call to
  be counted. Rejected: the primitives are the one place every transfer
  passes.

### Process-wide counters

- Pros: one figure for the whole process.
- Cons: tests run in parallel, each with its own device, and could not
  isolate their own run; the preview and the recording would mix.
  Rejected for per-device counters, which a report can still sum.

### NT handles and a fence instead of a keyed mutex

- Pros: the documented modern sharing path; fences allow pipelining.
- Cons: `ID3D11Fence` needs `ID3D11Device5` and the `Win32_Security`
  feature; a keyed mutex is enough for one frame at a time and works on
  WARP, where the tests run. Kept for later if the bridge needs to
  pipeline frames.

## Consequences

- Tests can prove the zero-copy promise. On WARP: 24 frames through the
  capture's GPU delivery cost 24 GPU copies and no upload or readback
  (`crates/capture`, `gpu_delivery` tests); captured frames fitted or
  composited to NV12 by the Direct3D 11 compositor cost one GPU copy
  per captured source and nothing else
  (`crates/compositor/tests/d3d11_zero_copy.rs`); a readback afterwards
  moves the counter, as a positive control. CPU frames cost one counted
  upload each (91 µs for a 160×90 frame on WARP in one debug run).
- The bridge was tested on two WARP devices only
  (`crates/gpu/tests/d3d11_bridge.rs`): frames arrive intact, sizes and
  formats change, two threads keep their frames apart, an unreleased key
  times out. Frames bridged from a capture device to a compositor on a
  second device reach NV12 with two GPU copies on the first, one on the
  second and no CPU transfer (`d3d11_zero_copy.rs`). The CPU copy
  fallback makes a new staging texture and buffer per frame; it was only
  run at 64×40 and its cost at real frame sizes is not measured. Two hardware devices on one adapter, and two adapters
  (where the bridge falls back to the CPU copy because the LUIDs
  differ), were not run here: GPU tests on this machine stay on WARP.
  A hybrid laptop is not verified.
- Nothing in the app creates a bridge yet: the recording still uses one
  shared device (ADR-0017). A stage with its own device (the preview
  after a device-loss recovery, ADR-0106, or a second adapter) can use
  it.
- Follow-up: report `TransferStats::per_frame` in the recording log and
  feed it to `MediaMetrics` (ADR-0088), through an additive port method,
  so the app shows copies per frame.

## Compliance and license notes

No new dependency and no new feature of an existing one. Direct3D 11 and
DXGI ship with Windows.
