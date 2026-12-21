<p align="center">
  <img src="docs/assets/banner.png" alt="Open Record banner" width="100%" />
</p>

<h1 align="center">
  <img src="docs/assets/logo.png" alt="Open Record logo" width="96" height="96" /><br/>
  Open Record
</h1>

<p align="center"><em>Capture without compromise.</em></p>

<p align="center">
  <a href="https://github.com/BuuDevOff/OpenRecord/actions/workflows/ci.yml"><img src="https://github.com/BuuDevOff/OpenRecord/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="https://github.com/BuuDevOff/OpenRecord/actions/workflows/deny.yml"><img src="https://github.com/BuuDevOff/OpenRecord/actions/workflows/deny.yml/badge.svg?branch=main" alt="cargo-deny" /></a>
  <a href="https://github.com/BuuDevOff/OpenRecord/releases"><img src="https://img.shields.io/github/downloads/BuuDevOff/OpenRecord/total" alt="Downloads" /></a>
  <a href="https://github.com/BuuDevOff/OpenRecord/commits/main"><img src="https://img.shields.io/github/commit-activity/t/BuuDevOff/OpenRecord" alt="Commits" /></a>
  <a href="https://github.com/BuuDevOff/OpenRecord/graphs/contributors"><img src="https://img.shields.io/github/contributors/BuuDevOff/OpenRecord" alt="Contributors" /></a>
  <br/>
  <a href="docs/progress.md"><img src="https://img.shields.io/badge/status-pre--alpha-red" alt="Status: pre-alpha" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Source%20Available%20%28draft%29-orange" alt="License: Source Available (draft)" /></a>
  <a href="#platforms"><img src="https://img.shields.io/badge/checked%20on-Windows%2011-blue" alt="Checked on Windows 11" /></a>
  <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.100.1-dea584" alt="Rust 1.100.1" /></a>
</p>

---

Open Record is a native streaming and recording application written in Rust,
with [GPUI](https://github.com/zed-industries/gpui) for the user interface. No
Electron, no Tauri, no web shell.

## Status

**Pre-alpha: usable on Windows for the features below, not yet stable.** The
app opens, arranges scenes, records the screen with its sound to MP4, streams
it to RTMP destinations and recovers recordings left by a crash. Settings files and interfaces can still change, and there
are no releases or installers yet: build from source.
Do not rely on it for recordings you cannot afford to lose.

- The app has been run and checked on **Windows 11 only**. Linux and macOS are
  built and tested in CI, but the app has not been run on them.
- Evidence for every feature (commits, tests, what was and was not checked) is
  in [`docs/progress.md`](docs/progress.md). The roadmap is
  [`TASK.md`](TASK.md): a ticked box has evidence, an open box is still a
  requirement.

## What works today

On Windows 11, from a source build of `main`:

- **Window and tabs.** A native GPUI window with its own title bar: logo,
  pre-alpha label, the Production, Settings and Marketplace tabs and themed
  window buttons.
- **Glass appearance.** Dark Glass and Light Glass themes with window opacity,
  background blur, glow, opaque mode, opaque canvases and an optional pointer
  light, in Settings > Appearance; saved and restored at the next start.
- **Workspace layout.** Resizable rails and mixer (pointer or keyboard),
  panels that hide or fold, the mixer docked under the preview or in the
  right rail, up to 8 saved layouts and a preview-only view
  (Ctrl+Shift+F); kept in `workspace.json`. Checked with headless tests, not
  yet looked at on screen.
- **Keyboard.** Every Production control is a Tab stop with a focus ring and
  tooltips; Ctrl+Shift+R starts or stops a recording; Settings > Hotkeys
  lists the shortcuts.
- **Scenes and sources.** Scene list and source tree with nested scenes,
  groups, visibility and lock, rename, duplicate, reorder, context menus and
  undo/redo; saved to `scenes.json`.
- **Program preview.** The PC canvas draws the active scene's display sources
  (choice of display, cursor on or off), image sources (PNG, JPEG, BMP, GIF or
  WebP from a file dialog; only BMP and PNG tried so far) and color sources,
  drawn with Direct3D 11 (the CPU as fallback), and only while it can be seen.
- **Arranging sources on the canvas.** Click to select, drag to move, eight
  resize handles, snapping with guides, arrow-key nudges, one undo step per
  drag, and Fit, Stretch, Center and Reset in the item menu.
- **Recording to MP4.** The Record button records the primary display at
  30 fps into a fragmented MP4 in the folder chosen in Settings > Recording
  (`Videos\Open Record` by default), with the NVIDIA hardware encoder (NVENC
  H.264, 1920×1080) when an NVIDIA GPU offers it, otherwise software AV1 at
  640×360, and the tracks of the audio routing in AAC beside it (Desktop Audio
  by default). Without sound it still records and says why. The timer beside
  Record pauses and resumes it: the file plays on without a gap. Show in
  folder opens the saved file's folder.
- **Mixer and effects.** One strip per input, bus and track with a fader,
  mute, solo, pan, a stereo meter with peak hold and a clipping indicator;
  the FX button edits the strip's effect chain (EQ, compressor, limiter, gate
  and expander, delay, reverb, noise suppression) with undo, and saves,
  applies and deletes effect presets. Checked with headless tests, not yet
  looked at on screen.
