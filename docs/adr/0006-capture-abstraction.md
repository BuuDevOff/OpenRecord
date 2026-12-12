# ADR-0006: Capture abstraction

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 2, 3, 4, 5, 6. Depends on
  [ADR-0002](0002-hexagonal-architecture.md),
  [ADR-0003](0003-cargo-workspace-layout.md) and
  [ADR-0005](0005-encoder-abstraction.md).
- **Supersedes / superseded by:** none

## Context

Open Record must capture video and audio from heterogeneous OS APIs
and deliver frames to the compositor and audio engine with predictable
latency and bounded memory. The relevant backends are:

- **Windows:** Windows Graphics Capture (WGC), DXGI output
  duplication, Media Foundation (cameras), WASAPI (audio loopback and
  microphones).
- **Linux:** PipeWire via `xdg-desktop-portal` (Wayland), X11 fallback,
  V4L2 (cameras), PipeWire / PulseAudio (audio).
- **macOS:** ScreenCaptureKit (displays and windows), AVFoundation
  (cameras), CoreAudio (audio).

The subsystem has five hard constraints:

1. Permissions are per-OS and per-session. Screen capture, microphone
   and camera each require consent flows that cannot be bypassed.
2. Sources disappear at runtime — a window closes, a camera is
   unplugged, a Wayland portal is revoked, an HDMI signal drops. The
   caller must distinguish between recoverable and unrecoverable
   losses.
3. Frames may live on the GPU (WGC-shared textures, DMA-BUF, Metal
   `IOSurface`). Zero-copy GPU paths are mandatory for 4K60 and above.
4. Producer and consumer run on different threads. Communication must
   be lock-free in the steady state and must not unbounded-buffer.
5. The capture subsystem is adjacent to the compositor, encoder and
   audio engine but must not depend on them.

Without a dedicated port the adapters would encode these constraints
differently per backend, and the compositor would have to learn five
device-loss recovery strategies.

## Decision

Introduce a capture port in `openrecord-application::ports::capture`
with two parallel trait families (video and audio), one bounded FIFO
per session and an explicit event stream for lifecycle signals.

### Shape

The trait boundary follows the shape established by ADR-0005:

- **Factories.** `VideoCapturePort` and `AudioCapturePort`, both async.
  Enumerate available sources, advertise capabilities, open sessions.
  Runs off the real-time path.
- **Sessions.** `VideoCaptureSession` and `AudioCaptureSession`, both
  sync and `Send + Debug`. `start` / `stop` are cheap; the producer
  thread lives inside the adapter.
- **Output channel.** One bounded `crossbeam_channel::Receiver` of
  `CapturedVideoFrame` / `CapturedAudioFrame` per session, returned
  from `open`. The compositor and audio engine own the receivers.
- **Event channel.** One bounded `crossbeam_channel::Receiver<
  CaptureEvent>` per session reports lifecycle transitions
  (`Started`, `SignalLost`, `SignalRestored`, `DeviceLost`,
  `SourceClosed`, `Stopped`). The orchestration layer reads this and
  decides whether to reopen a session.

### Frame ownership

Frames are already modelled by
`openrecord_media_core::VideoFrame { Cpu | Gpu }` from ADR-0005. The
capture port wraps them in a `CapturedVideoFrame`:

```rust
pub struct CapturedVideoFrame {
    pub frame: VideoFrame,
    pub source: CaptureSourceId,
    pub capture_pts: Timestamp,
    pub dropped_since_last: u32,
}
```

`dropped_since_last` reports how many frames the backend discarded
since the previous accepted frame (e.g. a WGC frame arrived while the
channel was full). The compositor uses it to drive the dropped-frame
UI and the telemetry counters.

### Bounded queue and backpressure

Each session owns a bounded `crossbeam_channel` with a capacity set by
the caller (default `3` for video, `8` for audio). When the channel is
full the producer **drops the new frame**, increments
`dropped_since_last` on the next accepted frame, and bumps the session
metrics. We deliberately drop newest rather than oldest because
dropping oldest would require the producer to hold the receiver,
which hurts the thread model and leaks consumer concerns upward.

Latency is kept in check at the consumer side: the compositor ticks on
its own clock and pulls the most recent frame, discarding any staler
frames still queued. The port provides this as
`VideoFrameReceiverExt::drain_to_latest()` on the frame receiver.

### Device loss and reconnect

`CaptureError::DeviceLost { recoverable }` carries one bit:

- `recoverable = true` — GPU reset, driver restart, transient
  WASAPI/CoreAudio glitch. The orchestration layer attempts a single
  transparent reopen of the same session before surfacing the error.
- `recoverable = false` — source removed (camera unplugged, window
  closed, monitor disconnected, Wayland portal revoked). The
  orchestration layer closes the session, re-enumerates and asks the
  user to pick a new source.

Separately, `CaptureEvent::SignalLost` covers capture-card HDMI drop:
the session stays open, frames stop arriving, and the UI can display
a "waiting for signal" placeholder. `CaptureEvent::SignalRestored`
fires when frames resume.

### Permission model

`CaptureError::PermissionDenied(PermissionKind)` is the single error
variant for consent failures. Kinds:

```rust
pub enum PermissionKind {
    ScreenCapture,
    Camera,
    Microphone,
    SystemAudio,
    ApplicationAudio,
}
```

A caller may probe a permission without opening a session through
`VideoCapturePort::permission_state(kind)` /
`AudioCapturePort::permission_state(kind)`, which returns one of
`Granted`, `Denied`, `NotDetermined`. Requesting the permission is an
OS-level flow and is not exposed as a bare `request` call: the OS
either prompts automatically on first `open`, or the application
guides the user through system Settings. The UI layer handles this
with help from the platform adapter.

