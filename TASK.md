# Open Record — Master Development Checklist

> Capture without compromise.

Repository: https://github.com/BuuDevOff/OpenRecord

Status: planned. All unchecked items are requirements, not implemented features. Targets are provisional until measured. Native Rust + GPUI; no web-based application shell. Windows, Linux and macOS are first-class targets, with documented platform-specific limitations.

## 0. Execution contract
_The first item is a one-time action. The others are standing rules that apply to every task, so they stay open; compliance is recorded per task in `docs/progress.md`._

- [x] Read this entire file, inspect the repository and record current state before changing code.
- [ ] Maintain dependency-ordered milestones; assign stable task IDs when splitting tasks.
- [ ] For each task: design, implement, test, document, review diff, update checklist, commit and push.
- [ ] Mark a task complete only with working implementation and evidence; record commit, tests, platform and known limitations in `docs/progress.md`.
- [ ] Never fabricate tests, benchmark results, platform validation or completed work. Record blockers and continue independent tasks.
- [ ] Keep all code, comments, identifiers, commits and technical documentation in English.
- [ ] Use idiomatic Rust object-oriented principles: encapsulation, composition, traits, polymorphism and explicit interfaces; avoid inheritance emulation and unnecessary abstractions.
- [ ] Enforce hexagonal architecture, dependency inversion, SOLID where applicable, reusable modules, no duplicated business logic.
  - [x] 0.8a Crate dependency boundaries checked in CI by `cargo run -p xtask -- check-architecture` (ADR-0002, ADR-0004).
- [ ] Keep secrets, recordings, local configuration and build outputs out of Git.

## 1. Repository and governance
- [x] Inspect existing Git history and remote; never overwrite existing work or force push.
- [x] Initialize repository if empty, create professional README.md with development status, goals, screenshots only if labeled mockups, installation roadmap and contribution instructions.
- [x] Configure origin https://github.com/BuuDevOff/OpenRecord.git and main branch; push initial documentation once authentication is available.
- [x] Add TASK.MD, CONTRIBUTING.md, SECURITY.md, CODE_OF_CONDUCT.md, CHANGELOG.md, NOTICE, AUTHORS and `.gitignore`.
- [x] Draft custom Source Available license for owner approval: attribution, copyright notice preservation, permitted use/modification/redistribution, prohibition on selling software or modified copies, clarify commercial use of recordings and donations separately. Do not label it OSI open source.
  - [x] 1.5b Owner decision on commercial use (2026-12-12): commercial use of the software and its output is permitted; selling the software and building a competing product from its code, components or core functionality are prohibited (`LICENSE` 0.2-DRAFT §3.3, §3.5, §3.6).
  - [ ] 1.5a Owner and legal approval of the final license. Still open in `LICENSE`: §8.1 governing law, legal review of §3.6, CLA/DCO, time-delayed open-source clause, trademark policy.
- [ ] Identify actual copyright holder; do not claim ownership of third-party code; evaluate CLA and dependency license compatibility before adopting restrictive terms.
- [ ] Configure Conventional Commits (`feat(audio): add stereo routing`), scoped atomic commits, PR templates, issue templates, branch protections and required checks where permissions permit.
  - [x] 1.7a Conventional Commits with scoped, atomic commits; pull request and issue templates under `.github/`.
  - [ ] 1.7b Branch protection on `main` with the `ci` and `cargo-deny` checks required.
- [ ] Use short-lived feature branches and PRs; push each completed task or coherent subtask; merge only after checks pass. Never bypass protections.
- [ ] Establish SemVer, release tags, signed releases where possible, SBOM and third-party notices.

## 2. Research and architecture
- [ ] Write ADRs for GPUI, graphics backend, media pipeline, encoder integration, audio backend, storage and plugin ABI.
  - [x] 2.1a GPUI: ADR-0001 (framework choice), ADR-0004 (version pin and first window).
  - [ ] 2.1b Graphics backend.
    - [x] 2.1b.1 ADR-0060 proposed: one native media device per pipeline (Direct3D 11 on Windows, Vulkan with DMA-BUF import on Linux, Metal with IOSurface on macOS), adapter choice, device loss, preview hand-off and shader build. Not implemented beyond the existing Direct3D 11 code.
    - [ ] 2.1b.2 ADR-0060 accepted by the owner.
  - [x] 2.1c Media pipeline port boundaries: encoder (ADR-0005) and capture (ADR-0006).
  - [ ] 2.1d Media pipeline end to end: media clock, compositor, fan-out to muxers and outputs.
    - [x] 2.1d.1 Media clock, encode loop and threading model (ADR-0007).
    - [ ] 2.1d.2 Compositor and output fan-out to muxers and destinations.
      - [x] 2.1d.2a One-source recording pipeline: CPU frame converter, encode thread, mux thread (ADR-0011).
      - [ ] 2.1d.2b GPU scene compositor and fan-out to several muxers and destinations.
        - [x] 2.1d.2b.1 ADR-0061 proposed: a capture hub shared by every canvas, one thread per canvas, one encoder session per distinct profile, inline non-blocking packet fan-out to muxers, the replay ring and destination lanes. Not implemented; the frozen-port changes it needs are proposals for the owner.
        - [ ] 2.1d.2b.2 ADR-0061 accepted by the owner.
  - [ ] 2.1e Encoder integration (concrete hardware and software backends).
    - [x] 2.1e.1 Software AV1 backend with rav1e (ADR-0009).
    - [ ] 2.1e.2 Hardware backends (Media Foundation, NVENC, AMF, Quick Sync, VA-API, VideoToolbox).
      - [x] 2.1e.2a NVENC H.264 and HEVC on Windows, reading the compositor's Direct3D 11 textures (ADR-0018). Live smoke gate with canary bytes, Media Foundation decode of 1080p clips with and without B-frames, 1080p60 screen recordings at 60 fps with 0 drops (`docs/benchmarks.md`; the HEVC runs saw a near-static screen, so HEVC under motion is unmeasured). RTX 3090 Ti only.
      - [ ] 2.1e.2b Media Foundation, AMF, Quick Sync, VA-API and VideoToolbox backends.
        - [x] 2.1e.2b.1 Selection order per platform and GPU vendor, capability probing from the driver, run-time loading with no SDK download, SDK levels and redistribution posture of these backends, with Quick Sync through Media Foundation and Intel VPL deferred (ADR-0062, proposed). No backend implemented; none tried on AMD or Intel hardware.
        - [ ] 2.1e.2b.2 ADR-0062 accepted by the owner.
  - [x] 2.1f Audio backend: WASAPI shared-mode devices, the real-time engine and its threads (ADR-0019), A/V sync (ADR-0020), the routing graph (ADR-0021), audio encoding and multitrack output (ADR-0022).
  - [ ] 2.1g Storage.
    - [x] 2.1g.1 ADR-0063 proposed: shared file conventions and one migration framework, directory roles per platform, backup, reset, import and export, the recording library index, free space thresholds and the emergency reserve, crash logs.
    - [ ] 2.1g.2 ADR-0063 accepted by the owner.
  - [ ] 2.1h Plugin ABI.
    - [x] 2.1h.1 ADR-0064 proposed: component plugins under wasmtime and out-of-process media plugins, the manifest and capabilities, signatures and the trust store, install and rollback, crash containment.
    - [ ] 2.1h.2 ADR-0064 accepted by the owner.
- [x] Audit upstream repositories and pin reviewed versions: https://github.com/zed-industries/zed (GPUI), https://github.com/obsproject/obs-studio (behavior reference; GPL constraints), https://github.com/FFmpeg/FFmpeg (license varies by build), https://github.com/gfx-rs/wgpu, https://github.com/RustAudio/cpal, https://github.com/cisco/openh264 (review licensing and binary distribution), https://github.com/xiph/rav1e, https://github.com/bytecodealliance/wasmtime, https://github.com/getsentry/sentry-rust (optional opt-in diagnostics).
  - [x] 2.2a GPUI: `gpui` and `gpui_platform` 0.3.0 from crates.io, Apache-2.0, now developed in https://github.com/zed-industries/gpui (ADR-0004).
  - [x] 2.2b OBS Studio 33.0.3, FFmpeg n9.1, wgpu v31.0.1, CPAL v0.18.2, openh264 v2.7.0, wasmtime v51.0.1 and sentry-rust 0.49.6: release tag, commit and licence read at the tag, security channel, cadence and MSRV, role and re-audit trigger (`docs/research/upstream-audit.md`). Sentry adoption and openh264 distribution are open for the owner.
  - [x] 2.2c rav1e 0.8.1 from crates.io, BSD-2-Clause, default features off; cargo-deny findings resolved (ADR-0009).
- [ ] Prefer official platform SDKs and upstream docs: Windows Graphics Capture/DXGI/WASAPI, Apple ScreenCaptureKit/Metal/VideoToolbox/CoreAudio, PipeWire/Wayland portals/VA-API, NVIDIA Video Codec SDK, AMD AMF, Intel oneVPL.
  - [x] 2.3a Official platform SDK and documentation index: entry point, date read, version shown and status in Open Record for each API (`docs/research/platform-sdk-references.md`).
  - [ ] 2.3b Standing rule: each platform adapter uses the official SDK of the index, and the index gains a row when an ADR adds an API.
- [ ] Build dependency/license matrix including transitive dependencies, codec patents, redistribution terms and GPL incompatibilities; reject incompatible dependencies or revise license with owner approval. Do not copy OBS code into incompatible licensing.
  - [x] 2.4a Dependency and licence matrix of `Cargo.lock`, transitive dependencies included, for the six release targets (`docs/licensing/dependency-license-matrix.md`, `docs/licensing/dependencies.csv`): no GPL, LGPL or AGPL crate ships; proposed `deny.toml` changes listed for the owner.
  - [x] 2.4b Codec patents, redistribution terms and GPL incompatibilities, as analysis for the owner, not legal advice (`docs/licensing/codec-patents-and-redistribution.md`).
  - [ ] 2.4c Owner decisions listed in both documents: the `deny.toml` proposals, the H.264, HEVC and AAC patent posture, openh264, the AOMedia notice, and any dependency to reject or licence change.
- [x] Establish Cargo workspace: `apps/desktop`, `crates/domain`, `crates/application`, `crates/media-core`, `crates/capture`, `crates/compositor`, `crates/audio`, `crates/encoding`, `crates/muxing`, `crates/streaming`, `crates/recovery`, `crates/storage`, `crates/plugins`, `crates/platform`, `crates/ui`, `crates/telemetry`, `tests`, `benches`, `docs` (adjust via ADR).
  - Note: per ADR-0003, `benches/` is created together with the first Criterion suite.
