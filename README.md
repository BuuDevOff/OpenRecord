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
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Open%20Record%201.0-blue" alt="License: Open Record License 1.0" /></a>
  <a href="#platforms"><img src="https://img.shields.io/badge/checked%20on-Windows%2011-blue" alt="Checked on Windows 11" /></a>
  <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.100.1-dea584" alt="Rust 1.100.1" /></a>
</p>

---

Open Record is a native streaming and recording application written in Rust,
with [GPUI](https://github.com/zed-industries/gpui) for the user interface. No
Electron, no Tauri, no web shell.

## Status

**Pre-alpha. Windows only for now, and not yet stable.** Do not rely on it
for recordings you cannot afford to lose. Settings files and interfaces can
still change. The first version for testers is `0.1.0-alpha.1`, on the
[releases page](https://github.com/BuuDevOff/OpenRecord/releases); it is
not code-signed, so Windows warns before it opens the installer.

- The app has been opened and run on **one Windows 11 machine** (NVIDIA RTX
  3090 Ti). Most features below are covered by automated tests, many of them
  headless or with simulated devices; few have been tried by hand in the
  app's window. Each feature says what was and was not checked.
- Linux and macOS are built, linted and tested in CI (the badge above
  says how its last run ended), but the app has never been run on them,
  and capture, audio devices and recording are not wired there.
- This page was checked against the code of commit `bcc56c22` (2026-12-23).
- Evidence for every feature (commits, tests, what was not checked) is in
  [`docs/progress.md`](docs/progress.md). The roadmap is [`TASK.md`](TASK.md):
  a ticked box has evidence, an open box is still a requirement.

How to use what exists today: the [user guide](docs/guide/user-guide.md),
one page per topic: [scenes and sources](docs/guide/user/scenes-and-sources.md),
[audio routing and the mixer](docs/guide/user/audio.md),
[recording and the library](docs/guide/user/recording-and-library.md),
[streaming and multistream](docs/guide/user/streaming.md),
[Instant Delay](docs/guide/instant-delay.md),
[recovery](docs/guide/user/recovery.md),
[themes and appearance](docs/guide/user/appearance.md),
[hotkeys](docs/guide/user/hotkeys.md),
[plugins and the marketplace](docs/guide/user/plugins-and-marketplace.md),
[settings backup and accounts](docs/guide/user/backup-and-accounts.md) and
[other settings](docs/guide/user/other-settings.md).
How the code is organised and how to change it: the
[developer guide](docs/dev/README.md).

## What the app does today

On Windows 11, from a source build. "Tests" means automated tests; "not
tried" means nobody has done it by hand in the app's window yet.

- **Window, tabs and appearance.** A native window with its own title bar
  and the Production, Settings and Marketplace tabs. Dark Glass and Light
  Glass themes with opacity, blur, glow, opaque modes, an interface scale of
  80 to 150 % and a preview quality, all saved. The palette follows the
  system's high-contrast setting and the motion follows its animation
  setting. The interface is in English and French. Seen on screen on
  Windows for the glass shell; the later controls are covered by headless
  tests.
- **Workspace.** Resizable rails and mixer, panels that hide or fold, up to
  8 saved layouts and a preview-only view (Ctrl+Shift+F), saved in
  `workspace.json`. The scenes, channels, mixer, chat, Performance panel and
  library can each open in a window of their own. A second start brings the
  open window forward instead of starting twice. Every Production control is reachable from the keyboard
  and named for screen readers; the shortcuts of the Production tab, the
  scenes rail and the preview can be changed in Settings > Hotkeys, and a
  key can show a scene. Settings can be searched (Ctrl+F).
  Headless tests; no screen reader tried.
- **Scenes and sources.** Scene collections (open, create, duplicate,
  rename, remove, import, export), nested scenes, groups, visibility, lock,
  reorder and undo/redo. Displays, windows, cameras and capture cards,
  images, slideshows, video files, playlists, colors and text are drawn in
  the preview, as are videos read over `http` and `https` (their picture,
  not their sound), web pages through the system's WebView2, a full-screen
  game in front, and a plugin's pictures; audio files and the sound of video
  files are heard. HDR displays and files are brought down to SDR. Items are
  moved, resized, rotated, mirrored and snapped on the PC canvas, or by
  numbers, and the source inspector sets their blend mode, scale filter and
  filters. No camera, no real game, no HDR display and no WebView2 page has
  been tried.
- **Studio mode.** A Preview and a Program side by side, for the PC and the
  Mobile canvas, with Swap and Transition (a cut, a fade, a wipe or a
  stinger, with its duration). Record, Go Live and the virtual camera take
  the Program.
- **Projectors.** The Preview, the Program of a canvas or one scene
  fullscreen on a display you pick, closed with Escape. No real display
  has been tried.
- **Recording.** Record writes MP4, classic MP4, MOV, MKV or WebM (a format
  that does not hold the picture's or the sound's codec is refused) with the
  recovery journal, pause and resume, file splitting by time or size, file
  names from a pattern, chosen audio tracks in AAC, Opus, FLAC or PCM (each
  where the format holds it), a disk space watch with
  an emergency reserve, and an optional copy to classic MP4 after a clean
  stop. It records the active scene, or studio mode's Program, on the
  canvases of Settings > Video, one file per canvas chosen: with an H.264
  encoder (NVENC, or the graphics driver's or Windows' own through Media
  Foundation) at each canvas's size, without one in software AV1, a
  1920×1080 canvas made 640×360. MKV and WebM can be recorded in VP9, at
  1280×720 and 30 fps at most, and every format in AV1 on a GeForce RTX 40
  or later (written, never run on such a card yet). Settings > Output sets the encoder's
  rate, bitrate and keyframes, Settings > Advanced the graphics card and
  the threads of a software encoder. A recording that stops on its own or
  loses a device says so in a notification.
  A 5 s live test of the recorder passed with NVENC; the scene path and a
  second canvas have not been run on hardware.
- **Replay, screenshots and library.** Replay saves the last seconds while
  a recording or stream runs (without an H.264 encoder, while a stream runs);
  Screenshot saves the preview, or the Program in studio mode, as PNG; the
  Library (Ctrl+Shift+L) lists recordings, converts them to classic MP4,
  exports their audio tracks as WAV and deletes them after a question.
- **Recovery.** At start, unless turned off, the app scans the recordings
  folder, lists recordings left by a crash, repairs one to a checked copy on
  request (fragmented MP4, MKV and WebM), and removes an original only after
  a confirmation.
- **Audio.** A real-time engine (WASAPI) with Desktop Audio by default, a
  mixer strip per input, bus and track (fader, mute, solo, pan, trim,
  meters), effect chains (EQ, compressor, limiter, gate, expander, delay,
  reverb, noise suppression) with presets, Aux sends, a routing matrix, a
  patchbay, monitoring on a chosen device, and each device's buffer size in
  Settings > Audio. Settings > Audio also adds microphones, other devices
  and single applications, a WAV sound served on the network and the
  plugins that make sound, delays each one, and gives each channel its own
  mix. Tests with simulated devices; no microphone has been
  opened and no recording with sound has been made from the app's window.
- **Go Live.** Streams the program (the same picture as Record)
  with the routed sound to every enabled destination over RTMP, RTMPS, SRT
  or WHIP, with each channel's status and a Retry per channel. A
  destination streams the canvas its profile names. Settings >
  Destinations keeps the upload speed, checked before Go Live, and an
  optional relay of yours. Tested against local servers only; no real
  platform has been tried.
- **Instant Delay.** A delay of 0 to 20 minutes, one for all channels or
  one each, set before Go Live or changed while the stream runs, with a leak
  guard, kept on disk, in memory or both meanwhile. A slate, your own clips
  or chosen replays can fill the wait. Sources you choose, such as a
  microphone, can stay live, and an emergency action holds everything back.
  Tests only.
- **Chat.** Opening the chat drawer (Ctrl+Shift+C) reads the chat of the
  enabled Twitch destinations, anonymously unless an account is connected,
  with emote pictures and avatars once you turn them on. With a connected account it also writes to Twitch,
  reads and writes YouTube's, and writes to Kick's, which a desktop app
  cannot read. Chat and alert widgets are drawn on the canvases, so
  recordings, streams and the virtual camera show them. Tested against a
  local server.
- **Accounts.** Settings > Accounts connects a platform account to a
  destination once `oauth-providers.json` names an application for that
  platform. No real platform has been tried.
- **Destinations.** A catalog of 23 platforms plus a custom server, and a
  stream profile per destination: its canvas, codec, bitrate, frame rate
  and audio, with an encoder of its own when its canvas's does not make
  them. A stream title, and a category where the platform takes one, is set on
  Twitch, YouTube, Kick and X at Go Live
  once an account is connected (tested on loopback only). Stream
  keys are kept in the operating system's credential store.
- **Virtual camera.** The Virtual camera control of the Production tab
  installs the Windows camera component (one permission prompt); Settings >
  Virtual camera names it and removes it. The camera is fed with
  the studio's Program, or the active scene outside studio mode, while
  another application watches it. The install ran
  on the owner's machine; the camera was seen working in the
  Windows Camera app, and a meeting application, the rename and the removal are still to be checked.
- **Plugins.** Settings > Plugins installs a plugin from one file or from
  its folder, signed by a publisher you trust, shows what it may do first,
  and updates, takes
  back or uninstalls it; it runs as a process of its own with fewer rights,
  or as a WebAssembly component in a sandbox. A plugin's
  pictures or text can be shown in a scene, and its sound heard in the
  mixer.
- **Notifications and shortcuts.** Background events reach Windows'
  notifications while the window is behind, and chosen shortcuts work in the
  background. Tests with fakes; no real notification or global shortcut has
  been tried.
- **Backup, crash logs and safe mode.** Settings > Advanced exports,
  imports and resets the settings. A crash writes a redacted log on this
  computer, and starts that keep failing open Open Record in safe mode.
- **Readouts.** Process and system CPU, GPU, memory and video memory, and
  the free disk space and the lost frames while recording. Settings >
  Advanced reports what this computer offers (GPU adapters, capture APIs,
  encoders).
- **Updates.** Settings > Updates checks the GitHub releases; a development
  build or version `0.0.0` never checks. No update has been offered yet.

### Built, not yet reached by the app

Code with tests that the app does not use yet:

- a plugin registry of Open Record's own: the Marketplace tab browses one
  the user names, and has nothing to browse without it;
- audio effects and destinations made by plugins: the mixer and Go Live
  offer none;
- a folder for repaired copies, a disk reserve of another size, and the
  removal of old crash logs and installers by age: no page offers them.

### Not there yet

- Linux and macOS capture, audio devices, recording and streaming.
- Any stream to a real platform: RTMP, RTMPS, SRT and WHIP were only tried
  against servers on the same computer.
- Arranging sources by hand on the Mobile 9:16 canvas: it shows how the
  scene is laid out there, and records and streams it.
- HDR recordings and streams, the sound of a network video, and
  capturing a game that Windows.Graphics.Capture cannot see.
- Signed installers.

## Screenshots

There is no picture of today's window yet: nobody but the owner has opened
it. The list of the eight to take, how, and the block that goes here are in
[`docs/assets/screenshots`](docs/assets/screenshots/README.md).

Older captures of the glass shell from 2026-12-12 are in
[`docs/design/screenshots`](docs/design/screenshots/README.md); they predate
the current palette and controls.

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

| OS | App run | CI: build, clippy, tests | What the app can do there |
|----|---------|--------------------------|---------------------------|
| Windows 11 | yes, one machine (NVIDIA RTX 3090 Ti) | yes (`windows-latest`) | Everything listed above |
| Linux | no | yes (`ubuntu-latest`) | Builds; no capture, audio devices, recording or streaming wired |
| macOS | no | yes (`macos-latest`) | Builds; no capture, audio devices, recording or streaming wired |

## Build

**Prerequisites**

- Rust through [rustup](https://rustup.rs). [`rust-toolchain.toml`](rust-toolchain.toml)
  pins Rust 1.100.1 (GPUI 0.3.0 needs it) with rustfmt and clippy; rustup
  installs it on the first `cargo` command.
- [CMake](https://cmake.org) 3.16 or later on the `PATH`, which builds the
  bundled Opus encoder.
- Linux only, the system packages CI installs to build GPUI and run the
  tests: `build-essential cmake libfontconfig-dev libwayland-dev libx11-xcb-dev
  libxcb-randr0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev
  pkg-config`. CI also installs `ffmpeg`, used by tests that decode the
  files Open Record writes.
- On Windows, for hardware encoding: an NVIDIA GPU with driver 570 or newer.
  Without one, Record and Go Live use the H.264 encoder an AMD, Intel or
  other driver gives to Windows (not tried on that hardware yet), then the
  software H.264 encoder of Windows, then software AV1, your canvases made
  smaller (1920×1080 becomes 640×360).

**Build the app**

```sh
git clone https://github.com/BuuDevOff/OpenRecord.git
cd OpenRecord
cargo build -p openrecord-desktop --release
```

The binary is `openrecord` (`target/release/openrecord.exe` on Windows); run
it with `cargo run -p openrecord-desktop --release`. Use a release build to
record: in a debug build the software AV1 encoder falls behind and loses
frames. Nothing was built or run for this version of the page.

Settings, destinations, scenes, the audio routing and the workspace layout
are versioned JSON files in `%LOCALAPPDATA%\OpenRecord` on Windows
(`~/Library/Application Support/OpenRecord` on macOS, `~/.config/openrecord`
on Linux), or in the folder named by `OPENRECORD_CONFIG_DIR`. Stream keys are
not stored in these files. Recordings go to `Open Record` in your Videos
folder unless Settings > Recording names another.

**Checks.** CI runs, on Windows, Linux and macOS:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run -p xtask --locked -- check-architecture
cargo test --workspace --locked --no-fail-fast   # in four groups of crates
```

and `cargo deny check` and `cargo audit` in a workflow of their own
([cargo-deny](https://github.com/EmbarkStudios/cargo-deny),
[cargo-audit](https://github.com/rustsec/rustsec)). The
[developer guide](docs/dev/building-and-testing.md) explains the tests that need
hardware and are left out of CI.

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
- **Quality of the software encoder (not the app):** against x264 as OBS
  sets it, at equal bitrates on two synthetic clips, rav1e scores higher on
  scrolling text, and 1 to 2 VMAF points lower on hard motion from 3 Mb/s up
  ([table](docs/benchmarks.md#quality-at-equal-bitrates-adr-0326)).

- **Beside OBS Studio 32.2.2**, same clip, encoder and bitrate, 1080p60
  recording, 4 short runs each on a computer in use: Open Record shows its
  window in 0.33 s (OBS 1.27 s) and records with 175 MiB of memory (OBS
  242 MiB). While recording, Open Record takes about 9 % of a core and OBS
  12 %, with ranges that overlap (3 and 5 runs, counted in cycles). OBS uses
  less video memory. Open Record repeats 1 or 2 pictures of about 2870 and
  OBS 2, over 3 and 2 runs
  ([every figure and its limits](docs/benchmarks/obs-2026-12-24/README.md)).

The runs against the pinned OBS version are still to be made
([the owner's runs](docs/benchmarks.md#the-owners-runs-adr-0326)).
What was tried on which system and hardware is in the
[support matrix](docs/testing/support-matrix.md).

## Architecture

Hexagonal (ports and adapters), in one Cargo workspace:

- `crates/domain` holds the pure model (no I/O, no platform APIs) and
  `crates/application` the services and the ports they need.
- Adapter crates implement those ports: capture, compositor, encoding, NVENC,
  muxing, audio, streaming, recovery, storage, platform, updates, plugins,
  virtual camera.
- `crates/ui` is the only crate that uses GPUI; `apps/desktop` is the
  composition root that wires adapters into the app.

`cargo run -p xtask -- check-architecture` enforces these rules in CI. See
[ADR-0002](docs/adr/0002-hexagonal-architecture.md),
[ADR-0003](docs/adr/0003-cargo-workspace-layout.md),
[`docs/architecture/threading.md`](docs/architecture/threading.md), the
[developer guide](docs/dev/README.md) and the
[ADR index](docs/adr/README.md), which gives each decision's status.

```text
/
├── apps/desktop/                  # The app (binary `openrecord`), composition root
├── crates/
│   ├── domain/                    # Pure domain model
│   ├── application/               # Services and ports
│   ├── media-core/                # Media clock, timestamps, formats, frames
│   ├── gpu/                       # Shared Direct3D 11 device and texture pools
│   ├── capture/                   # Display, window, camera and file capture (Windows)
│   ├── compositor/                # CPU and Direct3D 11 compositors, text, filters
│   ├── encoding/                  # Encoder port, Media Foundation H.264 and rav1e (software AV1)
│   ├── nvenc/                     # NVENC H.264 and HEVC
│   ├── muxing/                    # MP4, fragmented MP4, MOV, Matroska and WebM writers
│   ├── audio/                     # Real-time audio engine, routing graph and effects
│   ├── audio-devices/             # WASAPI devices
│   ├── audio-codecs/              # Media Foundation AAC, Opus, FLAC and PCM
│   ├── streaming/                 # RTMP/RTMPS, SRT and WHIP clients, fan-out and chat
│   ├── recovery/                  # Recovery scanner, repair and validation
│   ├── storage/                   # Settings files and credential store
│   ├── updates/                   # Update check, plugin registry, OAuth and platform APIs
│   ├── platform/                  # OS integration and resource monitor
│   ├── plugins/                   # Plugin packages, trust, process and sandbox hosts
│   ├── virtual-camera/            # Virtual camera backends
│   ├── virtual-camera-source/     # Windows camera media source DLL
│   ├── ui/                        # GPUI views, components and themes
│   └── telemetry/                 # Metrics, crash logs and log redaction
├── tests/                         # Workspace integration tests
├── xtask/                         # Architecture check, progress treemap, camera component build
├── templates/plugins/             # One starting project per kind of plugin
├── tools/                         # Release, benchmark, licensing and GitHub scripts
├── docs/                          # Guides, ADRs, progress log, benchmarks, design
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

You keep the copyright in what you contribute, and license it under the
same terms as the rest of the project.

### Contributors

<a href="https://github.com/BuuDevOff/OpenRecord/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=BuuDevOff/OpenRecord" alt="Contributors to Open Record" />
</a>

## Security

Please do not open public issues for suspected vulnerabilities. Use the
private process described in [SECURITY.md](SECURITY.md).

## License

The [Open Record License 1.0](LICENSE) is the MIT license with one more
condition: do not resell Open Record.

- You may use, copy, change and share the code, and use parts of it in
  your own products, commercial ones included.
- You may not sell Open Record, a modified copy of it, or a product or
  service whose value comes mainly from it.
- What you record and stream is yours: sell it, monetise it.
- Keep the copyright notice and the license. Everyone who wrote a part of
  the code owns that part.

Because it forbids resale, it is not an open source license by the
[Open Source Definition](https://opensource.org/osd): the source is open to
read, change and share, with that one limit.

## Attribution

Open Record builds on [GPUI](https://github.com/zed-industries/gpui)
(Apache-2.0), [windows-rs](https://github.com/microsoft/windows-rs) and
[rav1e](https://github.com/xiph/rav1e). Its NVENC structure layouts are
transcribed from the MIT crate [nvenc](https://github.com/AlsoSylv/nvenc).
[OBS Studio](https://github.com/obsproject/obs-studio) is a behavioral
reference only: none of its GPL-licensed code is copied. Third-party notices
are in [`NOTICE`](NOTICE).
