# Architecture

Part of the [developer guide](README.md). How the workspace is cut into
crates, how they talk, where the app is assembled, and the steps to add
a source kind, an output or a setting.

## Contents

1. [Crates and layers](#crates-and-layers)
2. [Ports and adapters](#ports-and-adapters)
3. [The composition root](#the-composition-root)
4. [How to add a source kind](#how-to-add-a-source-kind)
5. [How to add an output](#how-to-add-an-output)
6. [How to add a setting](#how-to-add-a-setting)
7. [User-facing strings](#user-facing-strings)

## Crates and layers

Open Record is hexagonal
([ADR-0002](../adr/0002-hexagonal-architecture.md)) in one Cargo workspace
([ADR-0003](../adr/0003-cargo-workspace-layout.md)). Every crate belongs
to one layer, declared in `CRATE_LAYERS` in `xtask/src/architecture.rs`:

| Layer | Crates | May depend on |
| --- | --- | --- |
| Domain | `openrecord-domain` | media-core; third party: `serde`, `thiserror` only |
| Media core | `openrecord-media-core` | nothing in the workspace; `thiserror` only |
| GPU interop | `openrecord-gpu` | media-core; `thiserror`, `tracing`, `windows` only |
| Plugin kit | `openrecord-plugin-kit` | nothing in the workspace; `serde`, `serde_json`, `thiserror` only ([ADR-0456](../adr/0456-a-small-crate-for-plugins.md)) |
| Application | `openrecord-application` | domain, media-core; `async-trait`, `bytes`, `crossbeam-channel`, `futures`, `thiserror`, `tracing` only |
| Adapter | `audio`, `audio-codecs`, `audio-devices`, `capture`, `compositor`, `encoding`, `nvenc`, `muxing`, `platform`, `plugins`, `plugin-scripts`, `recovery`, `storage`, `streaming`, `telemetry`, `updates`, `virtual-camera`, `virtual-camera-source` (each `openrecord-…`) | domain, media-core, application, gpu, plugin-kit; never another adapter, but for `plugin-scripts`, which reads a plugin's description and settings as `plugins` does (ADR-0454) |
| UI | `openrecord-ui` | domain, media-core, application |
| Composition root | `openrecord-desktop` (`apps/desktop`, binary `openrecord`) | every library crate |
| Integration tests | `openrecord-tests` (`tests/`) | every library crate |
| Tooling | `xtask` | none |

What this means in practice:

- The **domain** is pure: no I/O, no clock, no platform API. Scenes,
  sources, the audio routing document, destinations and the platform
  catalog, studio mode, recording names, the stream delay, plugin
  manifests and the chat model live here.
- **Media core** holds the value types every media crate shares:
  timestamps, the media clock's types, pixel and sample formats, frames.
- **GPU interop** owns the Direct3D 11 device and texture pools that
  capture, the compositor and the encoders share
  ([ADR-0017](../adr/0017-gpu-texture-interop.md)).
- The **application** holds the use cases
  (`crates/application/src/services`) and the ports they need
  (`crates/application/src/ports`). It never names an adapter.
- **Adapters** implement ports with real technology: WASAPI, Media
  Foundation, Windows.Graphics.Capture, DXGI, Direct3D 11, NVENC, rav1e,
  RTMP, the JSON files, the credential store, plugin processes.
- **GPUI** may be used by `openrecord-ui` only
  ([ADR-0004](../adr/0004-gpui-version-pin.md)); dev-dependencies are
  exempt, so other crates' tests can use GPUI's test platform.
- Most library crates forbid `unsafe` code (`#![forbid(unsafe_code)]` in
  their `lib.rs`): the domain, media core, application, interface and
  the adapters that need no system call. `unsafe` is kept to the crates
  that call the operating system or a driver directly (`gpu`, `capture`,
  `encoding`, `nvenc`, `platform`, the audio device and codec crates, the
  virtual camera crates), with a `SAFETY` comment on each `unsafe`
  block saying why it is sound.

`cargo run -p xtask -- check-architecture` fails on any dependency that
breaks these rules; CI runs it. A new crate must be added to
`CRATE_LAYERS` before it passes, which forces the layering decision.

Threads, their priorities and what may block where are described in
[`docs/architecture/threading.md`](../architecture/threading.md); crash
safety in [`docs/architecture/crash-safety.md`](../architecture/crash-safety.md).

## Ports and adapters

A **port** is a trait in `crates/application/src/ports/`, named after
what the application needs, not after a technology: `VideoCapturePort`
(`capture.rs`), `EncodingPort` (`encoding.rs`), `MuxingPort` and
`ContainerWriter` (`muxing.rs`), `PublishTransport` (`streaming.rs`),
`PreferencesStore` (`preferences.rs`), `CredentialStore`
(`destinations.rs`), `PluginHostPort` (`plugin_host.rs`), the audio
engine and device ports, and many more. Most ports come with an
in-memory or "unavailable" implementation in the same module, used by
tests and as the stand-in where a platform has no adapter.

A **service** in `crates/application/src/services/` holds the logic over
those ports: `SceneService`, `StudioService`, `RecorderService`,
`LiveService`, `StreamingService`, `AudioRoutingService`,
`ProgramPreviewService`, `PluginCatalog`, the Instant Delay controller,
and so on. Services take their ports as `Arc<dyn Port>` and are tested
with fakes.

An **adapter** crate implements ports. For example `openrecord-storage`
implements `PreferencesStore` with `JsonPreferencesStore` and
`CredentialStore` with `OsCredentialStore`; `openrecord-streaming`
implements `PublishTransport` with `RtmpTransport`;
`openrecord-plugins` implements `PluginHostPort` with `PackageHost`.

Rules that keep this working:

- **Some ports are frozen**
  ([ADR-0061](../adr/0061-media-pipeline-canvases-scene-compositor-and-output-fan-out.md),
  section 10): existing items of `ports/encoding.rs`, `ports/muxing.rs`
  and `ports/program.rs`, and anything `openrecord-ui` already uses, are
  not changed without the owner's agreement; a change there starts as a
  proposal in an ADR. New items and new fields are added beside them.
- **Prefer additive changes.** A new trait method with a default body or
  a new type keeps every adapter and fake compiling.
- **Update every use in one commit.** When a trait method without a
  default, an enum variant or a catalog key is added, every use in the
  workspace is updated in the same commit, so that each commit builds.
- **Nothing private in messages.** Errors and log lines never carry a
  path, a window title, a device name, a stream key or a token.

## The composition root

`apps/desktop/src/main.rs` builds the app. Its order matters:

1. **Crash logs first.** `lifecycle::crash_logs_first` finds the
   per-user config directory and installs the panic hook that writes
   redacted crash logs there, before anything else can panic
   ([Troubleshooting](troubleshooting.md#crash-logs)).
2. **The elevated camera step.** When Windows relaunches the executable
   to install or remove the virtual camera, `run_setup_step` does that
   one step and exits ([ADR-0033](../adr/0033-virtual-camera-self-install.md)).
3. **Logging**, then `Run::begin` reads the start history and
   `--safe-mode` and decides whether this start is safe
   ([Troubleshooting](troubleshooting.md#safe-mode)).
4. **The services.** It starts from `UiServices::in_memory()`
   (`crates/ui/src/services.rs`), where every port is an in-memory or
   unavailable stand-in, and replaces them with real adapters in small
   `with_…` functions: `with_persistent_destinations`,
   `with_audio_routing`, `with_persistent_preferences`,
   `lifecycle::with_saved_state` (scenes and layout),
   `with_program_preview`, `with_video_devices`, `with_system_ports`,
   and the Record, Go Live, virtual camera, plugin and update wiring.
5. **The window** opens with those services, and at the end `Run::exit`
   settles the start and runs `lifecycle::graceful_exit`, which stops the
   outputs, finishes the files, flushes the journals and releases the
   devices within a budget
   ([ADR-0265](../adr/0265-crash-logs-safe-mode-and-graceful-exit-in-the-app.md)).

Platform-specific wiring is behind `#[cfg(windows)]`, with a twin for
other systems that leaves the stand-in and a sentence for the user.

Each area has a wiring module of its own beside `main.rs`, with a
`*_tests.rs` file of composition tests:

| Module | Wires |
| --- | --- |
| `lifecycle.rs` | crash logs, safe mode, the telemetry consent, the graceful exit |
| `recording.rs`, `recording/` | what Record and Go Live capture, the program pipeline per canvas, files, splitting, remux, replay |
| `sound.rs` | the audio engine and what recordings and streams take from it |
| `preview.rs`, `preview_media.rs` | the program preview's renderer, video files, slideshows and cameras in the previews |
| `recovery.rs` | the recovery scan at start and the recovery report |
| `media.rs` | replay, screenshots and the recording library |
| `instant_delay.rs` | the stream delay on Go Live |
| `studio_wiring.rs` | studio mode and what follows its Program |
| `stats.rs`, `adaptive.rs` | the Stats panel's figures and the opt-in adaptive policy |
| `accounts.rs`, `chat_wiring.rs` | platform sign-in and the chat |
| `plugins.rs` | the plugin host ([Plugins](plugins.md#in-the-app)) |
| `notices.rs`, `settings_backup.rs` | system notifications and background shortcuts; the settings backup and reset |

**Launch stays light.** Nothing wired at launch may probe the GPU, open
a device, start a plugin process or connect to the network: probes and
devices open on a thread of their own when a screen first asks, or when
the user starts something. Each wiring module proves this with a
composition test (for example
`no_playback_device_opens_at_startup_while_nothing_is_monitored` in
`sound_monitor_tests.rs`, `a_launch_with_no_plugin_turned_on_starts_nothing`
in `plugins_tests.rs`, `startup_contacts_no_chat_server_and_opening_the_chat_does`
in `chat_wiring_tests.rs`).

**Built is not reached.** A feature can be finished in its crates and
still not be used by the app: its `UiServices` field may still hold the
stand-in. When you add a port the interface reads, wire it here, or say
in your change that it is not wired and give the lines that would wire
it. [`docs/progress/`](../progress/) holds audits of what the app
reaches per area; check the code, as audits age.

## How to add a source kind

A source kind is a variant of `SourceKind` with its settings. The steps
follow the existing kinds; `Slideshow` and `VideoFile` are recent
examples to copy.

1. **Domain** (`crates/domain/src/source.rs`): add the variant to
   `SourceKind` and to `SourceKindTag` (with its `label` and
   `default_kind`, and its place in `SourceKindTag::ALL`). Add its limits
   to `scene/limits.rs` and its checks to `scene/check.rs`, so a scene
   that holds a bad value is refused. Domain tests cover each limit.
2. **Storage** (`crates/storage/src/scenes/schema.rs`): give the kind its
   JSON form, raise the scene file's `VERSION` (in that file) by one, and
   add the migration from the previous version. Add a test
   that a file of the previous version still reads, and keep the rule
   that a file of a newer version is refused and left untouched.
3. **Application**: if the kind needs a new capability (a decoder, a
   device), add a port for it in `crates/application/src/ports/` with an
   unavailable implementation. Then give the kind an input in
   `services/scene_sources/inputs.rs`: open it off the interface thread,
   return frames on the input's clock, and report a problem sentence
   when it cannot be drawn. The preview and the program canvas that
   Record and Go Live use share these inputs; each takes the new port
   through a `with_…` builder.
4. **Adapter**: implement the port in the adapter crate it belongs to
   (`openrecord-capture` for decoders and devices), with tests that need
   no hardware where possible and `#[ignore = "…"]` tests for the rest.
5. **Interface** (`crates/ui/src/views/production/scenes/`): the Add menu
   lists every `SourceKindTag` already; add the kind's settings to the
   item's menu in `source_settings.rs` (or a module of its own, as
   `slideshow_settings.rs`), with its strings in the catalog.
6. **Composition root**: pass the adapter to the preview and the program
   canvas (`preview_media.rs`, `recording.rs`). Until that is done the
   source shows its "not drawn" sentence, and the documentation must say
   so.

## How to add an output

There are two kinds of output: a **recording container** and a **stream
transport**.

**A container.** `Container` in `ports/muxing.rs` lists the containers,
and `ports/muxing/compatibility.rs` says which codecs each one takes.
Writers live in `crates/muxing` and implement `ContainerWriter`; the
recovery scanner in `crates/recovery` must be able to repair what a new
writer leaves after a crash, with its journal
([ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md),
[ADR-0025](../adr/0025-startup-recovery-scanner-and-repair.md)). A
container offered to the user is a `RecordingContainer`
(`ports/recorder/container.rs`), saved in the preferences and refused by
name when it cannot take the program's codecs. Containers are tested by
decoding the written file with ffprobe in the integration tests
(`tests/tests/`). A new container needs an ADR.

**A stream transport.** `PublishTransport` and `PublishConnection` in
`ports/streaming.rs` are the transport side of the stream service;
`crates/streaming` has `RtmpTransport` (RTMP and RTMPS), `SrtTransport`
and `WhipTransport` (ADR-0312), and `StreamTransports`, which picks one
by the destination's protocol. A transport says which targets and codecs
it can serve (`target_capabilities`) and fails any other without touching
the network. The fan-out, reconnects and per-destination isolation are in the
application's `StreamingService` and need no change for a new transport.
Add it to `StreamTransports`, which `stream_service` in
`apps/desktop/src/main.rs` wires. Network tests run on
127.0.0.1 only (`ffmpeg -listen 1` on Linux CI).

## How to add a setting

Settings that belong to the user are kept in `preferences.json`
(`PreferencesStore`, `crates/application/src/ports/preferences.rs`),
except destinations, scenes, the audio routing, the workspace layout and
a few others that have files of their own.

1. **Type.** Put the value's type and its validation where it belongs:
   the domain for a domain concept, the preferences port module
   otherwise.
2. **Port.** Add a getter and a setter to `PreferencesStore` with default
   bodies (the getter returns `Ok(None)` or the default, the setter an
   error saying it is not kept), so every existing store and fake still
   compiles. `canvas_set` and `file_splitting` are examples.
3. **Storage** (`crates/storage/src/preferences.rs`): add the optional
   field, raise `VERSION` (in that file) by one, and add a test
   that a file of the previous version reads with the new value absent
   and the rest kept, and a fixture of the new version for the upgrade
   tests (`crates/storage/tests/upgrade.rs`, fixtures in
   `crates/storage/tests/fixtures/upgrade/`). A corrupt
   file is set aside and a newer one refused; keep both tests passing.
4. **Interface.** Add the control to its Settings page in
   `crates/ui/src/views/settings/`, read and saved off the interface
   thread as the other pages do, with its strings in the catalog. Each
   page has headless tests that drive it from the keyboard.
5. **Use.** Read the value where it applies: in a service, or in the
   composition root when the adapter needs it at start. A setting that is
   saved but not applied must not be shown as if it were.

## User-facing strings

Strings shown to the user go through the catalog in
`crates/ui/src/locale/`
([ADR-0118](../adr/0118-localization-catalog-and-language-choice.md),
[ADR-0207](../adr/0207-localization-of-the-production-views-and-coverage-by-default.md)):
one `Key` per string in `catalog.rs`, and an English and a French table
per area (`english*.rs`, `french*.rs`). Tests check that every key has
both texts and that French spacing rules hold; `coverage_tests.rs`
checks that views use no literal string. A key another committed file
still uses is never removed. Code, comments and documentation are in
English; French appears only in the French tables.