- [ ] Define domain entities, use cases, inbound/outbound ports, adapters and composition root; keep domain independent of GPUI and platform APIs.
  - [x] 2.6a Domain entities (identifiers, canvas, scene, source, audio track, recording session, destination), independent of GPUI and platform APIs; composition root in `apps/desktop`.
  - [x] 2.6b Outbound ports for capture (ADR-0006) and encoding (ADR-0005), each with a Null adapter.
  - [ ] 2.6c Use cases and the remaining ports.
    - [x] 2.6c.1 Recording use case (one source into one file) with the frame converter and muxing ports (ADR-0010, ADR-0011).
    - [ ] 2.6c.2 Scene and streaming use cases; audio, streaming, recovery, storage, platform and plugin ports.
      - [x] 2.6c.2a The `VolumeSpaceProbe` port and the `DiskSpaceGuard` use case (ADR-0063); the notifications, keep-awake, global hotkeys and system permissions ports and the `StayAwake` use case (ADR-0065); the plugin domain types, `PluginHostPort` and the `PluginCatalog` use case (ADR-0064); each port with an in-memory stand-in, 58 unit tests in all. None of these ports has an adapter yet (2.6d).
      - [ ] 2.6c.2b The storage ports of ADR-0063 not written yet: `EmergencyReserve`, `SettingsArchive` and `RecordingLibrary`, planned with 8.4, 3.4 and 8.7.
  - [ ] 2.6d Adapters for the storage, platform and plugin ports of ADR-0063 to ADR-0065, and their wiring in the composition root.
- [x] Define typed errors, cancellation, lifecycle state machines, resource ownership, bounded queues, backpressure and structured tracing.
  - [x] 2.7a Typed errors (`DomainError`, `ApplicationError`, `EncoderError`, `CaptureError`), bounded queues with an explicit backpressure policy (ADR-0006), structured tracing with `tracing`.
  - [x] 2.7b Cancellation, lifecycle state machines and resource-ownership rules.
    - [x] 2.7b.1 Cancellation tokens that wake blocked threads (ADR-0007).
    - [x] 2.7b.2 Lifecycle state machines: recording (with pause-aware duration) and streaming destination (with bounded exponential backoff) in the domain; capture session lifecycle per ADR-0006.
    - [x] 2.7b.3 Resource-ownership rules (`docs/architecture/threading.md`).
- [x] Define media clock, timestamps, frame ownership, pixel/audio formats, GPU handles and capability negotiation.
  - [x] 2.8a Timestamps, frame ownership (`VideoFrame`, `AudioFrame`), pixel and sample formats, color spaces and opaque GPU texture handles in `media-core`.
  - [x] 2.8b Capability negotiation: encoder backend matrix (ADR-0005), capture open-time validation (ADR-0006).
  - [x] 2.8c Media clock with exact timestamp rescaling (ADR-0007).
- [x] Build headless integration harness and mock adapters; document threading and real-time constraints.
  - [x] 2.9a Mock adapters: Null encoder and Null video/audio capture fixtures.
  - [x] 2.9b Headless integration harness wiring the fixtures end to end (`tests/tests/pipeline.rs`).
  - [x] 2.9c Threading and real-time constraints document (`docs/architecture/threading.md`).

## 3. Native platform foundation
- [ ] Build GPUI application shell on Windows, Linux (Wayland/X11 where supported), macOS (Apple Silicon and Intel where supported).
  - [x] 3.1a Windows: the GPUI window opens (Windows 11 Pro 10.0.26300, RTX 3090 Ti, Direct3D 11.1), ADR-0004.
  - [ ] 3.1b Linux: builds and passes clippy and tests on `ubuntu-latest` CI; no window opened yet on Wayland or X11.
  - [ ] 3.1c macOS: builds and passes clippy and tests on `macos-latest` CI; no window opened yet on Apple Silicon or Intel.
- [ ] Implement capability detection and graceful fallback for unsupported GPU, OS version, capture or transparency features.
- [ ] Implement native file dialogs, clipboard, notifications, shortcuts, DPI scaling, multi-monitor, accessibility and window lifecycle.
- [ ] Implement versioned settings, atomic writes, migrations, backup and reset; use OS credential stores for secrets.
  - [x] 3.4a Versioned (v1), atomically written destination list in the per-user local config directory, with corrupt-file set-aside, newer-version refusal and one open per path (ADR-0014). Unit-tested on Windows locally; the 31 storage tests also pass on Ubuntu and macOS in CI (run 48997684050 on `0d5c77a`).
  - [x] 3.4b Versioned (v1), atomically written preferences file (`preferences.json`, the appearance settings, now under Settings > Appearance) with the same corrupt-file set-aside and newer-version refusal; read before the window opens, saved on a background thread 400 ms after the last change, and when the window closes (or the app quits) with a save pending; in memory while a debug UI variable is set. Unit-tested (the store tests on Ubuntu, macOS and Windows in CI); in the running app on Windows: loading, a corrupt file, a newer file, the delayed save, the save on a close 61 ms after the change, and the restore at the next start.
- [ ] Implement localization infrastructure (English/French initially), keyboard navigation, screen-reader support where backend permits, reduced motion and high contrast.

## 4. Capture and GPU pipeline
- [ ] Windows: monitor/window capture via WGC/DXGI; game capture adapter with explicit permissions and compatibility testing.
  - [x] 4.1a Display capture via WGC, verified live on Windows 11 with three displays (ADR-0008).
  - [ ] 4.1b Window capture via WGC.
  - [ ] 4.1c Game capture adapter with explicit permissions and compatibility testing.
  - [ ] 4.1d DXGI Desktop Duplication fallback.
- [ ] Linux: PipeWire + xdg-desktop-portal for Wayland; X11 capture fallback; document compositor restrictions.
- [ ] macOS: ScreenCaptureKit, permission handling and supported audio capture; document OS minimum versions.
- [ ] Implement camera/capture card enumeration, format negotiation, hotplug and reconnect (Media Foundation, V4L2, AVFoundation or reviewed alternatives).
- [ ] Implement cursor capture, region cropping, multi-monitor capture, resize and source loss handling.
  - [x] 4.5a Windows: cursor capture toggle and multi-monitor enumeration with physical resolution and refresh rate (ADR-0008).
  - [ ] 4.5b Windows: resize and source-loss handling are implemented but not yet exercised by a live test.
  - [ ] 4.5c Region cropping; Linux and macOS equivalents.
- [ ] Implement shared GPU textures and native interop (D3D, DMA-BUF, IOSurface/Metal as applicable); measure copies and use bounded CPU fallback.
  - [x] 4.6a Windows bounded CPU fallback with measured copy cost: 5.5 ms mean per 3440×1440 frame in release (ADR-0008).
  - [ ] 4.6b Zero-copy GPU texture interop (D3D11 shared textures, DMA-BUF, IOSurface/Metal).
    - [x] 4.6b.1 Windows: one shared Direct3D 11 device with a context guard, texture pools, GPU capture delivery, the Direct3D 11 compositor and NVENC reading the same textures; no frame is copied to the CPU (ADR-0017, ADR-0018). 1080p60 recordings measured (`docs/benchmarks.md`).
    - [ ] 4.6b.2 Linux DMA-BUF and macOS IOSurface/Metal.
- [ ] Implement GPU compositor: transforms, crop, scale, rotation, opacity, blend, masks, chroma key, color correction and filtering.
  - [x] 4.7a Program preview drawn on Direct3D 11 at the preview's size (ADR-0030): the recording's layer shaders, BGRA rows read back through a ring of three staging textures, CPU sources uploaded once while unchanged, GPU sources of the device drawn in place, the CPU renderer as fallback. Verified on Windows 11 with an RTX 3090 Ti and WARP: parity with the CPU reference within the ADR-0017 tolerance and with the CPU preview renderer within a stated tolerance, at even and odd sizes; the preview service drew a live display through it at 30 frames a second up to 2560×1440; release and debug timings in `docs/benchmarks.md`. In the app (own instance, scratch configuration, nothing clicked) the log shows the preview drawn on the GPU; at the default 613×344 preview it is about as fast as the CPU renderer, since the preview's capture still reads every frame back (the service takes CPU frames only) and the renderer uploads it. Linux and macOS keep the CPU renderer and were not compiled here. Merged into `main` on 2026-12-14 (`af7e136`): `d3d11_preview_parity` 7 passed there on the RTX 3090 Ti and WARP, with a scene partly off every canvas edge added (`c46933b`).
- [ ] Implement SDR/HDR negotiation, color spaces, transfer functions, tone mapping and pixel format conversion (NV12/P010 etc.).
  - [x] 4.8a CPU BGRA/RGBA to I420/NV12 conversion, BT.709/BT.601 limited range, aspect-fit area-average scaling (ADR-0011).
  - [ ] 4.8b HDR (P010, PQ/HLG), tone mapping, full range and GPU conversion.
- [ ] Implement frame pacing, dropped-frame accounting, GPU device loss recovery and preview throttling.
- [ ] Verify protected content is handled according to platform restrictions; do not bypass DRM or capture permissions.

## 5. Scenes, sources and multi-canvas
- [ ] Implement scene collections, nested scenes, groups, ordering, visibility, lock, duplicate, rename, undo/redo and import/export.
  - [x] 5.1a Scene collection model (one collection per file), nested scenes with cycle and depth checks, inline groups, ordering, visibility, lock, duplicate, rename, bounded undo/redo with exact inverses, `scenes.json` persistence (versioned, atomic, corrupt file set aside, newer file refused) and import/export as one undoable merge (ADR-0026). Evidence: 300 seeded random edit sequences undo and redo exactly; storage tests compare refused files byte for byte. Nothing is drawn yet, and there is no collection switching.
- [ ] Implement sources: display, window, game, camera, capture card, image, slideshow, video, audio file, text, color, browser/widget, chat, alerts, media playlist, network source and plugin source.
  - [ ] 5.2a Source kinds as data for display, window, video device, image, color and text (ADR-0026). Display, image and color have a picker and are drawn (5.2b); window, video device and text have no picker, capture or rendering yet.
  - [x] 5.2b Display, image and color sources drawn in the PC preview (ADR-0028): display picker and cursor switch, image file dialog (PNG, JPEG, BMP, GIF and WebP accepted, size limits checked before decoding; only BMP and PNG tried), six colors, Fit to canvas; the preview stops while its stage is hidden. Verified on Windows 11 with input posted to the app's own window; Linux and macOS not run, and display capture is not wired there.