### Source descriptors

Every source carries an opaque `CaptureSourceId` plus typed metadata:

```rust
pub struct VideoCaptureSourceDescriptor {
    pub id: CaptureSourceId,
    pub kind: VideoSourceKind,
    pub display_name: String,
    pub native_resolution: Option<(u32, u32)>,
    pub max_frame_rate: Option<FrameRate>,
    pub supports_hdr: bool,
    pub has_audio: bool,
}

pub enum VideoSourceKind {
    Display,
    Window,
    Game,
    Camera,
    CaptureCard,
    SyntheticTest,
}
```

Backends with special gating (game capture on Windows, protected
content on any platform) refuse at `open` time with a specific
`CaptureError::UnsupportedConfig` message.

### Audio capture

`AudioCapturePort` mirrors the video port:

```rust
pub struct AudioCaptureSourceDescriptor {
    pub id: CaptureSourceId,
    pub kind: AudioSourceKind,
    pub display_name: String,
    pub default_sample_rate: u32,
    pub max_channels: u8,
    pub supports_loopback: bool,
}

pub enum AudioSourceKind {
    Microphone,
    SystemLoopback,
    Application,     // Windows 10 2004+, macOS 14+
    LineIn,
}
```

Audio frames carry PCM samples in the session's negotiated format.
The audio engine (a later ADR under `TASK.md` §6) handles sample-rate
conversion, channel mapping and drift correction; the capture port
emits the native format of the device.

### Threading

- `VideoCaptureSession: Send`, **not** `Sync`.
- `AudioCaptureSession: Send`, **not** `Sync`.
- `VideoCapturePort: Send + Sync`, factory only.
- Each session owns one or two OS threads (producer, optional device
  callback). On drop the session joins its threads.

### Where things live

- `openrecord-application::ports::capture` — the two port factories,
  the two session traits, descriptor and error types.
- `openrecord-media-core` — nothing new; `VideoFrame`, `AudioFrame`,
  `Timestamp` are already there.
- `openrecord-capture` — the shipped backends. Today it only ships the
  `NullVideoCapturePort` and `NullAudioCapturePort` fixtures. Each
  fixture is split into a *session* (control side, returned by `open`
  as a trait object) and a *pump* (device side, returned only by the
  fixture-specific `open_with_pump`). Tests drive frames and lifecycle
  signals through the pump, so they are deterministic and need no
  timers, downcasts or `unsafe`. Platform back-ends on Windows, Linux
  and macOS stay as empty modules until their own implementation ADRs
  (WGC, PipeWire, ScreenCaptureKit).

## Options considered

### Option A — Callback model (session accepts a `Fn`)

- Pros: shortest API surface.
- Cons: couples the consumer to the capture thread; backpressure
  requires the callback to allocate; cannot be bound to multiple
  consumers (compositor + preview) without re-entrant locking.
  Rejected.

### Option B — Pull model (`session.next_frame`)

- Pros: consumer-driven, easy to reason about.
- Cons: at 4K60 we cannot afford an await per frame; the backend
  produces on its own clock and must push. Rejected.

### Option C — Push with bounded FIFO (chosen)

- Pros: matches how every OS capture API actually works; the
  cross-thread hop is one channel send; backpressure is explicit and
  bounded; multiple consumers can be served by a cheap fan-out task.
- Cons: the consumer must drive its own clock; we handle this with
  `drain_to_latest` on the receiver side.

### Option D — Drop oldest instead of newest on overflow

- Pros: keeps the queue freshest.
- Cons: producer would need the receiver to pop old frames. Complicates
  the thread model and leaks consumer concerns. Rejected; the
  compositor keeps latency low by draining aggressively.

## Consequences

- `openrecord-application` grows by one port module. It gains a
  dependency on `crossbeam-channel` (MIT, already permitted by
  `deny.toml`), which returns to `workspace.dependencies`.
- `openrecord-capture` imports `openrecord-application`,
  `openrecord-media-core` and `crossbeam-channel`. No platform crate
  is pulled in yet.
- The composition root (`apps/desktop`) does not wire a live capture
  session. A follow-up ADR will add the first platform back-end on
  Windows (WGC) and plug it into the compositor.
- The `openrecord_application::ports::capture::CapturePort` stub from
  the initial scaffolding is deprecated; the new
  `VideoCapturePort`/`AudioCapturePort` pair replaces it. No source
  references the old trait yet, so no migration is required beyond
  this ADR.

## Verification

Acceptance criteria for this ADR:

1. The new types compile in `cargo check --workspace`.
2. `cargo clippy --workspace --all-targets -- -D warnings` stays clean.
3. `cargo test --workspace` grows by at least five new tests: source
   enumeration, session open through the trait object, pumped frames
   with rational timestamps, bounded-queue backpressure (drop-newest
   with the drop count carried forward), and lifecycle / device-loss
   event delivery. Config validation at `open` (unknown source, frame
   rate above the source maximum, zero queue capacity, unsupported
   channel count) is covered as well.
4. No adapter crate imports another adapter crate.

## References

- Microsoft Windows Graphics Capture API documentation.
- Apple ScreenCaptureKit framework reference and WWDC session 10157.
- freedesktop `xdg-desktop-portal` ScreenCast portal specification.
- Linux V4L2 user-space API.
- Microsoft WASAPI loopback capture documentation.
- `crossbeam-channel` crate documentation.
