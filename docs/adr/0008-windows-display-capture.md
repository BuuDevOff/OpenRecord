# ADR-0008: Windows display capture with Windows.Graphics.Capture

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.1, 4.5, 4.6. Implements the port of
  [ADR-0006](0006-capture-abstraction.md) on the clock of
  [ADR-0007](0007-media-clock-and-encode-loop.md).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0017 (supersedes the "zero-copy GPU frames later"
  deferral; the rest of this ADR stands).

## Context

The capture port had only a synthetic fixture. Windows is the first
platform with real hardware available for verification (Windows 11,
NVIDIA RTX 3090 Ti, three displays). Windows offers three ways to
capture a display:

- **Windows.Graphics.Capture (WGC)**: the modern API behind the Snipping
  Tool and Teams screen sharing. Displays and windows, cursor control,
  GPU textures, works with HDR and multiple GPUs, Windows 10 1903+.
- **DXGI Desktop Duplication**: displays only, one duplication per output
  per process, no window capture, the cursor must be composed by hand.
- **GDI `BitBlt`**: CPU only, slow, no HDR. Not viable at 60 fps.

## Decision

Capture displays with **WGC**, through Microsoft's official **`windows`
crate 0.101** (`MIT OR Apache-2.0`), in
`crates/capture/src/windows/`.

- **Enumeration.** GDI (`EnumDisplayMonitors`, `GetMonitorInfoW`,
  `EnumDisplaySettingsW`) lists displays with their physical resolution
  and refresh rate, primary first. Source ids use the GDI device name
  (`windows.display:\\.\DISPLAY1`), which stays stable while the display
  is attached, unlike `HMONITOR` handles.
- **Session.** A hardware Direct3D 11 device with BGRA support, a
  `GraphicsCaptureItem` created through `IGraphicsCaptureItemInterop`, a
  free-threaded frame pool of two BGRA buffers, cursor capture per
  `VideoCaptureConfig::capture_cursor`, and `MinUpdateInterval` set from
  the requested frame rate where the OS supports it.
- **Frames.** The `FrameArrived` callback runs on a system thread-pool
  thread. It copies the texture into a reusable staging texture, maps it
  and copies the bytes into an `Arc<[u8]>` that keeps the GPU row pitch
  (`VideoFrame::Cpu`, `Bgra8`, `ColorSpace::SRGB`), then enqueues it with
  the same drop-newest producer as every backend (ADR-0006). This is the
  bounded CPU fallback; a zero-copy GPU path is a later decision.
- **Time.** WGC stamps frames with QPC time. At open, the session samples
  the media clock and QPC once and adds that offset to every frame, so
  frames carry their *capture* time on the media clock, not their
  arrival time. On Windows `Instant` is QPC-based, so the two do not
  drift.
- **Lifecycle.** The source's `Closed` event emits `SourceClosed`;
  `DXGI_ERROR_DEVICE_REMOVED` or `_RESET` during readback emits
  `DeviceLost`. A content-size change re-creates the pool at the new
  size. Stop and drop unregister the callbacks and close the WGC objects
  once.
- **Permissions.** Desktop apps need no consent prompt for display
  capture; `permission_state(ScreenCapture)` reports `Granted` when WGC
  is supported and `Denied` otherwise.
- **`unsafe`.** COM and Direct3D 11 calls require it. The capture crate
  moves from `forbid(unsafe_code)` to `deny(unsafe_code)`; only the
  `windows` module allows it, with `clippy::undocumented_unsafe_blocks`
  enabled so every block states why it is sound. The one
  `unsafe impl Send` (the Direct3D context) is justified by the mutex
  that serializes all access to it.

## Options considered

### `windows-capture` crate

- Pros: a ready-made WGC wrapper.
- Cons: third-party, and it owns the threading and buffer model we need
  to control (callback thread, queue policy, timestamps). The mandate
  prefers official SDK bindings. Rejected.

### DXGI Desktop Duplication first

- Pros: slightly lower latency on some drivers.
- Cons: no window capture, per-output exclusivity, manual cursor. Kept
  as a possible fallback for old Windows builds, not the primary path.

### Zero-copy GPU frames from day one

- Pros: no readback.
- Cons: needs the GPU compositor and shared-texture interop, which do
  not exist yet. The CPU path ships now and is measured, so the cost the
  zero-copy path must beat is known.

## Measurements

Live test `crates/capture/tests/wgc_live.rs` on Windows 11
(10.0.26300), NVIDIA RTX 3090 Ti, primary display 3440×1440 at 100 Hz,
3 seconds of capture of a normally changing desktop:

| Build | Frames | Dropped | Readback mean | Readback max | Bytes per frame |
|---|---|---|---|---|---|
| debug | 118 | 0 | 6.76 ms | 8.66 ms | 19 906 560 (stride 13 824) |
| release | 118 | 0 | 5.48 ms | 17.46 ms | 19 906 560 (stride 13 824) |

WGC only delivers a frame when the display content changes, so the
frame count reflects desktop activity, not a capture limit. The
media-clock span of the received frames was 3.0007 s for 3 s of
capture. The readback mostly waits for the GPU copy at `Map`, not the
memcpy: at 60 fps on this display it uses about a third of each frame's
budget on the callback thread, which is acceptable for a fallback and
is the cost the zero-copy path will remove.

## Consequences

- `openrecord-capture` depends on `windows` 0.101 on Windows only.
  `NOTICE` records it. `cargo deny check` stays clean.
- Not covered yet, tracked in `TASK.md`: window capture, game capture,
  DXGI fallback, HDR (10-bit and scRGB formats), region cropping, and the
  zero-copy GPU path. Resize and source loss were exercised live on
  2026-12-22 by a window resized and closed while captured (ADR-0076); no
  display was resized or unplugged.
- The live test needs an interactive desktop, so it is `#[ignore]` and
  not run in CI. CI only proves the backend compiles and passes clippy
  on Windows.

## References

- Microsoft: Windows.Graphics.Capture namespace, `Direct3D11CaptureFramePool`,
  `GraphicsCaptureSession.MinUpdateInterval`.
- Microsoft: `IGraphicsCaptureItemInterop::CreateForMonitor`.
- `windows` crate: <https://github.com/microsoft/windows-rs>.
