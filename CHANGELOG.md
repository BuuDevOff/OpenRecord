# Changelog

All notable changes to Open Record will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Unreleased changes are tracked under the `[Unreleased]` section and are moved
into a versioned release section when a version is tagged. Dates use ISO-8601
(`YYYY-MM-DD`).

## [Unreleased]

### Added

- GPU recording path on Windows (ADR-0017, ADR-0018), verified on an
  NVIDIA RTX 3090 Ti only:
  - `openrecord-gpu`, a new GpuInterop layer: one shared Direct3D 11
    device per pipeline, a context guard that holds a mutex and
    `ID3D11Multithread`, texture pools, readback, GPU timers.
  - Windows.Graphics.Capture can deliver frames as pooled Direct3D 11
    textures instead of copying them to the CPU.
  - A Direct3D 11 compositor (`D3d11Compositor`) that fits sources onto
    an NV12 canvas, and a layer scene model with a CPU reference
    compositor. GPU and CPU output match within the stated tolerance.
  - `openrecord-nvenc`: H.264 and HEVC through NVENC, loading
    `nvEncodeAPI64.dll` from System32 at run time (driver 570 or newer),
    reading the compositor's textures. The NVENC 13.0 structures are
    transcribed from the MIT crate `nvenc` 0.1.0 and checked against
    `nvidia-video-codec-sdk` 0.4.0. A live smoke test guards them with
    canary bytes.
  - Fragmented MP4 gains H.264 (`avc1`/`avcC`) and HEVC (`hvc1`/`hvcC`)
    tracks, with an edit list when B-frames delay presentation.
  - Live 1080p60 screen recordings: both NVENC codecs kept 60 fps with
    no dropped frame, under 10 ms encode latency at p95 and 1 to 4 % of
    one CPU core; rav1e at that size encodes under 4 fps
    (`docs/benchmarks.md`). The screen changed up to 42 times a second
    in the H.264 runs but under 3 times a second in every HEVC run, so
    HEVC under real motion is not measured yet. The desktop app does not use the GPU path
    yet.
  - Media Foundation decodes NVENC files with and without B-frames,
    every picture in place. Committed 10-frame H.264 and HEVC clips are
    for ffprobe on the Linux CI runner (first CI run pending).

- Native GPUI application shell with the black and violet Glass UI: Dark
  Glass and Light Glass themes with opaque fallbacks; live window
  opacity, background blur (None, Frosted, Mica) and glow settings;
  reusable components (glass panel, buttons, toggle, segmented control,
  keyboard-accessible slider, tab bar); Production, Settings, Display and
  Marketplace tabs. Production is a placeholder layout, not wired to the
  pipeline. Verified on Windows 11 only.
- Glass UI refresh: graphite near-black Dark Glass; a continuous
  Background blur slider (0 = crisp, above 0 the system blur plus a frost
  veil) with an Acrylic or Mica material; an Ambient light setting for
  two static coloured lights behind the glass and the specular rim and
  sheen on glass surfaces; redesigned sliders, switches, segmented
  controls, buttons and tab underline; glow defaults to a light 20 %.
  Nothing animates or tracks the pointer. Seen on Windows 11 in Dark
  Glass only.
- Production workspace: a preview-dominant layout with scenes and
  sources, a collapsible mixer, a channel list from your destinations
  with a go-live switch per channel and an "Add a channel" shortcut to
  Settings, on-demand Chat and Performance drawers (Ctrl+Shift+C and
  Ctrl+Shift+P, Cmd on macOS; Ctrl+Shift+M collapses the mixer; Esc
  closes), a transport bar whose disabled controls say what is missing,
  a virtual camera control driven by its port, and a compact
  CPU/GPU/RAM/VRAM readout sampled once a second only while the tab is
  shown. Nothing streams or records yet. Seen on Windows 11 only.
- Streaming platform catalog: 23 platforms plus a custom server, sourced
  from official pages, with brand marks from Simple Icons for 15 of them;
  a destination service with validation; destinations saved atomically
  to `destinations.json` in the per-user local config directory; stream
  keys stored in the operating system's credential store (Windows
  Credential Manager, macOS Keychain, Linux Secret Service). Not yet
  reachable from the Settings editor.
- Live performance figures (ADR-0015): process and system CPU and
  memory on Windows, Linux and macOS, and on Windows the GPU busy
  percentage and this process's dedicated video memory, shown in the
  Production readout and Performance panel. Verified on Windows; Linux
  and macOS run on CI only.
- Display settings (theme, opacity, blur, material, light, glow, opaque
  mode) are saved in `preferences.json` and restored at the next start;
  a corrupt file is set aside and a newer one is never overwritten.
- Settings tab with twelve category pages: add, edit, switch on or off
  and remove streaming destinations through a searchable platform picker
  and a validated form whose stream key field stays masked and never
  copies to the clipboard; an Accounts page listing sign-in platforms
  with Connect disabled until sign-in exists; other categories state
  what this build does. "Add a channel" in Production opens it on
  Destinations. Verified on Windows 11 only.
- Virtual camera preview (Windows 11, ADR-0016): Open Record can appear
  as a webcam through a Media Foundation session camera fed by a camera
  source DLL over a secured shared-memory ring, with install, uninstall
  and status scripts in `tools/virtual-camera`. It needs a one-time
  administrator install and has not yet run under the Windows camera
  service; nothing feeds it until the scene compositor is wired. A Linux
  v4l2loopback writer is included but untested.