- **Recovery at startup.** The app scans its recordings folder at start; a
  report lists recordings left by a crash, repairs one to a checked copy on
  request, and removes an original only after a confirmation that says when
  the copy is partial. It keeps the whole fragments after a damaged one,
  checks each fragment against its checksum in the journal, repairs Matroska
  and WebM files too, and works from the keyboard.
- **Destinations.** Settings > Destinations adds, edits, switches and removes
  streaming destinations from a catalog of 23 platforms plus a custom server,
  with a masked stream key kept in the operating system's credential store
  (not yet checked against the real store); Production lists them as
  channels.
- **Performance readout.** Process and system CPU, GPU, memory and video
  memory in the transport bar and a Performance panel.
- **Virtual camera status.** The camera control in Production reads the real
  status of the Windows virtual camera (not installed, ready or running).

### Not there yet

- **Going live.** Go Live streams the primary display with the routed sound
  (the Master mix by default) to every enabled destination over RTMP or RTMPS, with each channel's status and a
  Retry for a failed one. Tested against local servers only; no real platform
  has been tried. Recording and streaming at the same time use two captures
  and two encoders.
- **Audio in the app.** Recording with sound is covered by tests with
  simulated devices; no recording with sound has been made from the app's
  window yet, no microphone has been opened, no stream with sound has been sent.
- **Recording the scene.** Record captures the display, not the composed
  scene; no splitting or choice of encoder. Pause is covered by tests and
  has not been pressed in the app's window yet.
- **More sources and canvases.** Window, camera and text sources are not drawn;
  the Mobile 9:16 canvas is empty; no rotation handles.
- **Virtual camera output.** The app installs its component through one
  Windows permission prompt and lets you name the camera (Settings > Virtual
  camera), but this install has never run for real, the release package does
  not ship the component yet, and nothing feeds the camera frames.
- **Linux and macOS.** No display capture or recording there yet.
- Chat, alerts and widgets, plugins and the Marketplace (a placeholder tab),
  replay buffer, screenshots, platform sign-in, releases and installers.

See [`TASK.md`](TASK.md) for the full roadmap.

## Goals

Where Open Record is heading; these are aims, not features of today's build:

- **Native everywhere.** GPUI on Windows, Linux (Wayland and X11) and macOS,
  with no web shell for the application UI.
- **GPU-first capture and compositing**, with capture shared across canvases
  and honest handling of color spaces, SDR/HDR and platform permissions.
- **A real-time audio engine** with mixer strips, buses, a routing matrix and
  separate recording and stream tracks.
- **Reliable recording** that survives crashes through a recovery journal and
  a startup recovery scanner, and never truncates bytes blindly.
- **Multistream** to Twitch, YouTube, TikTok, Instagram, Kick and custom
  RTMP/RTMPS/SRT/WHIP endpoints, with a profile per destination.
- **Independent PC and mobile canvases**, a global chat across platforms, and
  sandboxed plugins with a marketplace.

## Platforms

| OS | App run and checked | CI: build, clippy, tests | Notes |
|----|---------------------|--------------------------|-------|
| Windows 11 | yes (one machine, NVIDIA RTX 3090 Ti) | yes | Display capture (Windows.Graphics.Capture) and NVENC in the app; the app starts WASAPI loopback, AAC recording with sound tested with simulated devices |
| Linux | no | yes (`ubuntu-latest`) | No window opened yet; display capture and recording not wired |
| macOS | no | yes (`macos-latest`) | No window opened yet; display capture and recording not wired |

## Build and run

**Prerequisites**