- [ ] Browser source must be isolated optional media component, not a web UI shell; sandbox it, restrict permissions and provide disable switch.
- [ ] Implement source inspector, filters, snapping, guides, safe areas, transform handles, context menus and keyboard shortcuts.
  - [x] 5.4a Context menus and per-OS shortcuts of the scenes and sources rail (right click, Shift+F10 or the Menu key, F2 or Return, Delete, Duplicate, Alt+Up/Down, Ctrl+Z and Ctrl+Y). Windows 11 only; the modifier shortcuts are unit-tested, not pressed in the app.
  - [x] 5.4b Arranging items on the PC canvas (ADR-0029): click to select in sync with the Sources list, drag to move, eight resize handles (corners keep the aspect ratio, Shift frees it), Alt-drag on an edge to crop, snapping with guides to the canvas and to other unrotated items, arrow keys nudge by 1 px (10 with Shift), Escape cancels a drag, one undo entry per drag or held key, and a Transform section in the item menu (Fit, Stretch, Center, Reset). Windows 11 only; Shift, Alt and Ctrl are unit-tested, not pressed in the app. No rotation handles, numeric editor, multi-item move or Mobile canvas yet.
- [ ] Implement independent PC-only, mobile-only, dual-canvas and custom canvas modes; 16:9, 9:16, 1:1, 4:5, ultrawide and custom resolutions.
- [ ] Share capture resources across canvases; allow independent layout, crop, overlay, resolution, FPS, color and output routing.
- [ ] Implement per-canvas preview enable/disable, fullscreen projector, preview/program studio mode and transitions (cut, fade, wipe, stinger).
- [ ] Test simultaneous canvases and single-canvas mode without unnecessary rendering or encoding of inactive outputs.

## 6. Professional audio engine
- [ ] Advanced audio track mapping (owner specification, 2026-12-12).
  - [ ] 6.1a Native GPUI routing matrix: audio sources as rows, output tracks as columns.
  - [x] 6.1b Six independent audio tracks by default; track count configurable within container and encoder limits. Six stereo tracks by default in the routing model; the count is limited by validation and the container limits of ADR-0022.
  - [x] 6.1c One source assignable to several tracks at once (many-to-many connections, ADR-0021).
  - [x] 6.1d Track names, order, colours and metadata; names, language and the default flag are written to the MP4 track boxes (ADR-0021, ADR-0022).
  - [x] 6.1e Configurable Master Mix and default playback track (the default track is flagged enabled in the MP4, ADR-0022).
  - [ ] 6.1f Mono, stereo and multichannel configuration per track.
  - [ ] 6.1g Gain, mute, effects and routing per output bus. Effect chains run on any bus (6.7b).
  - [x] 6.1h Pre-fader and post-fader routing (ADR-0021); graph swaps between them are tested without a glitch.
  - [ ] 6.1i Separate monitoring, recording, live streaming and VOD routing.
  - [ ] 6.1j An independent mix per streaming destination.
  - [ ] 6.1k Multitrack audio in one MP4, fragmented MP4, MKV, MOV or WebM file, within codec compatibility.
  - [x] 6.1l Encoder settings per audio track: codec, bitrate and channels from the routing, validated before a recording starts (ADR-0022).
  - [ ] 6.1m Encoded audio packets shared between compatible outputs.
  - [x] 6.1n Sample-accurate synchronization across all audio tracks: every track is cut to the video's first and last frame to the sample (ADR-0022); in the six-track pipeline test, clicks line up within 1.6 samples.
  - [x] 6.1o Routing presets with import and export (ADR-0021).
  - [x] 6.1p Routing persisted with stable source and track identifiers in `audio-routing.json` (versioned, atomic, corrupt file set aside, newer file refused; ADR-0021).
  - [ ] 6.1q Track isolation, solo monitoring and real-time stereo meters.
  - [x] 6.1r Every audio track covered by Smart Recovery (ADR-0074, proposed). Evidence: `crates/recovery/tests/multitrack.rs` writes recordings with AAC tracks through the multitrack writer, journaled checkpoint by checkpoint: finished and cancelled ones with 6 audio tracks and one with 32 scan whole with every packet of every track; one with 6 tracks cut at 1199 offsets keeps every track of each complete fragment; a cut one is repaired to a byte-exact copy with every track that validates, and a copy that lost a track does not. The scan counted every audio track one encoder priming too long until `e22eac0` (durations now from the edit list).
  - [x] 6.1s Six-track MP4 recording checked with ffprobe, each track decoded on its own: the committed six-track fixture (AV1 plus six AAC tracks of synthetic tones, regenerated byte for byte by this code) is read by ffprobe with every frame counted per stream and decoded by ffmpeg on the Linux CI runner (GitHub Actions run 49068722273).
  - [ ] 6.1t Compatibility checked with DaVinci Resolve, Adobe Premiere Pro, VLC and other supported applications.
  - [ ] 6.1u Tests for routing changes, device disconnection, clipping, drift and crash recovery.
  - [ ] 6.1v Benchmarks of CPU, memory, encoding overhead and latency with 1, 2, 6, 8 and 16 tracks.
  - [x] 6.1w Architecture, container limits, supported codecs and benchmark results documented (ADR-0019 to ADR-0022, `docs/benchmarks.md`).
  - [ ] 6.1x Real-time routing graph engine: input, processing, routing and output nodes executed without allocation or locks on the audio thread; a graph is validated (port compatibility, channel layouts, feedback loops) before it replaces the running one, so an invalid graph never reaches the engine (`docs/specs/advanced-audio-routing-engine.md` sections 1 to 4).
  - [ ] 6.1y Native GPUI node editor: patchbay with Bézier links, per-connection gain and mute, activity indicators, and a graph workspace with zoom, pan, snapping, selection, clipboard, undo and redo, layout, groups, search, minimap and persistent positions, rendered with culling and selective redraws (same document, sections 3 to 5).
  - [ ] 6.1z Simple and Advanced modes over the same routing model (same document, section 6; the rest of the specification is pending from the owner).
- [ ] Enumerate and capture microphones, system audio, application audio and external devices via WASAPI, PipeWire/PulseAudio and CoreAudio as supported.
  - [x] 6.2a WASAPI endpoint enumeration with stable ids, default-device following and shared-mode loopback of render endpoints on Windows (ADR-0019).
  - [ ] 6.2b Microphone capture: the code path exists but no microphone has been opened.
  - [ ] 6.2c Per-application audio; PipeWire/PulseAudio and CoreAudio backends.
- [x] Implement real-time audio thread with no blocking I/O, allocation or locks on callback path; use bounded buffers.
  - [x] 6.3a Mixer and device threads with no allocation, lock, blocking call or logging on the real-time path; bounded SPSC rings; MMCSS "Pro Audio" (ADR-0019). Evidence: `no_alloc` counts 0 allocations over 10,000 blocks with 1,000 routing changes and 752 graph swaps.
- [ ] Implement sample-rate conversion, mono/stereo/multichannel layouts, channel mapping, clock drift correction and A/V sync.
  - [x] 6.4a Sample-rate conversion to 48 kHz, mono/stereo/5.1 layouts and channel maps, drift estimation and correction through the resampling ratio, alignment with the video timeline (ADR-0019, ADR-0020). Evidence: simulated clocks at ±100 and ±1000 ppm and stalls (`drift_sim`). No A/V offset measured against ground truth on hardware.
- [ ] Implement mixer strips with gain, fader, mute, solo, pan, stereo meters, peak hold, clipping indicator and monitoring.
  - [x] 6.5a Mixer strips in the Production mixer (ADR-0074, proposed): one per input, bus and track of the routing, with a fader in decibels, mute, solo on the Monitor bus, a pan on stereo strips, a stereo meter with peak hold and a clipping indicator that stays lit until pressed; every control from the keyboard; a drag or a held key is one undo step. The app's engine runs the routing the mixer edits and feeds its meters. Evidence: headless GPUI tests (`crates/ui/src/views/production/mixer/tests.rs`, 1440 x 900) drive every control, a fake meter source through the hold and the latch, solo against the plan and the pan into the engine's plan; `ui_mixer_meters` measures the same allocations on each render over 120 ticks of moving meters; `graph_swap` matches pans moved while the engine runs to the offline reference render block by block. Not looked at on screen, not tried on real devices; no input gain trim or per-strip monitoring yet.
- [ ] Implement input/output buses, master bus, per-source monitoring, sends, routing matrix and independent recording/stream tracks.
- [ ] Implement separate mixes per destination, VOD track where supported, track labels and multitrack export.
- [ ] Implement EQ, compressor, limiter, gate, noise suppression, expander, delay and reverb; effects bypass and presets.
  - [x] 6.7a Real-time effects in `openrecord-audio` (ADR-0071, proposed): an `Effect` trait (prepare off the real-time thread, in-place planar process, reset, latency), parametric EQ from RBJ biquads, compressor (peak or RMS detector, soft knee, attack, release, makeup), lookahead limiter, noise gate and downward expander; parameters smoothed and denormals flushed. Evidence: EQ within 2.89e-7 dB of the analytic response at 185 points at 44.1, 48 and 96 kHz; compressor curve within 5.48e-7 dB over 84 levels; limiter peak -1.0000 dB for a -1 dB ceiling with inputs up to +20 dBFS; gate opened at -39.995 dBFS (threshold -40) and closed at -45.998 (threshold -46); reported latency equal to the measured delay; no parameter change steps further than the settled signal (an EQ cutoff sweep 1.063 times the input's step, 3.0 times before a review fix); `effects_no_alloc` 0 allocations over 10,000 blocks with 1,000 changes. Known limits: non-finite input is not handled (one NaN leaves the EQ's output NaN until a reset), and lowering the limiter ceiling clips a loud frame already in its delay line.
  - [x] 6.7b Delay, reverb, noise suppression and effect chains (ADR-0071, proposed): delay (feedback at most 0.98, crossfaded time changes), a Freeverb-style reverb, an STFT noise suppressor written here (no dependency), and chains of up to 16 effects with per-slot bypass (crossfaded, then bit-exact) and wet/dry aligned with the effect's latency, on the pre-fader signal of any graph node, kept across graph swaps. Evidence: delay impulses bit-exact at 44.1, 48 and 96 kHz; reverb 60 dB decay 0.65, 1.15, 2.45 and 8.80 s for room sizes 0, 0.5, 0.8 and 1; the suppressor reduces steady noise by 12.0, 19.9 and 29.1 dB for settings of 12, 20 and 30 dB, also after digital silence (a review fix: it had stopped reducing after any silent frame), and noise between tone bursts by 11.9 to 26.7 dB while the bursts change by -0.001 dB; chain order matters (-16.99 against -8.00 dBFS); a chain on the Master bus or an input strip delays what it feeds bit for bit; the engine's `no_alloc` run with chains, 1,000 edits and 10 replacements, 0 allocations. The suppressor is not a voice model: a held tone counts as noise after a few seconds, and the first sound after silence loses 2.7 to 4.1 dB for 250 ms.
  - [x] 6.7c Effect chains saved with the routing (`openrecord.audio-routing` and `-preset` format 2; version 1 files read with no effects) and edited through `AudioRoutingService` (add, remove, move, bypass, mix, settings), each edit one undo step, out-of-range values refused with the parameter and its range before anything changes; the running engine edits a chain in place for parameters, mix and bypass and swaps a rebuilt one between two blocks otherwise. Evidence: every effect's parameters round-trip bit for bit; `effects_routing` drives a stepped engine over a simulated 440 Hz device: in-place edits step at most 0.0288, the tone's own step. Not tried with the threaded engine or real devices.
  - [x] 6.7d Rebuilt chains crossfaded, non-finite input, effect presets and the effects editor (ADR-0071, proposed). A chain that replaces another plays the old one for its latency, then crossfades to itself over 20 ms; a node's first chain fades in over the dry signal and a removed one fades out to it. A NaN or infinite sample becomes silence before the first effect, and an effect that still gives one is reset. Effect presets (a node's chain under a name, at most 64) are saved, renamed, deleted and applied as one undoable edit through `AudioRoutingService` and stored in `audio-routing.json` format 3. The mixer's FX button opens an editor that floats over the preview: add any of the 7 effects, bypass, move, remove, a slider per parameter and the wet/dry mix, and the choices that are not sliders (EQ band type, compressor detector, gate mode); a slider drag is one undo step. Evidence: `a_replacing_chain_fades_in_over_the_one_it_replaces` and `a_first_chain_fades_in_and_a_removed_one_fades_out` compare the fades with an exact linear blend of the old and new outputs; `a_non_finite_sample_is_silenced_before_it_reaches_an_effect` gives exactly what silence gives; presets round-trip bit for bit and malformed ones make the file corrupt; 3 headless editor tests (add an effect, a drag as one undo step, a lookahead drag sent once when released outside its slider). Not looked at on screen; no screen yet lists, saves or applies presets (6.7e).
  - [ ] 6.7e The effect presets screen in the editor, preset export as files, and factory presets.
