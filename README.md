<p align="center">
  <a href="https://openrecord.studio"><img src="docs/assets/banner.png" alt="Open Record: go to the website" width="100%" /></a>
</p>

<h3 align="center">Free, open-source recording and streaming software for Windows, written in Rust.</h3>

<p align="center">
  <a href="https://github.com/BuuDevOff/OpenRecord/releases"><img src="https://img.shields.io/github/v/release/BuuDevOff/OpenRecord?include_prereleases&label=release&color=7c3aed" alt="Latest release" /></a>
  <a href="https://github.com/BuuDevOff/OpenRecord/actions/workflows/ci.yml"><img src="https://github.com/BuuDevOff/OpenRecord/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT" /></a>
  <a href="#platforms"><img src="https://img.shields.io/badge/platform-Windows-blue" alt="Platform: Windows" /></a>
  <a href="#status"><img src="https://img.shields.io/badge/status-beta-orange" alt="Status: beta" /></a>
</p>

<p align="center">
  <a href="https://openrecord.studio"><strong>Website</strong></a> |
  <a href="https://github.com/BuuDevOff/OpenRecord/releases"><strong>Download</strong></a> |
  <a href="https://discord.gg/OpenRecord"><strong>Discord</strong></a> |
  <a href="docs/guide/user-guide.md">User guide</a> |
  <a href="docs/benchmarks.md">Benchmarks</a> |
  <a href="docs/guide/plugin-sdk.md">Write a plugin</a> |
  <a href="https://github.com/BuuDevOff/OpenRecord/discussions">Discussions</a>
</p>

<p align="center">
  <a href="https://discord.gg/OpenRecord"><img src="https://img.shields.io/badge/Join_us_on_Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" height="40" alt="Join us on Discord" /></a>
</p>
<p align="center">
  Get help, hear about new versions first, and say what should come next.<br />
  Contributors earn XP there, and there are rewards for everyone.
</p>

![The Production tab: scenes on the left, the PC and Mobile canvases in the middle, the mixer below and three channels on the right](docs/assets/screenshots/production.png)
<sub>Made-up scene and channels. The figures of the bottom bar are typical
values, not a measurement.</sub>

Open Record does the job of OBS Studio, with features built in that usually
take a plugin or a second program. It is a native app: no Electron, no web
interface.