- Rust through [rustup](https://rustup.rs). [`rust-toolchain.toml`](rust-toolchain.toml)
  pins Rust 1.100.1 (GPUI 0.3.0 needs it) with rustfmt and clippy; rustup
  installs it on the first `cargo` command.
- Linux only, the system packages CI installs to build GPUI and run the tests
  (the app itself has not been run on Linux):
  `build-essential libfontconfig-dev libwayland-dev libx11-xcb-dev
  libxcb-randr0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev
  pkg-config`. CI also installs `ffmpeg`, used by the tests that decode the
  files Open Record writes.
- On Windows, for hardware encoding: an NVIDIA GPU with driver 570 or newer.
  Without one, recording falls back to software AV1.

**Run the app**

```sh
git clone https://github.com/BuuDevOff/OpenRecord.git
cd OpenRecord
cargo run -p openrecord-desktop --release
```

The binary is `openrecord` (`target/release/openrecord.exe` on Windows). Use a
release build: in a debug build the software AV1 encoder falls behind and
loses frames.

Settings, destinations and scenes are versioned JSON files in
`%LOCALAPPDATA%\OpenRecord` on Windows (`~/Library/Application Support/OpenRecord`
on macOS, `~/.config/openrecord` on Linux). Stream keys are not stored in
these files. Recordings go to `Open Record` in your Videos folder.

**Checks** (the same gate as CI; `cargo deny` needs
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny)):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p xtask -- check-architecture
cargo deny check
```

## Measured so far

Recorded in [`docs/progress.md`](docs/progress.md) and
[`docs/benchmarks.md`](docs/benchmarks.md), on one Windows 11 machine with an
NVIDIA RTX 3090 Ti, release builds:

- **The app's recorder:** a 5 s live test of the Record button's recorder
  wrote 150 frames at 30.0 fps, 0 lost, with NVENC H.264 at 1920×1080.
- **GPU pipeline test (not the app):** NVENC H.264 and HEVC encoded a 1080p60
  screen capture at 59.1 to 60.0 fps, 0 frames dropped, encode latency under
  10 ms at p95. The screen was nearly static in the HEVC runs, so HEVC under
  motion is not measured.

No comparison with OBS or any other application has been run.

## Architecture

Hexagonal (ports and adapters), in one Cargo workspace:

- `crates/domain` holds the pure model (no I/O, no platform APIs) and
  `crates/application` the services and the ports they need.
- Adapter crates implement those ports: capture, compositor, encoding, NVENC,
  muxing, audio, streaming, recovery, storage, platform, virtual camera.
- `crates/ui` is the only crate that uses GPUI; `apps/desktop` is the
  composition root that wires adapters into the app.

`cargo run -p xtask -- check-architecture` enforces these rules in CI. See
[ADR-0002](docs/adr/0002-hexagonal-architecture.md),
[ADR-0003](docs/adr/0003-cargo-workspace-layout.md),
[`docs/architecture/threading.md`](docs/architecture/threading.md) and the
[ADR index](docs/adr/README.md). Most ADRs are accepted; ADR-0016, ADR-0023,
ADR-0026 to ADR-0036, ADR-0040, ADR-0041, ADR-0050 to ADR-0053, ADR-0060 to
ADR-0065, ADR-0070 and ADR-0071 are still proposed.

```text
/
├── apps/desktop/                  # The app (binary `openrecord`), composition root
├── crates/
│   ├── domain/                    # Pure domain model
│   ├── application/               # Services and ports
│   ├── media-core/                # Media clock, timestamps, formats, frames
│   ├── gpu/                       # Shared Direct3D 11 device and texture pools
│   ├── capture/                   # Display capture (Windows.Graphics.Capture)
│   ├── compositor/                # CPU and Direct3D 11 compositors
│   ├── encoding/                  # Encoder port and rav1e (software AV1)
│   ├── nvenc/                     # NVENC H.264 and HEVC
│   ├── muxing/                    # MP4, fragmented MP4, MOV, Matroska and WebM writers
│   ├── audio/                     # Real-time audio engine, routing graph and effects
│   ├── audio-devices/             # WASAPI devices
│   ├── audio-codecs/              # Media Foundation AAC
│   ├── streaming/                 # RTMP/RTMPS client and fan-out
│   ├── recovery/                  # Recovery scanner, repair and validation
│   ├── storage/                   # Settings files and credential store
│   ├── updates/                   # Update check (GitHub releases) and installer download
│   ├── platform/                  # OS integration and resource monitor
│   ├── virtual-camera/            # Virtual camera backends
│   ├── virtual-camera-source/     # Windows camera media source DLL
│   ├── ui/                        # GPUI views, components and themes
│   ├── plugins/                   # Placeholder (TASK.md section 12)
│   └── telemetry/                 # Placeholder
├── tests/                         # Workspace integration tests
├── xtask/                         # Architecture check and progress treemap
├── tools/virtual-camera/          # Virtual camera status script and notes (Windows)
├── docs/                          # ADRs, progress log, benchmarks, design
└── TASK.md                        # Roadmap and checklist
```

## Progress

![Progress treemap of TASK.md: one tile per section, sized by its checklist items and coloured by the share checked](docs/progress/treemap.svg)

One tile per [`TASK.md`](TASK.md) section, sized by its checklist items
(sub-items included) and coloured by the share checked; regenerated with
`cargo run -p xtask -- treemap`.

## Contributing

Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md). Commits follow Conventional Commits,
every change records its evidence in [`docs/progress.md`](docs/progress.md),
and "compiles on three OSes" does not count as "works on three OSes".

By submitting a pull request you agree that your contribution may be
re-licensed under the final approved license. A CLA may be adopted before the
first alpha release.

### Contributors

<a href="https://github.com/BuuDevOff/OpenRecord/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=BuuDevOff/OpenRecord" alt="Contributors to Open Record" />
</a>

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

Open Record builds on [GPUI](https://github.com/zed-industries/gpui)
(Apache-2.0), [windows-rs](https://github.com/microsoft/windows-rs) and
[rav1e](https://github.com/xiph/rav1e). Its NVENC structure layouts are
transcribed from the MIT crate [nvenc](https://github.com/AlsoSylv/nvenc).
[OBS Studio](https://github.com/obsproject/obs-studio) is a behavioral
reference only: none of its GPL-licensed code is copied. Third-party notices
are in [`NOTICE`](NOTICE).