- [ ] Evaluate VST3 and CLAP hosting, licensing, plugin scanning, crash isolation and latency compensation.
- [ ] Implement audio device hotplug, reconnect, buffer size configuration, monitoring latency and feedback prevention.
  - [x] 6.10a Default-device following, device removal and return, invalidation and format change without a graph rebuild (ADR-0019); tested with a fake backend only.
  - [ ] 6.10b Buffer size configuration, monitoring latency and feedback prevention; hotplug on real hardware.
- [ ] Test silence, clipping, channel isolation, drift, sample rate changes and long sessions.
  - [x] 6.11a Simulated coverage: clipping and meters, device switches to 44.1 kHz and to 96 kHz 5.1, 10-minute drift runs, and 61.5 dB of channel isolation in the six-track pipeline test.
  - [ ] 6.11b Long sessions on real devices.

## 7. Encoding and media output
- [ ] Implement encoder abstraction and capability negotiation for H.264, HEVC, AV1, VP8/VP9 and software fallbacks where available.
  - [x] 7.1a Encoder abstraction and capability negotiation (ADR-0005).
  - [x] 7.1b Software AV1 fallback (rav1e, ADR-0009), tested on every CI platform.
  - [ ] 7.1c H.264, HEVC, VP8/VP9 backends.
    - [x] 7.1c.1 H.264 and HEVC through NVENC on Windows (ADR-0018).
    - [ ] 7.1c.2 VP8/VP9, and H.264/HEVC on other GPUs and platforms.
- [ ] Integrate NVENC, AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox where supported; document hardware/driver constraints.
  - [x] 7.2a NVENC on Windows: loaded at run time from System32, NVIDIA driver 570 or newer (API 13.0); per-codec caps, presets and limits read from the driver; constraints in ADR-0018.
  - [ ] 7.2b AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox.
- [ ] Implement bitrate control, quality presets, CBR/VBR/CQP or equivalent, GOP/keyframes, B-frames and encoder latency controls.
  - [x] 7.3a The encoder's latency mode drives canvas pacing: `ZeroLatency` and `LowLatency` present each captured frame in the call that delivers it, `Balanced` and `HighQuality` keep the newest frame of a slot at one frame of latency; a source at the canvas rate fills one slot per frame at any phase (ADR-0050, proposed). Evidence: pacer unit tests (phases 0 to 75 % of a slot with ±0.5 ms jitter over 1000 frames: 0 superseded, 0 repeats) and the end-to-end bench in `docs/benchmarks.md`.
  - [x] 7.3b Adaptive quantization in the NVENC mapping (ADR-0052, proposed): spatial AQ under every rate control but a fixed QP, temporal AQ with high-quality tuning and a variable rate when the GPU reports it; the bit positions named in `sys.rs` from the D11 sources. Checked on an RTX 3090 Ti: the presets leave AQ off, clips with AQ on decode in Media Foundation and CBR stays within its buffer bound. The quality gain is not measured (`docs/progress.md`, 2026-12-13).
  - [x] 7.3c Every quality preset with every latency mode gives a packet per picture: H.264 P6 and P7 with high-quality tuning, whose presets turn lookahead on over 16 and 28 pictures, returned `EncoderBusy` and gave nothing; the mapping turns the presets' lookahead off (ADR-0052). 70 cases checked live on an RTX 3090 Ti; spatial AQ changes both codecs' streams and costs about a third of 1080p H.264 throughput and 2 % at 2160p (`docs/progress.md`, 2026-12-13).
- [ ] Implement audio codecs AAC, Opus, FLAC and PCM where container permits.
  - [x] 7.4a AAC-LC encoder and decoder through Windows Media Foundation: 44.1 and 48 kHz, mono, stereo and 5.1, encoder delay measured (ADR-0022).
  - [ ] 7.4b Opus, FLAC and PCM, and AAC off Windows. The container matrix (7.5i) already places them: Opus in MKV and WebM, FLAC and PCM in no container yet.