- Initial repository scaffolding: `README.md`, `TASK.md`, draft `LICENSE`,
  `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `NOTICE`,
  `AUTHORS`, `.gitignore` and project assets.
- Cargo workspace layout with crate skeletons under `apps/` and `crates/`.
- Initial Architecture Decision Records (ADR) index and ADRs 0001–0013.
- Recording use case (ADR-0011): `Recording::start` / `stop` wires
  capture, frame conversion, encoding and muxing into a file on dedicated
  canvas, encode and mux threads, driven by the domain recording
  lifecycle.
- Constant-rate recording canvas (ADR-0012): captured frames are paced
  onto a grid at the canvas frame rate and, while the source is idle, the
  last frame is repeated, so on-change sources still reach the file in
  complete fragments. Recordings are constant frame rate.
- Fragmented MP4 scanner (ADR-0012): `scan_fragmented_mp4` finds the
  readable prefix of a cut recording, with its fragments, samples and
  duration.
- Durable checkpoints and recovery journal (ADR-0013): a sync policy for
  recordings, and a checksummed journal next to each recording that
  records how much of it is on stable storage and whether it was stopped
  cleanly.
- CPU frame converter (ADR-0011): BGRA/RGBA to I420/NV12 with aspect-fit
  area-average scaling, BT.709 and BT.601 limited range. The
  `FrameConverter` port replaces the unused `CompositorPort` stub.
- Fragmented MP4 muxer for AV1 (ADR-0010), written in-house; the Linux CI
  runner decodes its output with ffprobe.
- Software AV1 encoder backed by rav1e (ADR-0009), the cross-platform
  fallback; encoders expose their codec configuration record.
- Windows display capture through Windows.Graphics.Capture (ADR-0008):
  display enumeration, CPU readback with measured cost, media-clock
  timestamps, resize and source-loss events. Verified live on three
  displays.
- Recording and streaming-destination lifecycle state machines in the
  domain, with bounded exponential reconnection backoff.
- Third-party CI actions pinned to reviewed commit SHAs.
- ADR-0007: media clock (`MediaClock`, system and manual clocks, exact
  timestamp rescaling, frame-rate helpers), cancellation tokens, the
  encode loop (no packet dropping, busy retry, graceful and abort
  exits), a headless capture-to-encoder harness and
  `docs/architecture/threading.md`.
- ADR-0006 defines the capture port: async `VideoCapturePort` /
  `AudioCapturePort` factories, sync capture sessions, bounded frame and
  event queues with a drop-newest overflow policy, a `CaptureEvent`
  lifecycle stream, recoverable vs. unrecoverable device loss and OS
  permission probing. `NullVideoCapturePort` and `NullAudioCapturePort`
  fixtures ship with a session/pump split for deterministic tests.
- `ChannelLayout::from_channel_count` in `crates/media-core`.
- `cargo run -p xtask -- check-architecture` enforces the crate layering
  of ADR-0002 and ADR-0004 (no adapter-to-adapter dependencies, GPUI only
  in the UI crate, third-party allow-lists for the inner layers) and runs
  in CI.
- ADR-0005 defines the encoder port: sync `VideoEncoder`/`AudioEncoder`
  traits on the hot path, async `EncodingPort` factory, capability
  matrix with discriminated-union rate-control modes, GOP and latency
  configuration, `EncodedPacket` with `bytes::Bytes` payload, and a
  typed `EncoderError`. The `NullBackendRegistry` fixture backend ships
  so the composition root can exercise the port before real backends
  land.
- `crates/media-core` gains `FrameRate`, `ChannelLayout`, color-space
  value objects (`ColorPrimaries`, `TransferFunction`,
  `MatrixCoefficients`, `ColorRange`, `ColorSpace` with presets),
  `GpuTextureHandle`, `VideoFrame`, `AudioFrame`.
- ADR-0004 pins `gpui = "0.3.0"` and `gpui_platform = "0.3.0"` from
  crates.io, with per-target feature selection, and opens a minimal
  native window (Windows verified, RTX 3090 Ti, D3D 11.1).
- Progress tracking file `docs/progress.md` and benchmarks scaffold
  `docs/benchmarks.md`.
- GitHub pull request and issue templates under `.github/`.

### Changed

- `FrameConverter` and `VideoEncoder` declare the frame storage they
  produce and accept, and `Recording::start` refuses a plan whose
  converter and encoder disagree.
- rav1e in `ZeroLatency` mode uses a one-frame lookahead: 4 frames of
  encoder delay instead of 13.
- Muxing port: sinks must support `sync_data`, writers report checkpoints;
  `Recording::start` takes a `RecordingOutput` (sink and optional
  journal).
- Draft license 0.2: commercial use of Open Record and of the content it
  produces is permitted; selling the software and using its code,
  components or core functionality to build a competing product are
  prohibited (`LICENSE` §3.5, §3.6, definition 1.7). Still a draft
  pending legal review.
- `rust-toolchain.toml` pinned to `1.100.1` to satisfy GPUI 0.3.0's use
  of `trim_prefix_suffix` (unstable in Rust 1.99).
- Workspace minimum Rust bumped to `1.100`.
- `apps/desktop` now depends on every adapter crate so the released
  dependency graph is audited in one place.
- Removed unused workspace dependencies (`anyhow`, `bytes`,
  `parking_lot`, `crossbeam-channel`, `tokio`) until an ADR brings them
  back for real use.

### Changed

- N/A.

### Deprecated

- N/A.

### Removed

- N/A.

### Fixed

- CI: Windows `cargo fmt` (CRLF checkouts, fixed with `.gitattributes`),
  Ubuntu build (GPUI's Linux system libraries now installed) and
  cargo-deny (private crates and workspace path dependencies). CI is
  green on Windows, Linux and macOS.

### Security

- Added a security policy (`SECURITY.md`) and clarified that Open Record is
  pre-alpha scaffolding with no shipping binaries.
