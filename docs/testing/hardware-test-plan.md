# GPU, audio and hardware test plan

Which tests run where, and what each one needs (TASK.md section 14,
ADR-0216). Every test of the workspace falls in one of the kinds below.
CI runs the first four kinds; the others need a machine, a device or a
person, and are run by hand with the command given.

Commands are run from the repository root. `--ignored` runs only the
ignored tests of a target; a test name after it narrows to that test.
Benchmarks and measurements are run in release (`--release`) with
`--nocapture` so that their figures are printed.

| Kind | Where it runs | Run by |
| --- | --- | --- |
| [1. Fakes](#1-fakes-every-system) | every system | CI on Windows, Linux and macOS |
| [2. WARP](#2-direct3d-11-on-warp-windows) | Windows | CI on Windows |
| [3. Windows components](#3-windows-components-without-a-device) | Windows | CI on Windows |
| [4. FFmpeg and ffprobe](#4-ffmpeg-and-ffprobe) | where installed | CI on Linux (required there) |
| [5. GPU vendors](#5-gpu-encoders-nvidia-amd-intel) | NVIDIA GPU | by hand |
| [6. Audio devices](#6-real-audio-devices) | Windows with audio endpoints | by hand |
| [7. Displays, cameras, desktop](#7-displays-cameras-and-the-desktop-session) | interactive Windows session | by hand |
| [8. Long runs and benchmarks](#8-long-runs-soak-and-benchmarks) | any machine, release | by hand |
| [9. Linux and macOS](#9-linux-and-macos) | Linux, macOS | CI on those runners |
| [10. Other outside resources](#10-other-outside-resources) | credential store, WebView2, network | by hand |

## 1. Fakes, every system

Everything not listed in a later section: the domain and application
rules, the adapters over in-memory or temporary files, and the media
pipeline over fake capture, fake encoders and in-process loopback
servers. Nothing opens a device, a window or a connection outside
127.0.0.1.

```sh
cargo test --workspace --no-fail-fast
```

What this covers that is about hardware or failure, and its command:

| What | Command |
| --- | --- |
| Upgrade: every older settings format loads (fixtures written by each version's code) | `cargo test -p openrecord-storage --test upgrade` |
| Upgrade: recovery journals of versions 1 and 2 read and repair | `cargo test -p openrecord-recovery --test upgrade` |
| Recovery fault injection: full disk, lost permission, removed device, power cut, killed process | `cargo test -p openrecord-recovery --test faults --test killed_multitrack --test salvage --test repair --test checksums` |
| Multi-output failure isolation: a stalled, refused, dropped destination does not cost the healthy one or the recording a frame | `cargo test -p openrecord-streaming --test fanout --test live_pipeline --test going_live` |
| Soak, short: recording and two destinations for 15 s, memory and handles bounded | `cargo test -p openrecord-streaming --test soak` |
| Leak, short: 12 start and stop cycles, memory and handles come back | the same command |
| Audio engine over the fake device backend: silence, overload, lost devices, rate changes, hotplug, monitoring latency | `cargo test -p openrecord-audio --test robustness --test hotplug --test monitoring --test engine_fake` |
| Audio real-time paths allocate nothing | `cargo test -p openrecord-audio --test no_alloc --test effects_no_alloc --test sends_no_alloc --test graph_fade_no_alloc --test monitor_output_no_alloc --test node_kinds_no_alloc` |
| CPU compositor, preview effects and transitions | `cargo test -p openrecord-compositor --test cpu_transitions --test cpu_stinger --test preview_effects --test preview_transitions --test scene_effects_pipeline --test studio_program --test program_canvas_transitions` |
| UI rendered headless (GPUI test windows, never on screen) | `cargo test -p openrecord-tests --test ui_render_cost --test ui_mixer_meters` and `cargo test -p openrecord-ui --test headless_smoke` |
| The handle count of the resource monitor | `cargo test -p openrecord-platform --lib resources` |
| Port contracts: the same checks of the destinations, preferences, workspace, audio routing and scene stores and the packet store's medium, against the in-memory adapters and the app's JSON files, ring file and hybrid medium (`tests/contracts`) | `cargo test -p openrecord-application --test contracts_in_memory` and `cargo test -p openrecord-storage --test contracts_storage` |
| Muxer golden files: fragmented MP4, MP4, MOV, Matroska and WebM byte for byte against `crates/muxing/tests/fixtures/golden` (ffprobe reads them where it is installed) | `cargo test -p openrecord-muxing --test golden_media` |
| The NVENC bitstream records and the committed NVENC clips, without a GPU (ffprobe decodes the clips where it is installed, section 4) | `cargo test -p openrecord-tests --test nvenc_records_fmp4 --test hw_codec_fixtures` |

The resource monitor's readings are real on Windows, Linux and macOS;
the soak tests print and skip a reading the system does not give, they
never pass it silently.

## 2. Direct3D 11 on WARP, Windows

WARP is Windows' software rasteriser: it ships with Windows, needs no
GPU and runs on the CI's Windows runner. The targets of this first list
open nothing else:

```sh
cargo test -p openrecord-gpu --test d3d11_bridge --test d3d11_transfers
cargo test -p openrecord-compositor --test d3d11_hdr_parity --test d3d11_full_range --test d3d11_blend --test d3d11_clip_skew --test d3d11_mirror --test d3d11_scale_filter --test d3d11_shrunk_layer --test d3d11_filters --test d3d11_scene_filters --test d3d11_stinger --test d3d11_program_transitions --test d3d11_zero_copy --test d3d11_kept_uploads --test d3d11_recovering_preview --test d3d11_preview_blend --test d3d11_preview_effects --test d3d11_preview_transitions --test kept_filter_copies
```

Six targets run on WARP and also on the default hardware adapter,
when the machine has one. On a computer used for anything else, leave
them to CI:

```sh
cargo test -p openrecord-gpu --test d3d11_device
cargo test -p openrecord-compositor --test d3d11_compositor --test d3d11_parity --test d3d11_preview_parity --test d3d11_transitions --test scene_composer
```

No target passes a frame between two different graphics cards:
`d3d11_bridge` joins two WARP devices.

Unit tests inside the crates create WARP devices too: the device, the
bridge, the HDR formats and device loss in `openrecord-gpu`, the GPU frame
delivery of the capture backend, and the app's program filterer and
program follow-up:

```sh
cargo test -p openrecord-gpu --lib
cargo test -p openrecord-capture --lib gpu_delivery
cargo test -p openrecord-desktop --bin openrecord recording::windows
```

On a machine shared with other work, name the targets and filters as
above rather than running a crate's whole suite.

## 3. Windows components without a device

Windows only, on any Windows machine including CI. Media Foundation's
AAC encoder and decoder, Microsoft's software video encoders and WASAPI's
enumeration (zero endpoints is a valid answer).
`OPENRECORD_REQUIRE_MF=1` makes a missing Media Foundation AAC codec fail
instead of skip.

```sh
cargo test -p openrecord-audio-codecs --test mf_aac_roundtrip
cargo test -p openrecord-tests --test six_track_mf_local --test video_file_source
cargo test -p openrecord-encoding --test mf_video_software
cargo test -p openrecord-encoding --test mf_adapter_choice
cargo test -p openrecord-audio-devices --test wasapi_enumerate
cargo test -p openrecord-virtual-camera-source --test in_process
```

`mf_video_software` decodes what Microsoft's encoders write with ffmpeg:
without ffmpeg and ffprobe on the `PATH` those tests print `SKIPPED` and
pass, and no switch makes them fail. CI installs the two on Linux only.
`video_file_source` reads AV1 and AAC files the workspace writes through
Media Foundation's decoders. `in_process` loads the camera media source
DLL that Cargo builds from the workspace into the test process, without
registering it or creating a camera, and prints `SKIPPED` without Media
Foundation or under a service account; `OPENRECORD_CAMERA_SOURCE_DLL`
names another build of the DLL.

## 4. FFmpeg and ffprobe

These decode what the muxers and the RTMP client write with FFmpeg's
tools, an independent reader. Without the tools they print that the
check was skipped; `OPENRECORD_REQUIRE_FFPROBE=1` and
`OPENRECORD_REQUIRE_FFMPEG=1` make a missing tool fail. CI installs
FFmpeg on Linux and sets both there.

```sh
OPENRECORD_REQUIRE_FFPROBE=1 OPENRECORD_REQUIRE_FFMPEG=1 cargo test -p openrecord-muxing --test playback_ffprobe --test lossless_mkv_ffmpeg --test multitrack_layouts --test replay_buffer --test split_parts
OPENRECORD_REQUIRE_FFPROBE=1 cargo test -p openrecord-audio-codecs --test flac_pcm_ffmpeg
OPENRECORD_REQUIRE_FFMPEG=1 cargo test -p openrecord-streaming --test receiver_e2e
cargo test -p openrecord-recovery --test library
OPENRECORD_REQUIRE_FFPROBE=1 cargo test -p openrecord-tests --test av1_fmp4 --test multitrack_fixture --test multitrack_layouts_recording --test recovery_repair --test recording_pipeline --test hw_codec_fixtures
```

## 5. GPU encoders: NVIDIA, AMD, Intel

**NVIDIA (NVENC)**, Windows with an NVIDIA GPU and driver. The tests
that are not ignored skip on a machine without one; the ignored ones
are run by name.

```sh
cargo test -p openrecord-nvenc --test nvenc_live
cargo test -p openrecord-tests --test nvenc_alloc_live
cargo test --release -p openrecord-tests --test encode_hot_path_bench -- --ignored --nocapture --test-threads=1
cargo test -p openrecord-tests --test nvenc_clips_live -- --ignored
cargo test -p openrecord-desktop --bin openrecord -- --ignored recording::program_live
cargo test -p openrecord-desktop --bin openrecord -- --ignored --nocapture --test-threads=1 recording::canvases_live
```

`nvenc_clips_live` writes the committed NVENC clips
(`tests/fixtures/nvenc`) again and is run only to replace them; the
tests that read them need no GPU (section 1). `recording::program_live`
and `recording::canvases_live` also need an interactive desktop
(section 7), and the second decodes its files with ffmpeg.

**AMD (AMF) and Intel (Quick Sync)**: through Media Foundation's hardware
encoders (`openrecord-encoding`), which the app takes when NVENC is not
there (ADR-0324, ADR-0330). One ignored test opens the card's encoder,
records five seconds of a scene with it and lets a stream join and leave.
The app takes the default card first, so `OPENRECORD_TEST_CARD=amd` (or
`intel`) names the one to try, and the test fails unless that encoder
held. A second one encodes HEVC, which a stream may ask for, and lowers
its bitrate halfway. Both ran on an AMD Radeon integrated in a processor
on 2026-12-28, neither on an Intel GPU:

```sh
OPENRECORD_TEST_CARD=amd cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_the_program
OPENRECORD_TEST_CARD=amd cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_hevc
```

Then one recording in the app on an AMD GPU, with Settings > Output naming
the card's encoder. What waits for an Intel card or an RTX 40 is in
[the hardware checklist](hardware-checklist.md).

**A hardware Direct3D 11 adapter** of any vendor:

```sh
cargo test -p openrecord-platform --test windows_gpu_live -- --ignored
cargo test --release -p openrecord-compositor --test d3d11_measure --test d3d11_preview_measure -- --ignored --nocapture --test-threads=1
```

## 6. Real audio devices

Windows with audio endpoints. Each opens or reads a real device, so a
person runs it knowing what plays or records.

| Needs | Command |
| --- | --- |
| Every endpoint's details (activates an audio client on each) | `cargo test -p openrecord-audio-devices --test wasapi_details_live -- --ignored` |
| The default playback device (opens a render stream) | `cargo test -p openrecord-audio-devices --test wasapi_render_live -- --ignored` |
| The default microphone, and an application playing sound (process loopback) | `cargo test -p openrecord-audio-devices --test wasapi_streams_live -- --ignored` |
| A render endpoint, on which it plays silence (clock drift and memory; 60 s, or as long as `OPENRECORD_AUDIO_LIVE_SECS` says, 3700 for the long session) | `cargo test --release -p openrecord-tests --test wasapi_drift_live -- --ignored --nocapture` |
| An audio endpoint (loopback capture) | `cargo test -p openrecord-tests --test wasapi_loopback_live -- --ignored --nocapture` |
| The primary display and the default render endpoint together | `cargo test -p openrecord-tests --test av_multitrack_pipeline -- --ignored` |

Linux (PipeWire or PulseAudio) and macOS (Core Audio) devices: no test to run by
hand is listed yet. What ran is in the [support matrix](support-matrix.md).

## 7. Displays, cameras and the desktop session

An interactive Windows session (not a service or a locked desktop). These
capture what is on screen, so nothing private should be showing.

```sh
cargo test -p openrecord-capture --test wgc_live --test wgc_gpu_live --test wgc_region_live --test wgc_window --test dxgi_dup_live -- --ignored
cargo test -p openrecord-capture --lib -- --ignored duplication
cargo test -p openrecord-capture --test mf_video_devices_live -- --ignored
cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture
cargo test -p openrecord-tests --test wgc_recording_live -- --ignored
cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1
cargo test --release -p openrecord-tests --test preview_live -- --ignored --nocapture --test-threads=1
cargo test -p openrecord-desktop --bin openrecord -- --ignored recording::live
```

`mf_video_devices_live` lists the machine's cameras and capture cards and
opens the first one's media source; `mf_video_device_capture_live`
streams pictures from it. Linux (X11, PipeWire portal) and macOS
(ScreenCaptureKit) capture: no test to run by hand is listed yet.

Whether a window can be seen, with another raised over it, the display
off and the session locked (`crates/platform/tests/exposure_live.rs`),
is never run by hand: it takes the desktop over and leaves it locked.
`.github/workflows/desktop-session.yml` runs it on a throwaway Windows
machine when the exposure tracker changes, or from the Actions page.

## 8. Long runs, soak and benchmarks

No device: these only take long. Run them in release, one at a time, on
an otherwise quiet machine.

| What | Command |
| --- | --- |
| Soak: recording and two loopback destinations for minutes (`OPENRECORD_SOAK_MINUTES`, 30 by default) | `OPENRECORD_SOAK_MINUTES=30 cargo test --release -p openrecord-streaming --test soak -- --ignored --nocapture recording_and_streaming_stay_bounded_for_minutes` |
| Leak: many start and stop cycles (`OPENRECORD_SOAK_CYCLES`, 500 by default) | `OPENRECORD_SOAK_CYCLES=500 cargo test --release -p openrecord-streaming --test soak -- --ignored --nocapture starting_and_stopping_many_times` |
| Soak: a split recording with sound, its journal and a replay buffer, for simulated minutes (`OPENRECORD_SOAK_SIMULATED_MINUTES`, 240 by default) | `OPENRECORD_SOAK_SIMULATED_MINUTES=240 cargo test --release -p openrecord-tests --test recording_soak -- --ignored --nocapture` |
| Instant Delay in real time, at 20 minutes, for hours (`OPENRECORD_DELAY_SOAK_HOURS`) | `OPENRECORD_DELAY_SOAK_HOURS=2 cargo test --release -p openrecord-storage --test delay_long_session -- --ignored --nocapture` |
| The sound of an hour of video still with its picture (Windows, needs ffmpeg) | `cargo test --release -p openrecord-capture --test sound_of_videos -- --ignored --nocapture` |
| Audio engine, three simulated hours | `cargo test --release -p openrecord-audio --test long_session -- --ignored --nocapture` |
| Audio clock drift, one simulated hour | `cargo test --release -p openrecord-audio --test drift_two_clocks -- --ignored --nocapture` |
| Audio benchmarks | `cargo test --release -p openrecord-audio --test bench_mix --test bench_tracks --test bench_track_paths -- --ignored --nocapture --test-threads=1` |
| Audio encoding benchmarks (Windows, Media Foundation) | `cargo test --release -p openrecord-audio-codecs --test bench_aac --test bench_tracks --test bench_track_encoding --test bench_live_mix -- --ignored --nocapture --test-threads=1` |
| Speed of Microsoft's software VP9, VP8 and H.264 encoders (Windows) | `cargo test -p openrecord-encoding --test mf_vp9_speed --test mf_adapter_choice -- --ignored --nocapture --test-threads=1` |
| Replays at another speed, for a second of 1080p60 (Windows) | `cargo test --release -p openrecord-tests --test instant_delay_cinema -- --ignored --nocapture` |
| A picture and a block of sound to a plugin and back | `cargo test -p openrecord-plugins --test media_speed -- --ignored --nocapture` |
| Compositor filter benchmark | `cargo test --release -p openrecord-compositor --test bench_filters -- --ignored --nocapture` |
| CPU compositor and preview timings | `cargo test --release -p openrecord-compositor --lib -- --ignored --nocapture` |
| The benchmark harness, NVENC and hardware preview included, and the comparison with OBS Studio (one step at a time, [the owner's runs](../benchmarks/protocol.md#the-owners-runs-adr-0326)) | `tools\bench\owner-run.ps1 build`, then `harness`, `app`, `obs`, `report`, `quality` |

The soak and leak tests measure the whole process, so they hold a lock
and run one at a time even when both are selected.

## 9. Linux and macOS

Code under `cfg(target_os = "linux")` or `cfg(target_os = "macos")`,
with its unit tests, compiles and runs only on those systems: in CI on
the Linux and macOS runners, by hand with the same commands there.

```sh
cargo test -p openrecord-platform --lib
cargo test -p openrecord-storage --lib credentials
cargo test -p openrecord-virtual-camera --lib
cargo test -p openrecord-streaming --test rtmps_publish
```

The Linux resource monitor's `/proc` parsing is also tested on every
system with recorded files. What captured, played and encoded there, on virtual
machines, is in the [support matrix](support-matrix.md).

## 10. Other outside resources

| Needs | Command |
| --- | --- |
| The operating system's credential store (writes test entries and removes them); on Windows the `credential-store` workflow runs it on a throwaway machine when that code changes | `cargo test -p openrecord-storage --test os_credential_store_live -- --ignored --test-threads=1` |
| The system's WebView2 runtime (starts it in a process of its own, on a page of the test, without a window) | `cargo test -p openrecord-platform --test browser_source -- --ignored --nocapture` |
| The network (reads the real release list over HTTPS) | `cargo test -p openrecord-updates --lib -- --ignored the_real_list_is_read_over_https` |

## Adding a test

A test that needs anything outside the process and the temporary folder
is `#[ignore]` with a reason saying what it needs, or skips with a
printed note when what it needs is absent and has an
`OPENRECORD_REQUIRE_*` switch to make the absence fail. Add it to the
section of what it needs, with its command.