- [ ] Implement MP4/fMP4, MKV, WebM and MOV muxing with explicit codec/container compatibility matrix; reject invalid combinations.
  - [x] 7.5a Fragmented MP4 with one AV1 video track, written in-house (ADR-0010).
  - [x] 7.5b Classic MP4, MKV, WebM and MOV; audio tracks next to H.264 or HEVC; codec/container compatibility matrix (7.5f to 7.5i).
  - [x] 7.5c H.264 and HEVC in fragmented MP4: `avc1`/`avcC` and `hvc1`/`hvcC` sample entries, length-prefixed samples, in-band parameter sets checked against the record, an edit list for B-frames (ADR-0018). Media Foundation decodes NVENC files on Windows; ffprobe on the Linux CI runner decodes the committed clips (`hw_codec_fixtures`, first passed in GitHub Actions run 49011673119).
  - [x] 7.5d Fragmented MP4 with up to 32 AAC tracks next to an AV1 video track, or audio alone (ADR-0022). The multitrack writer took AV1 video only; 7.5f adds H.264 and HEVC.
  - [x] 7.5e fMP4 writer efficiency: 4-byte length-prefixed H.264 and HEVC packets are stored as they arrive (a slice of the packet when the units left out are at its ends), both writers reuse their fragment buffers, and each fragment's headers go out in one call with its samples under 4 KiB (ADR-0051, proposed). Evidence: `fmp4_writer_allocations` (in the gate), 1200 warm packets: 0 allocations for both writers against 0.125 and 1.27 per video packet before, with the same output bytes; `nvenc_records_fmp4` and `nvenc_clips_live` write the same file from Annex B and length-prefixed packets, and Media Foundation decodes the clips.
  - [x] 7.5f H.264 and HEVC next to AAC tracks in fragmented MP4 (ADR-0053, proposed): the multitrack writer takes the single-track writer's codecs, and with B-frames the audio edit lists start as much later as the video's. NVENC clips with 0 and 2 B-frames next to Media Foundation AAC decode in Media Foundation (video only), both tracks starting at 0; checked at writer level, not through `Recording::start` (`docs/progress.md`, 2026-12-13).
  - [x] 7.5g Classic MP4 and MOV (ADR-0070, proposed): one video track (AV1, H.264, HEVC) and 0 to 32 AAC tracks, `ftyp`, one `mdat` and the `moov` at the end with `stts`, `ctts`, `stss`, `stsc`, `stsz` and `stco` or `co64`, edit lists for priming and B-frame delay; the QuickTime brand, handlers, `nclc` and sound description in MOV. `Muxer::open` takes them on sinks that can rewrite what they wrote (a file opened for appending is refused). Not crash-safe, so recordings keep fragmented MP4. Evidence: `classic_mp4` (the classic files hold the fragments' samples; Media Foundation decodes rav1e AV1 equal to the fMP4 copy and the AAC tone, 96,256 frames at 0.250 of full scale) and `nvenc_video_and_aac_in_classic_mp4_and_mov` (NVENC H.264 and HEVC, 0 and 2 B-frames, 60 pictures within 0 px). With B-frames Media Foundation ignores the video edit: the first picture shows at 66.7 ms, the audio at 0 (negative composition offsets are the alternative in ADR-0070). Not tried in QuickTime Player, VLC, editors, past 4 GiB, or on Linux and macOS.
  - [x] 7.5h Matroska and WebM (ADR-0070, proposed): one video track (H.264, HEVC, AV1, VP8, VP9) and up to 32 audio tracks (AAC, Opus) as SimpleBlocks written as packets arrive, a cluster at each video keyframe with a cue point, sizes left unknown and filled in when the sink can rewrite, Cues, SeekHead and Duration at the end; a file cut short keeps its complete clusters. WebM refuses H.264, HEVC and AAC. Evidence: `matroska` (an EBML reader in the tests: tree, tracks, block times, cues, cuts at every checkpoint and every 97 bytes; Media Foundation decodes rav1e AV1 in MKV and WebM equal to the fMP4 copy, a file cut after a cluster and one cut inside a block) and `nvenc_video_and_aac_in_matroska` (NVENC H.264 and HEVC, 0 and 2 B-frames, 60 pictures within 0 px, first at 0, AAC tone at 0.250). VP8, VP9 and Opus tracks were read by the in-repo reader only (no encoder here), seeking with the Cues was not tried, and the element IDs were not checked against the Matroska specification.
  - [x] 7.5i Codec and container compatibility matrix (ADR-0070, proposed; `docs/formats.md`): AV1, H.264, HEVC, VP8, VP9 x AAC, Opus, FLAC, PCM x MP4, fMP4, MOV, MKV, WebM, each written, not written yet (with what to use instead when a format takes it) or forbidden by the format; codecs with no encoder here are marked. `Muxer::open` and `Recording::start` refuse other combinations before anything opens or is written. Evidence: `open_refuses_every_codec_the_matrix_refuses_before_writing` (145 track sets: 43 opened, 100 refused with the matrix's sentence, 2 by layout, 0 bytes written), 12 matrix tests, a recording plan refused before its encoder opens, and the tables in the docs checked equal to the code.
  - [ ] 7.5j Recordings into MP4, MOV, MKV or WebM: recovery reads fragmented MP4 only, so recordings keep fMP4 until it can classify and repair the other files; PCM needs a bit depth in the muxing port.
- [ ] Implement independent recording/stream encoder profiles, shared encoded packets only for compatible destinations, bounded packet fan-out and timestamp validation.
  - [x] 7.6a Shared audio encoder hub with reliable and lossy subscribers (ADR-0022); unit-tested, not yet used by streaming outputs.
- [ ] Implement output lifecycle, flush, cancellation, reconnect and error propagation without blocking unrelated outputs.
- [ ] Verify files with ffprobe and playback/decode tests, including seeking, duration, A/V sync and metadata.
  - [x] 7.8a ffprobe decode check required on the Linux CI runner: codec, size, frame rate, every frame decoded, duration (ADR-0010).
  - [ ] 7.8b Seeking, A/V sync, metadata and playback tests.
  - [x] 7.8c ffprobe and ffmpeg decode the six-track fixture on the Linux CI runner (GitHub Actions run 49068722273).
- [ ] Virtual camera output: the program output exposed as a webcam other applications can open (owner request, 2026-12-12; ADR-0016).
  - [x] 7.9a Frame ring protocol v1 between the app and the camera source: a seqlock over shared memory, reader and writer heartbeats, a format request and a security descriptor builder. Evidence: ring, feed and security unit tests; in-process, Windows accepts the production SDDL, a listed user opens the ring and an unlisted SID is denied (same session only).
  - [x] 7.9b Windows media source DLL (class factory, IMFActivate, IMFMediaSourceEx, IKsControl, IMFGetService, IMFMediaStream2, 12 media types, pacing thread, Stop/Shutdown, DllCanUnloadNow), verified in-process only: the test loads the DLL and drives it without registration.
  - [x] 7.9c App-side Windows backend with honest status (Unsupported, NotInstalled, Ready, Running), a non-blocking status read, start and stop through a control thread (Session lifetime, CurrentUser access), and BGRA/RGBA/NV12/I420 to NV12/YUY2 conversion; tested with fakes. A real MFCreateVirtualCamera call has never been made; this machine reports NotInstalled.
  - [ ] 7.9d Owner verification of the in-app installation (ADR-0033): the permission prompt, Frame Server loading the DLL, and the camera appearing in applications (Camera app, Teams, browsers) under the chosen name, per the owner's test plans of ADR-0033 and ADR-0016. A release also needs the camera DLL in its package: the installer does not ship it yet.
  - [ ] 7.9e Linux v4l2loopback backend: the code exists, compiled on CI only, never run against a device.
  - [ ] 7.9f macOS virtual camera (Camera Extension; needs an app bundle, entitlements and signing).
  - [ ] 7.9g Feed the virtual camera from the program output once the scene compositor is wired.
  - [x] 7.9h In-app installation of the camera component and a user-chosen camera name (ADR-0033): pressing Virtual camera while it is not installed opens a dialog (name, one permission prompt, Install and Cancel) that relaunches the app elevated with `--vcam-install`; Settings > Virtual camera renames (restarting a running camera) and removes the component; `install.ps1` and `uninstall.ps1` are deleted and `xtask camera-source` puts the DLL next to the app. Tested with a fake registry, file system and launcher only: the elevated step, the prompt and the real registry and file writes have never run, and the dialog and the page were not opened in a running app. Merged into `main` on 2026-12-14 (`98a88fe`), the camera name in preferences format 6; closing the dialog gives the keys back to Production (`051e6f4`, headless test).

## 8. Recording and Smart Recovery
- [ ] Implement recording start/pause/resume/stop, configurable naming, output directory, file splitting and independent canvas/track selection.
  - [x] 8.1a Start and stop a one-source recording into a file through the domain lifecycle (ADR-0011); verified live on a Windows display (`docs/progress.md`).
  - [ ] 8.1b Pause and resume in the pipeline, naming, file splitting, canvas and track selection.
  - [x] 8.1d Output directory: the recordings folder is chosen on the Recording page of Settings (default `Videos\Open Record`, Use default goes back to it) and kept in the preferences (format 6 on `main`, which also keeps the update switch, the pointer light and the camera name; versions 1 to 5 still read); it is checked when chosen and at every start (made if missing, a probe file created and deleted), and a start into a folder that cannot be used fails with one sentence and a Settings link, writing nothing elsewhere. Verified on Windows 11 by unit tests and in the app at the default 1440×900 window: a 3.5 s recording landed in a custom folder set through a scratch preferences file, and with a file in the folder's place the start failed with "A file has the folder's name." and the Settings link opened the Recording page (`docs/progress.md`). Choose…, Use default and Open folder were not pressed in the app; not run on macOS or Linux.
  - [x] 8.1e Show in folder: after a recording is saved, the Production status area offers Show in folder until the next start; it opens the file manager with the file selected, or says the file was moved or deleted. Verified on Windows 11 once in the app at the default 1440×900 window (Explorer opened on the recordings folder with the new file selected); the moved-or-deleted case is unit-tested only; not run on macOS or Linux.
  - [x] 8.1c Record button in Production starts and stops a video-only recording of the primary display into `Videos\Open Record` (ADR-0027, proposed). Verified on Windows 11 through the app's launcher and recorder, and once by clicking the button in the app (NVENC, 5.2 s, 157 frames, 0 lost): 5 s with NVENC H.264 1080p30 (debug and release) and rav1e AV1 640×360 (release; a debug build falls behind), file and journal validated (`docs/progress.md`). Not run on macOS or Linux (no launcher there yet); pause, resume, splitting and recording the program are not done.
- [ ] Implement crash-resistant segmented or fragmented recording with keyframe-aligned checkpoints and durable recovery journal.
  - [x] 8.2a Time-based fragment flush or constant-rate canvas clock, so an on-change source cannot keep a fragment open; crash-truncation test (ADR-0012).
  - [x] 8.2b Keyframe-aligned checkpoints and durable recovery journal; fsync policy with its measured cost (8.2a covers process crashes only) (ADR-0013).
  - [x] 8.2c Syncs and journal records off the mux thread: a durability thread syncs the recording file through a second handle opened by path (`create_recording_file`, used by the desktop), then journals the checkpoint it synced; one sync in flight, newer checkpoints coalesced, the finish waits for the last sync, a failure fails the mux loop (ADR-0051, proposed). Evidence: mux loop tests (a gated sync, 50 ms syncs with 29 of 29 writes made during one, a failed sync, a panic, a cancel, the multitrack loop; 400 repeated runs), the modelled power loss with syncs on that thread (`av1_fmp4`), `recording_pipeline` and `av_multitrack_pipeline` through the real file and journal; bench figures in `docs/benchmarks.md`. Measured there too: when syncs took 200 ms or more, Windows held single writes of 172 to 193 ms during them (cause not determined). Not tested: a real power cut; the live capture tests (`wgc_recording_live`, `gpu_recording_live`) still sync on the mux thread.
- [ ] Implement configurable 15-second encoded packet recovery/replay buffer with explicit memory cap; do not retain raw frames unnecessarily.
- [ ] Implement disk space monitoring, configurable thresholds and preallocated emergency reserve where filesystem supports it.
- [ ] On low space, stop safely and finalize using reserve; discard only uncommitted trailing segments if required. Never blindly truncate arbitrary MP4 bytes.
- [ ] Implement startup recovery scanner, repair/remux to separate output, validation before deleting temporary files and user-facing recovery report.
  - [x] 8.6a Startup recovery scanner: a read-only streaming ISO BMFF walker (codec-agnostic, up to 64 tracks, memory independent of the fragment count) and classification against the ADR-0013 journal (ADR-0025). Every scan test compares the directory before and after.
  - [x] 8.6b Repair to a separate byte-prefix copy published with `create_new` and a rename after a free-space check; validation by exact byte comparison against a scan that still holds; the original and its journal are removed only on request, after a passing validation by the same instance (ADR-0025). Repaired copies are decoded by ffprobe on the Linux CI runner (GitHub Actions run 49065380912).
  - [x] 8.6c Recovery use case (`RecoveryService`) with a plain-language report per recording and a headless `recover` example; nothing is removed on its own (ADR-0025).
  - [x] 8.6d Desktop startup wiring (scan at startup, with the outputs being recorded passed as in progress) and the recovery report UI, with an explicit confirmation before any removal that says when a copy is partial (ADR-0031). Checked in the debug app on Windows: the startup scan found the recordings and a notice opened the report, and repair then removal through the question worked on a genuinely killed recording (whole, full copy) and on a second killed recording cut by 4,000 bytes (partial copy, the question said so); Keep and Escape removed nothing. The scan's own thread and the files being recorded passed to every scan are covered by unit tests with fakes; a later scan during a recording is not seen in the app, as nothing triggers one in the UI yet.
  - [ ] 8.6e Salvage past a damaged middle fragment, progress reporting for repair and validation, recursive scan, and per-fragment content checksums in a journal v2.
  - [ ] 8.6f Recovery report follow-ups: keyboard focus and Tab order in the report, a rescan control (checked in the app while recording), "keep as is" for whole recordings and "dismiss" for unrecoverable ones, and checking a copy made by an earlier session instead of writing another one after a restart.
- [ ] Implement replay save, screenshot, recording library and optional automatic remux with free-space checks.
- [ ] Fault-inject disk full, permission loss, abrupt process kill, unplugged disk, power-loss simulation, corrupted journal and failed finalization; document what cannot be guaranteed.

## 9. Multistream and accounts
- [ ] Implement destination registry for Twitch, YouTube, TikTok, Instagram, Kick and custom endpoints; add provider capability matrix and eligibility restrictions.
  - [x] 9.1a Platform catalog: 23 platforms plus a custom server, every field taken from official pages read 2026-12-12, with ingest endpoints, auth method, limits, orientation and restrictions (ADR-0014). Evidence: catalog invariant tests, 21 entries re-read against their official pages in review. Brand marks from Simple Icons (CC0) for 16 of them in the UI badges (Telegram added on the owner's approval).
  - [ ] 9.1b DestinationService: catalog-based validation, key ordering (store, then save with rollback; delete secrets before the destination), stream-start resolution, key reads under one lock (ADR-0014). 27 service tests pass; the Settings editor does not call it yet.
- [ ] Implement RTMP/RTMPS, SRT and WHIP where applicable; validate TLS and reconnect with bounded exponential backoff.
  - [x] 9.2a RTMP and RTMPS publishing: an in-house client on std sockets; rustls with the OS verifier or explicit roots, with no way to turn verification off; legacy AVC/AAC plus Enhanced RTMP for HEVC and AV1 (ADR-0023). Tested against an in-process server on Windows, Linux and macOS, and against `ffmpeg -listen 1` on Linux (9.9a). No real platform tested.
  - [x] 9.2b Bounded exponential reconnect with equal jitter (1 s to 30 s, 10 attempts); certificate failures and first rejections are never retried (ADR-0023). Known gap: the attempt count restarts after each Live, so a server that accepts and then drops is retried indefinitely.
  - [ ] 9.2c SRT and WHIP: evaluated in ADR-0023 and deferred; SRT also needs 9.3b.
- [ ] Implement OAuth/PKCE where supported, manual stream keys, secure credential storage, token refresh/revocation and redacted logs.
  - [ ] 9.3a Manual stream keys in the OS credential store (Windows Credential Manager, macOS Keychain, Linux Secret Service through keyring-core) with fixed redacted errors (ADR-0014). Mock-store tests pass; the live OS-store tests have not been run.
  - [ ] 9.3b SRT passphrase credential kind; until then SRT destinations that need a passphrase (Restream, Amazon IVS) cannot connect.
  - [x] 9.3c Manual stream key entry in Settings: masked, never logged or copied, written only through the credential store port (the OS store on `main`, whose live write is covered by 9.3a).
- [ ] Implement independent destination activation, canvas assignment, codec/bitrate/FPS/audio profile, start/stop and connection status.
  - [ ] 9.4a `StreamingService`: per-destination start, graceful stop (2 s drain) and abort, and connection status through `StreamStatusPort` (ADR-0023). Not wired to the UI; canvas assignment and per-destination profiles not started.
- [ ] Keep all advanced stream configuration and credentials in Settings; production view shows only linked channels, toggles and compact status.
  - [ ] 9.5a Production Channels panel shows linked channels and go-live switches (done, UI side); the `StreamStatusPort` exists (ADR-0023), and the UI binding for live status per channel remains.
- [ ] Implement local direct fan-out and optional user-configured relay; estimate aggregate upload bandwidth and warn before starting.
  - [ ] 9.6a Local direct fan-out: one encoded stream to N destinations, one bounded queue and one worker thread per destination, payloads shared (ADR-0023). Relay and the upload estimate are not started.
  - [x] 9.6b Length-prefixed H.264 and HEVC packets and AAC frames reach each RTMP destination with one copy, from the shared packet into that destination's chunks, without a start-code scan or a conversion (ADR-0051, proposed). Evidence: `length_prefixed_frames_go_out_as_annex_b_frames_do` (`rtmp_publish`) and the `nal` and `connection` unit tests give the same FLV body for both framings, malformed lengths are refused, and `parts_give_the_chunks_of_their_concatenation` checks the chunks of a message sent in parts against the whole message.
- [ ] Isolate slow or failed destinations, report congestion/dropped frames, preserve healthy outputs and recording.
  - [ ] 9.7a Per-destination isolation: `push` never waits; congestion drops disposable frames, then whole GOPs, then resyncs; counters are reported; healthy outputs keep every frame (ADR-0023). Preserving the recording is not exercised: nothing feeds both yet.
- [ ] Implement provider metadata/title/category where official APIs permit; respect platform terms and simultaneous-stream restrictions.
- [ ] Test against local RTMP/SRT/WHIP receivers; real platform tests require authorized accounts and must be recorded separately.
  - [x] 9.9a Local RTMP receiver test: `ffmpeg -listen 1` on loopback with an ffprobe decode check, for H.264 plus AAC and for AV1 over Enhanced RTMP, required on the Linux CI runner (GitHub Actions run 49067038623) (ADR-0023).

## 10. Global chat and widgets
- [ ] Implement provider chat adapters using authorized APIs; document unavailable read/write features.
- [ ] Implement unified Chat Global with per-message platform badge, timestamps, avatars, emotes, filtering and bounded history.
- [ ] Rename chat to provider-specific title only when exactly that provider is selected; implement destination selector for outgoing messages.
- [ ] Implement detachable, dockable, resizable chat dialog, pinning and optional hide; separate chat control UI from on-stream widget.
- [ ] Implement native chat widget editor: fonts, colors, opacity, background, spacing, badges, animations, message lifetime, filters and per-canvas layout.
- [ ] Implement alert widgets and preview/test events; sanitize untrusted content, rate limit and prevent secret leakage.

## 11. GPUI design system and workspace
- [x] Implement native tab bar: Production, Settings, Display, Marketplace; no web shell.
  - [x] 11.1a Owner decision (2026-12-13): the Display tab is removed and its settings move to Settings > Appearance; the tabs are Production, Settings and Marketplace, drawn in Open Record's own title bar with the logo, a pre-alpha chip (and a developer-mode chip in debug builds) and, on Windows, themed minimise, maximise and close buttons that keep the system's drag, snap, double-click and edge resize through its hit-test codes. Seen on Windows 11: hit-test codes read back from the window and maximise through a posted button press; dragging and snapping with a real mouse not checked by the agent. Linux and macOS compile only.
- [ ] Implement four themes: Darker, Translucent Dark, Light, Translucent Light; adjustable opacity, blur and background with opaque fallback.
  - [x] 11.2a Visual direction set by the owner (2026-12-12) and recorded in `docs/design/visual-direction.md`: Glass UI with Dark Glass and Light Glass themes (the desktop visible through the window), black and violet palette from the logo, adjustable window opacity, background blur and glow intensity, opaque fallbacks; platform limits on blur documented.
  - [x] 11.2b Implement Dark Glass and Light Glass with the opacity, blur and glow settings and the opaque fallbacks. Verified on Windows 11 over a test backdrop (`docs/design/screenshots/`); Linux and macOS rendering not verified.
  - [ ] 11.2c Persist the appearance settings (storage adapter), follow the system reduce-transparency and high-contrast settings, and verify the glass on Linux (X11/Wayland) and macOS.
- [ ] Implement design tokens, reusable components, typography, compact spacing, icons, tooltips, focus and accessible contrast.
  - [x] 11.3a Tokens (palette, spacing, radii, type scale) and components: glass panel, section header, primary/secondary button, toggle, segmented control, slider (pointer and keyboard), tab bar.
  - [ ] 11.3b Icons, tooltips, visible focus rings, measured WCAG AA contrast over busy backdrops.
    - [x] 11.3b.1 Shared icon set of 28 hand-drawn 16-unit SVGs (transport, audio, panels, notices), each at most 1 KiB, self-contained and drawn by GPUI's renderer in a unit test; one focus ring component drawn from `tokens::focus` (2 px band, 1 px offset) for Production and every Settings page, the private Settings copy removed; ring contrast at least 3:1 on panels and wells in both themes, glass and opaque (unit test). Not checked in a real window.
    - [ ] 11.3b.2 The slider and the text field draw the shared focus ring instead of changing their border colour.
    - [x] 11.3b.3 Tooltip component: shown after the pointer rests 500 ms and at once on keyboard focus, hidden by Escape until the pointer leaves or the focus moves (WCAG 2.2, 1.4.13); first used on the scene rail's icon-only More button. Headless GPUI tests; not checked in a real window or with a screen reader.
    - [x] 11.3b.4 Keyboard-operable tab bar (one Tab stop; Left and Right round the ends, Home and End move a ringed cursor, Enter or Space opens, Tab and Shift+Tab leave it) and segmented control (its own Tab stop with Left/Up, Right/Down, Home and End, replacing the Settings wrapper; the slider also draws the shared focus ring). Headless GPUI tests.
    - [x] 11.3b.5 Contrast computed over sampled backdrops: 517 backdrops (8 x 8 x 8 RGB grid, black, white, saturated primaries) under the window tint and panel, panel_strong and well, at the minimum panel density (raised to 80 %) and at the frost limit, both themes; text, muted, accent and error text at least 4.5:1, control outlines and the focus ring at least 3:1 (unit test, lowest ratios in `docs/design/visual-direction.md`). Faint text is not held to 4.5:1 (lowest 3.26 Dark, 2.88 Light); text drawn on the bare window (title bar, page titles) is not swept.
  - [x] 11.3c Single-line text field component: grapheme-aware caret and deletion (UAX #29 via unicode-segmentation), per-OS editing keys, IME through EntityInputHandler, and a masked secret mode (bullets, Show/Hide, hidden again on blur, no copy or cut, redacted Debug, wiped on close). Unit-tested; IME, macOS and Linux keys and screen readers not verified.
  - [x] 11.3d Tokens v2 (type scale on a 4 px grid, control heights 24/28/34 px, icon sizes 12/16/20 px, elevation and glow levels, motion durations and critically damped springs, checked at compile time) and redesigned violet and graphite glass controls: Primary, Secondary, Quiet, Danger and icon buttons with a specular top edge and an inner rim, disabled buttons that ignore Enter and Space; a switch knob and a slider thumb with specular highlights; a value bubble while dragging; a segmented control with a sliding thumb; no `format!` left in the slider, switch or segmented control. Geometry (thumb travel, knob ends, token heights, 24 x 24 px targets) checked by headless GPUI tests; not checked in a real window.
- [ ] Make preview dominant; use compact scene/source tree, dockable audio mixer and compact destination list; no recording configuration card in Production.
  - [x] 11.4a Production layout with placeholders: PC 16:9 and Mobile 9:16 canvases, scenes/sources sidebar, destinations and Chat Global panel with labeled sample data, mixer dock with placeholder strips. Nothing is wired to the pipeline.
  - [x] 11.4b Production workspace: preview-dominant three-column layout (scenes and sources rail, preview stage over a collapsible mixer dock, channels rail with one on-demand drawer); channels listed from the destination repository with platform badge, Offline status and a go-live switch saved through it; "Add a channel" and "Manage" hand off to Settings; honest empty states for scenes, sources, mixer and chat (no sample data, superseding 11.4a's); Chat and Performance drawers and mixer collapse by button or Ctrl+Shift+C/P/M (Cmd on macOS), Esc closes. Verified on Windows 11 at 100 % scale; Linux and macOS not verified.
  - [x] 11.4c Scenes and sources rail on `SceneService`: scene list (active scene, add, rename in place, duplicate, reorder by menu or drag, removal after a question), source tree (groups, eye and lock switches, multi-select, drag in and out of groups), Add menu with nestable scenes (cycles disabled with the reason), named undo/redo, saving 500 ms after the last edit (retried after a failure). Verified on Windows 11 with input posted to the app's own window; macOS, Linux, file dialogs and screen readers not verified.
  - [x] 11.4d The mixer docks under the preview or at the foot of the right rail (it goes with that rail), from its header or the Layout menu, and the dock is kept with the layout (ADR-0041). Headless GPUI test; not checked in a real window.
- [ ] Implement resizable split panes, detachable windows, saved layouts, hide/collapse panels and fullscreen preview.
  - [x] 11.5a Resizable splits (ADR-0041): splitters beside the rails (200 to 360 px) and above the mixer (120 px to half its column), by pointer drag and by keyboard (Tab, arrows 8 px, Shift 32 px, Home for the default), exposed as accessible splitters with their value; the preview keeps at least 60 % of the room from 1280 px up and never less than 480 px, rails shrinking or left out when the window is too narrow without changing what was set. Pure layout rules tested for every width from 960 to 3840 px; headless GPUI tests for the drag and the keys; not checked in a real window.
  - [x] 11.5b Hide and collapse panels: buttons in the transport bar show or hide each rail, the mixer folds to its header; under 1200 px of window the rail buttons move into the Layout menu. Headless GPUI tests; not checked in a real window.
  - [x] 11.5c Saved and reset layouts: the Layout menu resets the layout, saves it as "Layout N" (8 at most, a ninth replaces the oldest) and shows a saved one, by pointer or keyboard; renaming and deleting saved layouts are not built. Headless GPUI tests; not checked in a real window.
  - [x] 11.5d In-window fullscreen preview: preview only (Ctrl+Shift+F, Cmd+Shift+F on macOS, or its button) shows the stage alone over the transport bar, which keeps the way out; Esc brings the layout back. Headless GPUI test (the stage covers at least 90 % of the tab); not checked in a real window.
  - [ ] 11.5e Detachable windows that stay open: not started.
- [ ] Implement bottom transport controls: stream, record, replay, screenshot, timers and compact resource indicators.
  - [x] 11.6a Transport bar layout: Go Live, Record, Replay, Screenshot shown disabled, resource indicators showing "—"; no timers.
  - [x] 11.6b Transport bar: Go Live, Record, Replay and Screenshot disabled with the missing piece named in a status line and accessible description; virtual camera control driven by its port; compact process CPU, GPU, RAM and VRAM readout opening a Performance panel, sampled once a second only while the tab is shown in a non-minimised window (dashes until a monitor adapter is wired); no timers yet. Verified on Windows 11; Linux and macOS not verified.
  - [x] 11.6c Transport bar v2: Go Live and Record with icons, Replay and Screenshot as icon buttons named by their tooltips, a recording timer in tabular figures beside Record, Ctrl+Shift+R (Cmd+Shift+R on macOS) starts or stops a recording, every control a Tab stop with the focus ring, and the disabled outputs explain why in a tooltip that opens above the bar. Checked headlessly on Windows 11 (`docs/progress.md`, 2026-12-13); not looked at on screen; Linux and macOS not verified.
- [ ] Implement Settings categories: general, accounts, destinations, output, recording, recovery, video, audio, hotkeys, advanced, privacy and updates.
  - [x] 11.7a Settings tab listing the twelve categories, each marked not implemented.
  - [x] 11.7b Settings rail with the twelve categories (keyboard: Up/Down/Home/End), `select()`/`leave()` for the shell, and pages that state what this build does for categories without settings, with no pretend controls.
  - [x] 11.7c Destinations page: list with platform badge, protocol and server, an on/off switch, edit, and removal confirmed inline; a two-step add flow (searchable, category-filtered platform picker over the real catalog; form with protocol, server choice, validated address and masked key); writes through the destination repository (`destinations.json`) and the credential store with rollback. Seen on screen with the real catalog (picker and Twitch form); live keyboard activation, IME and a real OS-store write not verified.
  - [x] 11.7d Accounts page listing the platforms that offer sign-in, with Connect disabled and the reason shown; "Use a stream key" opens the Destinations form.
  - [x] 11.7e Shell integration: `select(Destinations)` from Production, `leave()` when the Settings tab is hidden, and a debug start hook (`OPENRECORD_UI_START`); the appearance settings are persisted (3.4b). Destinations are read and written through one shared `DestinationService` (9.1b) on the background executor, from Settings and from Production's channel switch, which keeps a rename saved meanwhile. Checked headlessly on Windows 11 with ports that record each call (`docs/progress.md`, 2026-12-13); not run against the JSON file or the OS credential store, and not looked at on screen.
  - [ ] 11.7f Updates page and update notice (ADR-0036): running version, the switch for the check at startup saved in `preferences.json` (format 6), Check now, the last result, and a notice above every tab with What's new, Update (Windows: download, SHA-256 check, installer, relaunch) or Download, and Hide; nothing downloads or starts while a recording runs. Unit-tested; not seen on screen (no window opened), and the check never runs in a debug build or at version 0.0.0, so an update has not been offered or installed for real.
  - [x] 11.7g Hotkeys page listing the shortcuts of the Production tab, the scenes rail and the preview from their binding tables (a binding without a row fails a test), with the keys of text fields, sliders and Settings after them. Checked headlessly on Windows 11 (`docs/progress.md`, 2026-12-13); not looked at on screen; global and custom shortcuts not done.
- [ ] Implement Display settings for themes, layout, preview quality, UI scaling and animation preferences.
  - [x] 11.8a Display tab: theme, window opacity, background blur, glow intensity and opaque mode, applied live to the running window.
  - [x] 11.8b Appearance page in Settings (replacing the Display tab, 11.1a): theme cards, sliders by 1 % that glide to the value, blur material, opaque mode and opaque canvases, one short caption each; the page scrolls when the window is short. Motion that answers an action: tab and settings page entrances, growing underline and streak, sliding switches, new scene and source rows sliding in; each plays once. Seen on Windows 11. GPUI 0.3.0 reads no system reduced-motion setting; the Motion choice of 11.8e is the switch.
  - [x] 11.8c The layout is kept between sessions in `workspace.json` (ADR-0041, format version 2: rail widths, mixer height and dock, folded panels, preview only, up to 8 saved layouts and a `display` section; a version 1 file still reads; a corrupt file or one of another version gives the defaults and is kept until the next save). Settings > Appearance > Display offers three layouts: Default (a reset), Focus on the preview and Large mixer. Checked headlessly on Windows 11 (`docs/progress.md`, 2026-12-13); not looked at on screen.
  - [x] 11.8d Pointer light, off by default (Settings > Appearance, kept in `preferences.json`, format 4 and later): the Production tab's glass panels catch a light from where the pointer is, never the preview stage; off with opaque surfaces or reduced motion; a view is drawn again only for a move of 2 px or more within 160 px of its panels. Checked headlessly on Windows 11 (`docs/progress.md`, 2026-12-13); not looked at on screen; departs from the static lights of `docs/design/visual-direction.md` until the owner decides.
  - [x] 11.8e Motion, Full or Reduced (Settings > Appearance > Display, kept in `workspace.json`): Reduced draws springs and entrances at their end and puts the pointer light out. GPUI 0.3.0 reads no system setting, so motion is Full until the user picks Reduced. Checked headlessly on Windows 11 (`docs/progress.md`, 2026-12-13); not looked at on screen.
- [ ] Implement Marketplace browsing, search, categories, installed plugins, permissions, updates and uninstall.
  - [x] 11.9a Marketplace tab placeholder with categories and a not-implemented state; nothing is downloaded or installed.
- [ ] Validate UI at 720p/1080p/1440p/4K and multiple DPI settings; test keyboard-only workflows and layout persistence.
  - [x] 11.10a Headless render-cost harness (ADR-0040): GPUI test windows (`test-support`, dev-only), render counters for the six main views behind the off-by-default `render-probe` feature, a counting allocator, and baseline renders, allocations and frame times recorded in `docs/benchmarks.md` ("UI rendering"). Debug build with the no-op text system; verified on Windows 11 only.
  - [x] 11.10b Keyboard operation of every redesigned control, checked headlessly: segmented control (Right reports once, Home and End), tab bar (Right then Enter; Tab and Shift+Tab leave it), buttons (Enter and Space click once; a disabled one ignores them), icon button (Enter), switch (Enter and Space flip it), tooltip (keyboard focus shows it, Escape hides it), slider (arrow, Page, Home and End keys). Not checked in a real window; screen readers not checked.
  - [x] 11.10c Layout persistence round trip: storage tests (round trip, the documented format, an unknown version and six kinds of corrupt file read as the defaults with the file left unchanged until the next save, more than 8 saved layouts refused, a failed write changing nothing) and headless GPUI tests (a 2 s splitter drag writes the store once, 400 ms after it; keyboard resizing; the Layout menu saves and resets; the resource sampler and the preview stage keep running while Production is shown and stop once Settings is). Windows 11 only; not checked in a real window.
  - [x] 11.10d Layout on four displays at four scales, checked headlessly: the Production view in the window 1280 x 720, 1920 x 1080, 2560 x 1440 and 3840 x 2160 give at 100, 125, 150 and 200 % (never below the 960 x 600 minimum), with the stage, Record, the mixer bar and the rails inside the window and clear of one another. The stage gets 30 % of the minimum window and 55 % from 1920 x 1080 (`docs/progress.md`, 2026-12-13); no real display used.
  - [x] 11.10e Keyboard-only walk of the shell, checked headlessly: Tab visits every stop of the Production tab and of Settings > Appearance, the tab bar included, and Shift+Tab visits them in reverse; the tab bar switches tabs. The walk found that the Production view took the focus back from the tab bar; fixed (`docs/progress.md`, 2026-12-13).

## 12. Plugin architecture and marketplace
- [ ] Define versioned plugin manifest, capability model, SDK and stable host interface; avoid unstable Rust ABI across binaries.
- [ ] Evaluate WASM sandbox for control-plane extensions and isolated native processes for performance-critical media plugins.
- [ ] Implement plugin lifecycle, permissions, resource quotas, crash containment and compatibility checks.
- [ ] Implement signed package verification, hashes, trusted registry configuration, install/update/rollback/uninstall and offline behavior.
- [ ] Implement example source, audio effect, widget and destination plugins; document SDK and publish sample templates.
- [ ] Threat-model marketplace supply chain and prevent arbitrary silent code execution.

## 13. Performance, reliability and security
- [ ] Instrument process CPU, RAM, GPU engine utilization, VRAM, encode/render latency, frame drops, audio underruns and network throughput.
  - [x] 13.1a UI readout and Performance panel for process and system CPU, GPU busiest engine, memory and VRAM, sampled about once a second on a background executor while the tab is shown, a dash when a figure is not measured (Windows verified, see 11.6b).
  - [ ] 13.1b Resource monitor (ResourceMonitor port, ADR-0015) for process and system CPU and memory on Windows, Linux (/proc) and macOS (Mach). Windows: unit and integration tests (2 busy threads read about 12 % of 16 CPUs; +256 MiB private bytes seen) and a cross-check against Get-Counter/Get-Process (process CPU 24.61 vs 24.66 %). Linux and macOS: compiled and tested on CI only, never run on a desktop.
  - [x] 13.1c Windows GPU engine utilization (PDH GPU Engine, busiest engine, None while an instance is unrated) and process dedicated VRAM (DXGI, discrete adapters only), about 1.3 to 1.55 ms per sample. Evidence: the live test (VRAM 0 to 264 MiB for 256 MiB allocated; process GPU 17.5 to 19.9 % under a D3D11 load) and a cross-check against PDH (system GPU within 0.81 points).
  - [ ] 13.1d Linux GPU (for example DRM fdinfo) and macOS GPU figures.
  - [ ] 13.1e Encode and render latency, frame drops, audio underruns and network throughput.
    - [x] 13.1e.1 Encode loop figures: feed-to-packet latency histogram (mean, p50/p95/p99, maximum) and frames over a one-frame budget in `EncodeLoopReport`, logged by the desktop with the pipeline counts (ADR-0050, proposed). Evidence: encode loop unit tests with a scripted session; printed by `encode_hot_path_bench`.
- [ ] Implement bounded pools, texture reuse, zero-copy where supported, idle resource release and adaptive preview quality.
  - [x] 13.2a NVENC encode path: `feed` and `drain` no longer allocate for each frame once warm; the encoder copies each packet once, out of the locked bitstream into one of two reused 4 MiB arenas (ADR-0050, proposed). Evidence: `nvenc_alloc_live` on an RTX 3090 Ti, 300 warm 1080p frames of H.264 and HEVC with and without B-frames: 0 to 0.01 allocations per frame against 3 per frame before; with packets dropped after each frame none was as large as a packet (40 bytes at most); with the last 64 packets held, one HEVC case with B-frames made one 4 MiB allocation, an arena's size, not yet explained.
  - [x] 13.2b One payload copy from NVENC to the file: the NVENC readout converts Annex B to 4-byte length-prefixed NAL units while it copies (a pool of up to 16 reused 4 MiB arenas), the fMP4 writer stores those samples as they are, and each RTMP destination copies them once, into its chunks (ADR-0051, proposed). Evidence: `nvenc_alloc_live` (at most 0.010 allocations per frame, as before), `nvenc_clips_live` and `nvenc_records_fmp4` (the same file from both framings; Media Foundation decodes the clips); `b_mux_throughput` against the build before, in interleaved pairs: the mux thread's cycles per packet went from 481 to 588 thousand to 118 to 157 at 1080p (399 to 584 to 111 to 148 at 2160p), and with the readout's conversion counted (27 to 39 thousand per packet), the two threads together from 507 to 616 to 177 to 224 (424 to 610 to 163 to 207); allocations in `write_packet` from 3.13 to 0.01 per packet.
  - [x] 13.2c Exposure tracker (ExposureTracker port, ADR-0034) on Windows: a region of the app's window answers Covered only when opaque windows above it cover all of it. Verified live on Windows 11 (debug build), with windows of the probe example over an own instance: half covered stayed Visible; fully covered gave Covered in 2.0 and 3.5 ms; moving the cover away gave Visible in 1.8 ms, and hiding it gave Visible in 2.0 ms; two windows each over one half gave Covered in 3.1 ms; minimised gave Minimized in 13.5 ms; restored gave Visible in 1.8 ms; the slowest check took 1.9 ms. Unit tests cover the rectangle arithmetic, what covers and the schedule. Numbered 13.2a on its branch; merged into `main` on 2026-12-14 (`1339ef4`), where the unit tests pass (platform 39, application 11, ui 12).
  - [ ] 13.2d Gate the preview canvas on `Exposed` (crates/ui/src/exposure.rs). Resource sampling already uses it over the whole Production tab. Unit tests with a manual tracker cover the bridge (watch of the probe's region, every change asking for a redraw, covered then uncovered). Not verified live: sampling stopping while the tab is covered and resuming when uncovered; the GPUI part (the task applying changes, the notify, the observer); the cost of one check in a release build.
  - [ ] 13.2e Not verified live: a display turned off and a locked session, tested with fakes only (one display state report was received at registration). A window raised in Z order by `SetWindowPos`, not moved, shown or activated, gave no event the tracker counted and was noticed 2.3 s later at an unrelated event; whether the reorder event now counted on the desktop window covers it is not verified. Linux and macOS answer Unknown, compiled on CI only.
- [ ] Implement opt-in adaptive resource policy; never silently degrade recording quality without configured policy.
- [ ] Implement graceful shutdown, crash logs with redaction, optional consent-based telemetry (off by default), safe mode and configuration recovery.
- [ ] Threat-model capture, credentials, browser sources, chat, plugins, updates and local IPC; minimize privileges.
- [ ] Run dependency audit, license checks, fuzzing of parsers and IPC, malformed media tests and secret scanning.
- [ ] Document privacy model, data retention and vulnerability reporting.

## 14. Testing and CI/CD
- [ ] Configure rustfmt, Clippy, cargo test, cargo-nextest where suitable, cargo-deny, cargo-audit and reproducible dependency lockfile.
  - [x] 14.1a rustfmt, Clippy (`-D warnings`), `cargo test`, cargo-deny and the committed `Cargo.lock` run in CI.
  - [ ] 14.1b cargo-audit (cargo-deny already checks RustSec advisories) and cargo-nextest once the suite warrants it.
- [x] Build GitHub Actions matrix for Windows, Linux and macOS; cache builds safely and pin third-party actions to reviewed SHAs.
  - [x] 14.2a Windows, Linux and macOS matrix with a cargo cache; green on `main`.
  - [x] 14.2b Third-party actions pinned to reviewed commit SHAs, checkouts without persisted credentials, cargo-deny version pinned; green on `6d05ca4`.
- [ ] Add domain unit tests, adapter contract tests, integration tests, property tests, UI smoke tests and media golden tests.
- [ ] Add GPU/audio hardware test plan; distinguish mocked CI tests from real hardware tests.
- [ ] Add long-duration soak tests, resource leak tests, multi-output failure isolation, recovery fault injection and upgrade/migration tests.
- [ ] Configure release packaging: Windows installer, macOS app/DMG, Linux AppImage/Flatpak or distribution packages; validate permissions and dependencies.
  - [x] 14.6a Release workflow (ADR-0035) builds a Windows installer (Inno Setup, current user, Start menu shortcut, uninstaller), a macOS disk image and a Linux AppImage, and checks each on its CI runner: silent install and uninstall on Windows, mount and signature on macOS, extraction and `ldd` on Linux. Dry run 49133207770 on `c214048` green; never installed on a user's machine.
  - [ ] 14.6b Flatpak or distribution packages; permissions and dependencies validated on real systems.
- [ ] Implement signing/notarization where credentials exist; record blockers rather than claiming unsigned builds are signed.
- [ ] Generate release notes, checksums, SBOM and artifacts; test clean install, upgrade, uninstall and rollback.
  - [x] 14.8a Release notes from the `CHANGELOG.md` section, `SHA256SUMS.txt` and the per-platform files made by the release workflow; dry run 49129789674 on `1367f47` green, publishing skipped as designed.
  - [ ] 14.8b SBOM; upgrade and rollback from one published release to the next (needs two published releases; the in-app update path of ADR-0036 is one of them).

## 15. Benchmarks and acceptance
- [ ] Define repeatable baseline against a specified OBS version with identical source, resolution, codec, bitrate/quality, hardware, driver and output settings.
- [ ] Measure idle, preview-only, 1080p60, 1440p60, 4K60, mobile-only, dual canvas, multistream and simultaneous recording scenarios.
- [ ] Record process RSS/working set, CPU, GPU engines, VRAM, frame time p50/p95/p99, dropped frames, audio underruns, encode latency and upload bandwidth.
  - [x] 15.3a Permanent encode hot-path bench (`encode_hot_path_bench`, NVENC): convert, feed and drain p50/p95/p99 at a paced 60 fps, back-to-back throughput, encode thread CPU and allocations per frame, capture-to-muxer latency, canvas counters and dropped frames of a synthetic 60 fps capture, at 1080p, 1440p and 2160p; raw results and commands in `docs/benchmarks.md`.
- [ ] Measure output quality using suitable objective metrics (VMAF/SSIM/PSNR) and visual review; compare at equal bitrate or equal quality explicitly.
- [ ] Run repeated trials, record duration, variance, OS, hardware, driver, versions and raw results; distinguish process usage from system usage.
- [ ] Proposed initial goals (not guarantees): stable 1080p60, no unbounded memory growth, no avoidable frame copies, no audio drift audible in long sessions, recovery of committed segments under tested faults. Set numerical budgets after baseline.
- [ ] Publish `docs/benchmarks.md`, raw machine-readable results and reproduction commands; never invent numbers or claim superiority without evidence.
- [ ] Verify all supported OS/backend combinations or explicitly mark untested combinations and release blockers.

## 16. Documentation and release readiness
- [ ] Complete professional README with actual capabilities, screenshots, architecture, build instructions, supported platforms, limitations, license and contribution guide.
- [ ] Write user guide for scenes, sources, audio routing, multistream, recovery, themes and marketplace.
- [ ] Write developer guide, ADR index, API/SDK docs, troubleshooting and security model.
- [ ] Review all unchecked tasks, open issues, licensing and release criteria; do not silently drop scope.
- [ ] Publish alpha, beta and stable only when their respective acceptance gates pass; tag releases and push documentation.

## Task completion evidence template

```text
Task / milestone:
Implementation:
Tests and actual results:
Platforms verified / not verified:
Benchmark evidence (if applicable):
Known limitations / blockers:
Commit / PR:
```