> [!WARNING]
> This is a beta. Several people have used it on different Windows computers, and
> real streams went to YouTube, Twitch and Kick. The [status](#status) says what
> has not been verified. Don't use it for anything you can't record twice.

## What's different

| Feature | What it does |
|---|---|
| **Native Dynamic Delay** | Delay your stream by up to 20 minutes, and change the delay while you are live. No restart, no reconnect. |
| **Native Multistreaming** | Go live on several platforms at once over RTMP, RTMPS, SRT or WHIP. If one channel drops, the others keep running. |
| **Multi-Canvas** | A 16:9 and a 9:16 canvas side by side. Record both, or send each one to different channels. |
| **Built-in Gameplay Clipping** | Save what just happened, up to 20 minutes back, without cutting a long recording. Runs while you record or stream, or all the time if you turn it on, with F8 as a shortcut. |
| **Advanced Audio Routing** | Send any source to any track or bus, with effects on each strip and up to four monitoring devices. |
| **ORPlugin** | Plugins in a single `.orplugin` file: sources, widgets and audio effects. You see what a plugin may do before you allow it, and a warning when nobody checked it. |

### Dynamic delay

Pick a delay from the transport bar, before or during a stream. Each channel
can have its own, and chosen sources such as your microphone can stay live.
[How it works](docs/guide/instant-delay.md)

<img src="docs/assets/screenshots/instant-delay.png" width="640" alt="The Instant Delay panel, with a slider, a field, five buttons from Off to 300 seconds, and the choice of all channels or one at a time" />

### Audio routing

Keep your game, microphone and voice chat on separate tracks while the stream
gets the full mix. There is a matrix for quick changes and a patchbay for
bigger setups. [Audio guide](docs/guide/user/audio.md)

<img src="docs/assets/screenshots/audio-routing.png" width="528" alt="The routing matrix: four sources in rows, four recorded tracks in columns" />

## Performance

Recording 1080p60 with NVENC, next to OBS Studio 32.2.2 on the same computer
(RTX 3090 Ti). Lower is better.

<!-- generated:obs-summary -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmarks/obs-summary-dark.svg" />
    <img src="docs/assets/benchmarks/obs-summary-light.svg" width="640" alt="Open Record against OBS Studio 32.2.2, 1080p60 recording: processor 9.2 % against 12.1 %; memory (working set) 169 MiB against 243 MiB; video memory 234 MiB against 174 MiB; launch to window shown 325 ms against 1272 ms." />
  </picture>
</p>
<!-- end:obs-summary -->

OBS uses less video memory, and the processor results overlap. These are a few
short runs of an early build; games and streaming were not compared.
[All results and how to reproduce them](docs/benchmarks.md)

## Status

**Available** means it is in the current release. The last column says how far
it has been checked.

| Feature | Status | Checked with |
|---|---|---|
| Recording to MP4, MOV, MKV and WebM | Available | Real recordings with NVENC, on GeForce RTX cards of the 30, 40 and 50 series |
| Scenes, sources, filters, studio mode | Available | Displays, images, text, a webcam and four full-screen games; no capture card yet |
| PC and Mobile canvases, each arranged on its own | Available | Automated tests; both canvases recorded, each with its own arrangement, on a virtual screen |
| Clipping (Replay) while recording or streaming | Available | Automated tests |
| Clipping with F8, and without recording or streaming | Available | Clips saved with NVENC, F8 pressed over a full-screen window; clips of FiveM and Counter-Strike 2 saved by the owner; the game's frame rate not measured |
| Mixer, routing, effects, multitrack | Available | Simulated devices; a real microphone, and six tracks opened in DaVinci Resolve |
| Streaming | Available | Real streams to YouTube, Twitch and Kick |
| Multistreaming | Available | Local servers; not several platforms at once |
| Adding a Twitch, YouTube or Kick channel by signing in | Available | Real accounts |
| Dynamic delay | Available | A real stream to YouTube; a different delay for each channel, automated tests only |
| Plugins for sources, widgets and audio effects | Available | Automated tests; a made-up plugin installed from the Marketplace |
| Plugins that filter a camera or an image | Available | Automated tests with a real plugin process; displays, windows and games are not filtered yet |
| Virtual camera | Available | Windows Camera app, Discord, a browser |
| Recovery of interrupted recordings | Available | Automated tests |
| AV1 on GeForce RTX 40 and later | Available, and the default for recordings while neither a stream nor the clips run | One recording of 5 minutes on an RTX 4090; its playback was not checked |
| Marketplace with the plugins accepted on [the site](https://openrecord.studio/plugins/), and the `or` command | Available | The site's signed list, with its first plugin, [Viewer counter](https://github.com/BuuDevOff/openrecord-viewer-counter) |
| Scenes and settings from OBS Studio, scenes from Streamlabs, clips from Medal | Available | Automated tests; no real Streamlabs or Medal files |
| Plugins for destinations | Available | Automated tests with a real plugin process; no stream sent on by a plugin yet |
| Linux and macOS | To try | Recorded a screen with its sound on virtual machines; no desktop someone uses yet |

The [roadmap](TASK.md) has the full list, and the
[support matrix](docs/testing/support-matrix.md) says what ran on which
hardware.

## Install

1. Download the `setup.exe` from the
   [releases page](https://github.com/BuuDevOff/OpenRecord/releases).
2. Run it. Windows asks for your permission once. The virtual camera is
   installed too, unless you turn it off.
3. The app is not code-signed yet, so Windows shows a warning. Choose
   **More info**, then **Run anyway**.
   ([Code signing policy](docs/code-signing-policy.md))

The beta opens only if you agree to send its crash and error reports and its
statistics. Nothing is sent before you say yes, and never what you
record or stream. [The full list](docs/telemetry.md) says what they hold. Stable
versions will leave the choice.

There is also a portable `.zip`. Open Record asks at startup when a new
version is out.

### Platforms

| System | State |
|---|---|
| Windows 11 | Supported. NVIDIA cards use NVENC (driver 570 or later). AMD and Intel encoders are used through Windows: H.264 was tried on one AMD chip. On the Intel computers that sent a report, the processor encoded instead. |
| Windows 10 | Not verified. One error report shows the app starting there, not a finished recording. |
| Linux (x86-64) | To try, since 0.9.0-alpha.4. Recorded, played, cut and streamed to a local server on a virtual X11 screen with NVENC; recorded and played with software AV1. No GNOME, KDE or native AMD or Intel driver was used. |
| macOS (Apple silicon) | To try, since 0.9.0-alpha.4. macOS 13 or later, 14.4 for the computer's sound. Recorded, played, cut and streamed to a local server on a virtual Mac, never on a physical one. No virtual camera. |

## Build

You need [Rust](https://rustup.rs) and [CMake](https://cmake.org) 3.16 or
later. rustup installs the right Rust version by itself.

```sh
git clone https://github.com/BuuDevOff/OpenRecord.git
cd OpenRecord
cargo run -p openrecord-desktop --release
```

Linux packages, tests and troubleshooting are in the
[developer guide](docs/dev/building-and-testing.md).

## Contributing

Come and talk about it on [Discord](https://discord.gg/OpenRecord): what you
contribute earns you XP there.

Bug reports from real setups help most right now, above all AMD and Intel
graphics cards, microphones, cameras and real streaming platforms. Open an
[issue](https://github.com/BuuDevOff/OpenRecord/issues), or read
[CONTRIBUTING.md](CONTRIBUTING.md) to work on the code.

<a href="https://github.com/BuuDevOff/OpenRecord/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=BuuDevOff/OpenRecord" alt="Contributors to Open Record" />
</a>

<details>
<summary>How the code is organised, and progress by area</summary>

<br/>

One Cargo workspace, with ports and adapters: `crates/domain` and
`crates/application` hold the logic, the other crates talk to the system, and
`crates/ui` is the only one that uses [GPUI](https://github.com/zed-industries/gpui).
See the [architecture page](docs/dev/architecture.md).

![One tile per section of the roadmap, coloured by the share done](docs/progress/treemap.svg)

</details>

Found a security problem? Report it privately, as [SECURITY.md](SECURITY.md)
explains.

## Code signing policy

The Windows files are not signed yet. Once the project is accepted: free code
signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org). What is signed, by whom, and what
the app sends are in the [code signing policy](docs/code-signing-policy.md).

## License

[MIT](LICENSE). You can use, change, share and sell Open Record, including in
closed-source products, as long as you keep the copyright notice. Contributors
keep the copyright of their code. Your recordings and streams are yours.

Open Record is built on [GPUI](https://github.com/zed-industries/gpui),
[windows-rs](https://github.com/microsoft/windows-rs) and
[rav1e](https://github.com/xiph/rav1e). It contains no OBS Studio code.
Third-party notices are in [NOTICE](NOTICE).
