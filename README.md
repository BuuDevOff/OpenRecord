<p align="center">
  <img src="docs/assets/banner.png" alt="Open Record banner" width="100%" />
</p>

<h1 align="center">
  <img src="docs/assets/logo.png" alt="Open Record logo" width="96" height="96" /><br/>
  Open Record
</h1>

<p align="center"><em>Capture without compromise.</em></p>

[![Status](https://img.shields.io/badge/status-pre--alpha-red)](docs/progress.md)
[![License](https://img.shields.io/badge/license-Source%20Available%20(draft)-orange)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-blue)]()
[![Language](https://img.shields.io/badge/language-Rust-dea584)]()

---

## Development status

**Open Record is in early pre-alpha scaffolding.**

Nothing in this repository is a shipping product yet. The current codebase is a
documented roadmap, an architecture skeleton and a workspace layout. No capture,
encoding, streaming, audio, recovery, UI or plugin feature is production-ready.
There are no installers, no signed releases, no benchmarks, and no guarantees.

- Every item in [`TASK.md`](TASK.md) is a requirement, not a completed feature.
- Progress, evidence and known limitations are tracked in [`docs/progress.md`](docs/progress.md).
- Milestones are published only once their acceptance gates in `TASK.md` pass.
- Any screenshots in this README are either textual mockups or explicitly labeled.

Do not use Open Record in production. Do not record anything you are not willing
to lose. Interfaces, data formats, configuration schemas, plugin ABI and license
terms are all subject to change.

## What Open Record aims to be

A native, cross-platform streaming and recording application written in Rust
with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) for the
user interface. The design goals are:

- **Native by default.** No Electron, no Tauri, no embedded web shell for the
  application UI. GPUI across Windows, Linux (Wayland/X11) and macOS.
- **Professional capture and compositing pipeline.** GPU-first scene compositor,
  shared capture resources across canvases, deterministic frame pacing and
  honest handling of SDR/HDR, color spaces and platform permissions.
- **Professional audio engine.** Real-time mixer with gain, fader, mute, solo,
  pan, metering, buses, sends, routing matrix, independent recording and stream
  tracks, and effect plugin hosting where licensing allows.
- **Reliable recording with smart recovery.** Crash-resistant segmented or
  fragmented recording, durable recovery journal, keyframe-aligned checkpoints,
  configurable replay buffer and a startup recovery scanner. Never blindly
  truncates arbitrary bytes.
- **Multistream to configured destinations.** Twitch, YouTube, TikTok,
  Instagram, Kick and custom RTMP/RTMPS/SRT/WHIP endpoints, with per-destination
  encoder profiles, OAuth/PKCE where supported and bounded reconnect. Real
  platform tests require authorized accounts and are tracked separately.
- **Independent canvas modes.** PC-only, mobile-only, dual canvas, custom
  aspect ratios (16:9, 9:16, 1:1, 4:5, ultrawide, custom), with shared capture
  resources and independent layout/encoding per canvas.
- **Native production workspace.** Preview-dominant layout, scene/source tree,
  dockable audio mixer, compact destination list and bottom transport controls.
  All advanced configuration lives in Settings; the production view stays
  minimal.
- **Global chat.** Unified chat view across providers (authorized APIs only),
  per-message platform badge, filters, bounded history, destination selector
  for outgoing messages and a native on-stream widget editor.
- **Plugin architecture and marketplace.** Versioned manifest, capability
  model, signed packages, sandboxed control-plane extensions (WASM candidate)
  and isolated native processes for performance-critical plugins.

## Repository layout

```text
/
├── apps/
│   └── desktop/              # GPUI application shell (composition root)
├── crates/
│   ├── domain/               # Pure domain entities and use cases
│   ├── application/          # Application services and orchestration
│   ├── media-core/           # Media clock, formats, frame ownership
│   ├── capture/              # Platform capture adapters
│   ├── compositor/           # GPU scene compositor
│   ├── audio/                # Real-time audio engine and mixer
│   ├── encoding/             # Encoder abstraction and bindings
│   ├── muxing/               # Container muxing (MP4/fMP4, MKV, WebM, MOV)
│   ├── streaming/            # RTMP/RTMPS/SRT/WHIP and destinations
│   ├── recovery/             # Durable recovery journal and repair
│   ├── storage/              # Settings, credential store, library
│   ├── plugins/              # Plugin host, manifest and SDK surface
│   ├── platform/             # OS integration (dialogs, notifications, perms)
│   ├── ui/                   # GPUI views, widgets, themes, design tokens
│   └── telemetry/            # Structured tracing, metrics, crash reports
├── tests/                    # Integration and end-to-end harness
├── benches/                  # Benchmark suites (Criterion)
├── docs/
│   ├── adr/                  # Architecture Decision Records
│   ├── progress.md           # Per-task evidence log
│   └── benchmarks.md         # Methodology and raw results
├── .github/                  # Templates and workflows (placeholder)
├── CODE_OF_CONDUCT.md
├── CONTRIBUTING.md
├── SECURITY.md
├── CHANGELOG.md
├── NOTICE
├── AUTHORS
├── LICENSE                   # Source Available draft, pending owner approval
├── TASK.md                   # Master development checklist
└── README.md
```

See [docs/adr/0003-cargo-workspace-layout.md](docs/adr/0003-cargo-workspace-layout.md)
for the rationale.

## Supported platforms

First-class targets:

| OS       | Status     | Notes                                                  |
|----------|------------|--------------------------------------------------------|
| Windows  | planned    | WGC/DXGI capture, WASAPI audio, NVENC/AMF/QSV encoders |
| Linux    | planned    | PipeWire + xdg-desktop-portal (Wayland), X11 fallback  |
| macOS    | planned    | ScreenCaptureKit, CoreAudio, VideoToolbox              |

Platform-specific limitations (protected content, portals, driver
requirements) will be documented explicitly as they are discovered. See
[`docs/adr`](docs/adr) for platform decisions.

## Building

The Rust workspace is wired up but no crate ships functional features yet.
With a current stable Rust toolchain installed:

```sh
cargo check --workspace
```

Build commands for the desktop app will appear once the GPUI shell is
runnable. See [`docs/progress.md`](docs/progress.md) for the latest state.

## Progress

![Progress treemap of TASK.md: one tile per section, sized by its checklist items and coloured by the share checked](docs/progress/treemap.svg)

One tile per [`TASK.md`](TASK.md) section, sized by its checklist items (sub-items included) and coloured by the share checked; regenerated with `cargo run -p xtask -- treemap`.

## Roadmap

The authoritative roadmap is [`TASK.md`](TASK.md). It is a dependency-ordered
checklist. Every item is a requirement; nothing is implemented until its box
is checked with evidence in `docs/progress.md`.

High-level sequencing:

1. Repository, governance and license foundation.
2. Research, ADRs and Cargo workspace.
3. Native platform foundation (GPUI shell, settings, localization).
4. Capture, GPU compositor and frame pacing.
5. Scenes, sources and multi-canvas.
6. Professional audio engine.
7. Encoding and media output.
8. Recording and Smart Recovery.
9. Multistream and accounts.
10. Global chat and widgets.
11. GPUI design system and workspace.
12. Plugin architecture and marketplace.
13. Performance, reliability and security hardening.
14. Testing, CI/CD and packaging.
15. Benchmarks against a specified OBS version.
16. Documentation and release readiness.

## Contributing

Open Record is a Source Available project. The license is a working draft
awaiting owner and legal approval. Please read:

- [CONTRIBUTING.md](CONTRIBUTING.md)
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- [SECURITY.md](SECURITY.md) for coordinated vulnerability disclosure
- [LICENSE](LICENSE) (draft)
- [NOTICE](NOTICE) for third-party attribution requirements

By submitting a pull request you agree that your contribution may be
re-licensed under the final approved license. A CLA may be adopted before the
first alpha release.

## Security

Please do not open public issues for suspected vulnerabilities. Use the
private process described in [SECURITY.md](SECURITY.md).

## License

Open Record is distributed under a **draft Source Available license**
(see [LICENSE](LICENSE)). This is **not** OSI-approved open source. In short:

- You may use Open Record, including commercially, to record, stream and
  sell the content you produce.
- You may not sell Open Record or modified copies of it.
- You may not use its code, components or core functionality to build a
  competing capture, streaming, mixing or encoding product.
- Redistribution keeps the license, the NOTICE file and attribution.

The license is a draft pending legal review (governing law, CLA and
trademark policy are still open) and is not yet in force.

## Attribution

Open Record builds on and is inspired by work in:

- [Zed / GPUI](https://github.com/zed-industries/zed)
- [OBS Studio](https://github.com/obsproject/obs-studio) (behavioral reference
  only; its GPL-licensed code is not vendored or copied)
- [FFmpeg](https://github.com/FFmpeg/FFmpeg)
- [wgpu](https://github.com/gfx-rs/wgpu)
- [CPAL](https://github.com/RustAudio/cpal)

Third-party dependencies and their licenses will be tracked in
[`NOTICE`](NOTICE) as they are adopted. A full SBOM will accompany releases.
