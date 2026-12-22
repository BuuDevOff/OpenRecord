# ADR-0077: DXGI Desktop Duplication as the display capture fallback

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.1d. Completes the fallback that
  [ADR-0008](0008-windows-display-capture.md) kept for later, behind the
  port of [ADR-0006](0006-capture-abstraction.md), on the clock of
  [ADR-0007](0007-media-clock-and-encode-loop.md).
- **Supersedes / superseded by:** none

## Context

ADR-0008 captures displays with Windows.Graphics.Capture (WGC) and keeps
DXGI Desktop Duplication as a fallback for Windows builds without WGC
(before Windows 10 1903) or where WGC cannot be created. Duplication
works differently from WGC: it is pulled (`AcquireNextFrame` with a
timeout) rather than pushed by a callback, one process may hold one
duplication of an output at a time, the device must be created on the
adapter that drives the output, the duplication is lost on every mode
change and desktop switch (`DXGI_ERROR_ACCESS_LOST`), and the cursor is
not part of the image.

## Decision

Add `DxgiDuplicationPort` in `crates/capture/src/windows/duplication/`,
a second `VideoCapturePort` for Windows displays, and
`display_capture_port(clock)`, which returns the WGC port when
`GraphicsCaptureSession::IsSupported()` and the duplication port
otherwise.

- **Sources.** The same `windows.display:\\.\DISPLAYn` ids, from the
  same GDI enumeration, primary first, so a caller can switch backends
  without translating ids.
- **Thread.** Each session owns one thread. DXGI and Direct3D objects
  are created and used only there, so nothing needs an `unsafe impl
  Send`. `open` waits for the thread to create the first duplication, so
  an output that cannot be duplicated fails at open; frames are acquired
  only after `start`, because the first acquisition of a new duplication
  is the one that returns the whole desktop, still or not.
- **Output lookup.** Each (re-)creation uses a fresh DXGI factory (a
  factory's lists go stale after a mode change), walks adapters and
  outputs, takes the attached output whose device name matches, and
  creates a Direct3D 11 device on that adapter
  (`D3D_DRIVER_TYPE_UNKNOWN`, BGRA support).
- **Frames.** `AcquireNextFrame` waits at most 50 ms, which also bounds
  how long `stop` waits. A timeout is no new frame. A frame whose
  `LastPresentTime` is zero only moved the pointer and delivers nothing.
  Otherwise the image is copied into a reusable staging texture, mapped,
  copied into an `Arc<[u8]>` that keeps the row pitch (`VideoFrame::Cpu`,
  `Bgra8`, `ColorSpace::SRGB`), and the frame is released. Frames are
  enqueued with the drop-newest producer of every backend.
- **Time.** `LastPresentTime` is a QPC count. It is converted to
  nanoseconds with the QPC frequency and moved onto the media clock with
  the offset sampled at open, as WGC frames are, and kept non-decreasing
  and no earlier than the open time: the first image of a new
  duplication carries the time the desktop last changed, which on a
  still desktop can predate the session.
- **Recovery.** `DXGI_ERROR_ACCESS_LOST` drops the duplication and
  re-creates it at once. If that fails (`E_ACCESSDENIED` on the secure
  desktop, `DXGI_ERROR_SESSION_DISCONNECTED`,
  `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`, `DXGI_ERROR_UNSUPPORTED` during a
  mode change), the session emits `SignalLost`, counts it in
  `signal_losses`, retries after 10 ms doubling to 250 ms, and emits
  `SignalRestored` when it succeeds. Any other acquisition failure
  re-creates the duplication after 10 ms. A removed or reset device emits
  `DeviceLost` once and ends the thread. An output missing for 2 s emits
  `SourceClosed` and ends it. The frame stream stays open until `stop`,
  as with WGC.
- **Frame rate.** Every new desktop image is delivered, as WGC does on
  builds without `MinUpdateInterval`; the constant-rate canvas
  downstream paces the output.
- **Testing.** The loop is generic over a small `Duplicator` trait;
  its recovery rules are unit-tested with a scripted duplication. The
  real paths are covered by two ignored live tests: one captures the
  primary display through the port and opens it again after stop, the
  other drops and re-creates the duplication in place, which is what
  `ACCESS_LOST` triggers.

## Options considered

### Fold duplication into `WindowsCapturePort`

- Pros: one port type.
- Cons: the WGC session is callback-driven and its files are being
  extended for window capture; mixing a pull loop into it couples two
  very different lifecycles. Rejected for now; `display_capture_port`
  gives callers the single entry point.

### Fall back from WGC to duplication per open

- Pros: also covers a WGC failure on a supported build.
- Cons: a WGC failure on a supported build is more often a bug or a lost
  device than a reason to switch APIs mid-session, and hiding it would
  hide the bug. Not done; can be added in `display_capture_port`'s
  caller if field reports show a need.

### Draw the cursor now

- Pros: `capture_cursor` would be honored.
- Cons: needs the pointer shape (`GetFramePointerShape`), three shape
  types (color, masked color, monochrome) and re-delivery of the last
  image on pointer-only updates. Left for a follow-up; the fallback
  ships without the cursor and says so.

## Measurements

Live test `crates/capture/tests/dxgi_dup_live.rs` (debug build) on
Windows 11 (10.0.26300), NVIDIA RTX 3090 Ti, primary display 3440×1440
at 100 Hz, three displays attached, 3 s of a mostly still desktop:

| Frames | Dropped | Timeouts | Readback mean | Readback max | Bytes per frame |
|---|---|---|---|---|---|
| 19 | 0 | 53 | 6.89 ms | 11.30 ms | 19 906 560 (stride 13 824) |

The readback cost matches WGC's (6.76 ms mean in debug, ADR-0008). The
in-place re-creation test dropped and re-created the duplication three
times and received a full desktop image after it.

## Consequences

- No new dependency: `windows` 0.101 with the features ADR-0008 already
  enabled.
- Not covered yet: the cursor, rotated displays (delivered in the
  output's unrotated orientation, with a warning), zero-copy GPU
  delivery, HDR formats, and a real `ACCESS_LOST` (no mode change or
  secure desktop was triggered during the tests; the recovery rules are
  covered by the scripted tests).
- An acquisition that keeps failing for another reason than a lost
  access or device re-creates the duplication every 10 ms, with a log
  line each time; the backoff does not carry across recoveries.
- The app still builds `WindowsCapturePort` directly; switching its
  composition root to `display_capture_port` is a separate change.

## References

- Microsoft: Desktop Duplication API; `IDXGIOutput1::DuplicateOutput`;
  `IDXGIOutputDuplication::AcquireNextFrame`, `ReleaseFrame`;
  `DXGI_OUTDUPL_FRAME_INFO`.
