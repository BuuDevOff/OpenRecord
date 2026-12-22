# Open Record developer guide

How the code is organised, how to change it, and how changes are checked.
Written against the code of `main` as of 2026-12-22 (commit `47b61e7`).
Read [CONTRIBUTING.md](../../CONTRIBUTING.md) first: it holds the ground
rules (English everywhere, no fabricated results, no OBS code, no secrets
in Git, no history rewriting) and the commit and pull request process.
The [user guide](user-guide.md) says what the app does today.

## Contents

1. [Toolchain and first build](#toolchain-and-first-build)
2. [Crates and layers](#crates-and-layers)
3. [Ports and adapters](#ports-and-adapters)
4. [The composition root](#the-composition-root)
5. [How to add a source kind](#how-to-add-a-source-kind)
6. [How to add an output](#how-to-add-an-output)
7. [How to add a setting](#how-to-add-a-setting)
8. [User-facing strings](#user-facing-strings)
9. [Tests and the gate](#tests-and-the-gate)
10. [The ADR process](#the-adr-process)
11. [Security model](#security-model)
12. [Troubleshooting](#troubleshooting)
13. [API documentation](#api-documentation)

## Toolchain and first build

- [`rust-toolchain.toml`](../../rust-toolchain.toml) pins Rust 1.100.1
  with rustfmt and clippy: GPUI 0.3.0 needs a library API stabilised in
  that release ([ADR-0004](../adr/0004-gpui-version-pin.md)). rustup
  installs it on the first `cargo` command.
- On Linux, install the packages CI installs (listed in the
  [README](../../README.md#build)); `ffmpeg` is needed for the tests that
  decode Open Record's files.
- Build the app with `cargo build -p openrecord-desktop`. A debug build is
  fine for UI work; record with a release build, as the software AV1
  encoder falls behind in debug.
- The Windows virtual camera component is a separate DLL, built by
  `cargo run -p xtask -- camera-source` (see `xtask/src/main.rs` for the
  options). The app runs without it; only the virtual camera needs it.

## Crates and layers

Open Record is hexagonal
([ADR-0002](../adr/0002-hexagonal-architecture.md)) in one Cargo workspace
([ADR-0003](../adr/0003-cargo-workspace-layout.md)). Every crate belongs
to one layer, declared in `xtask/src/architecture.rs`:

| Layer | Crates | May depend on |
|-------|--------|---------------|
| Domain | `openrecord-domain` | media-core; third party: `serde`, `thiserror` only |
| Media core | `openrecord-media-core` | nothing in the workspace; `thiserror` only |
| GPU interop | `openrecord-gpu` | media-core; `thiserror`, `tracing`, `windows` only |
| Application | `openrecord-application` | domain, media-core; `async-trait`, `bytes`, `crossbeam-channel`, `futures`, `thiserror`, `tracing` only |
| Adapter | `audio`, `audio-codecs`, `audio-devices`, `capture`, `compositor`, `encoding`, `nvenc`, `muxing`, `platform`, `plugins`, `recovery`, `storage`, `streaming`, `telemetry`, `updates`, `virtual-camera`, `virtual-camera-source` (each `openrecord-…`) | domain, media-core, application, gpu |
| UI | `openrecord-ui` | domain, media-core, application |
| Composition root | `openrecord-desktop` (`apps/desktop`) | every library crate |
| Integration tests | `openrecord-tests` (`tests/`) | every library crate |
| Tooling | `xtask` | none |

What this means in practice:

- The **domain** is pure: no I/O, no clock, no platform API. Scenes,
  sources, the audio routing document, destinations and the platform
  catalog, studio mode, recordings' names and the chat model live here.
- The **application** holds the use cases (`crates/application/src/services`)
  and the ports they need (`crates/application/src/ports`). It never names
  an adapter.
- **Adapters** implement ports with real technology: WASAPI, Media
  Foundation, Windows.Graphics.Capture, Direct3D 11, NVENC, rav1e, RTMP,
  the JSON files and the credential store.
- **GPUI** may be used by `openrecord-ui` only
  ([ADR-0004](../adr/0004-gpui-version-pin.md)); dev-dependencies are
  exempt, so other crates' tests can use GPUI's test platform.
- `cargo run -p xtask -- check-architecture` fails on any dependency that
  breaks these rules. A new crate must be added to `CRATE_LAYERS` before
  it builds through the check, which forces the layering decision.

Threads, their priorities and what may block where are described in
[`docs/architecture/threading.md`](../architecture/threading.md); crash
safety in [`docs/architecture/crash-safety.md`](../architecture/crash-safety.md).

## Ports and adapters

A **port** is a trait in `crates/application/src/ports/`, named after what
the application needs, not after a technology: `VideoCapturePort`
(`capture.rs`), `EncodingPort` (`encoding.rs`), `MuxingPort` and
`ContainerWriter` (`muxing.rs`), `PublishTransport` (`streaming.rs`),
`PreferencesStore` (`preferences.rs`), `CredentialStore`, the audio engine
and device ports, and many more. Most ports come with an in-memory
or "unavailable" implementation in the same module, used by tests and as
the stand-in where a platform has no adapter.

A **service** in `crates/application/src/services/` holds the logic over
those ports: `SceneService`, `StudioService`, `RecorderService`,
`LiveService`, `StreamingService`, `AudioRoutingService`,
`ProgramPreviewService`, `ProgramCanvas`, and so on. Services take their
ports as `Arc<dyn Port>` and are tested with fakes.

An **adapter** crate implements ports. For example `openrecord-storage`
implements `PreferencesStore` with `JsonPreferencesStore` and
`CredentialStore` with `OsCredentialStore`; `openrecord-streaming`
implements `PublishTransport` with `RtmpTransport`.

Rules that keep this working:

- A port that the UI already uses is treated as frozen: add new items
  (a new trait method with a default body, a new type) instead of
  changing existing ones, so every adapter and fake keeps compiling.
- When a trait method without a default or an enum variant is added,
  every use in the workspace is updated in the same commit.
- Messages that can reach a log never carry a path, a window title, a
  device name, a stream key or a token.

## The composition root

`apps/desktop/src/main.rs` builds the app. It starts from
`UiServices::in_memory()` (`crates/ui/src/services.rs`), where every port
is an in-memory or unavailable stand-in, and replaces them one by one with
real adapters in small `with_…` functions: `with_persistent_destinations`,
`with_audio_routing`, `with_persistent_preferences`,
`with_persistent_workspace`, `with_persistent_scenes`,
`with_program_preview`, `with_video_devices`, `with_system_ports`, and the
Record, Go Live, virtual camera and update wiring. Platform-specific
wiring is behind `#[cfg(windows)]`, with a non-Windows twin that leaves
the stand-in and a sentence for the user.

`apps/desktop/src/recording*` assembles the recording and streaming
pipelines on Windows (capture, canvas, encoder, muxer, audio);
`media.rs`, `recovery.rs`, `sound.rs` and `preview.rs` wire the library,
the startup recovery, the audio engine and the preview renderer.

So a feature can be finished in its crates and still not be **reached by
the app**: its `UiServices` field may still hold the stand-in. When you add
a port the UI reads, say in your change whether `main.rs` wires it, and
give the exact lines when it does not. As of `47b61e7`, for example,
`display_pictures`, `audio_devices` and `notifications` are not set by
`main.rs`. [`docs/progress/ui-status.md`](../progress/ui-status.md) and
[`docs/progress/audio-status.md`](../progress/audio-status.md) audit what
is and is not reached; check the code, as the audits age.

## How to add a source kind

A source kind is a variant of `SourceKind` with its settings. The steps
follow the existing kinds; `Slideshow` and `VideoFile` are the most
recent examples to copy.

1. **Domain** (`crates/domain/src/source.rs`): add the variant to
   `SourceKind` and to `SourceKindTag` (with its `label` and
   `default_kind`, and its place in `SourceKindTag::ALL`). Add its limits
   to `scene/limits.rs` and its checks to `scene/check.rs`, so a scene
   that holds a bad value is refused. Domain tests cover each limit.
2. **Storage** (`crates/storage/src/scenes/schema.rs`): give the kind its
   JSON form, raise the scene file's `VERSION` by one, and add the
   migration step from the previous version. Add a test that a file of the
   previous version still reads, and keep the rule that a file of a newer
   version is refused and left untouched.
3. **Application**: if the kind needs a new capability (a decoder, a
   device), add a port for it in `crates/application/src/ports/` with an
   unavailable implementation. Then give the kind an input in
   `services/scene_sources/inputs.rs`: open it off the UI thread, return
   frames on the input's clock, and report a `State::Problem` sentence
   when it cannot be drawn. The preview (`program_preview`) and the
   program canvas used by Record and Go Live (`program_canvas`) share
   these inputs; each takes the new port through a `with_…` builder.
4. **Adapter**: implement the port in the adapter crate it belongs to
   (`openrecord-capture` for decoders and devices), with tests that need
   no hardware where possible and `#[ignore = "…"]` tests for the rest.
5. **UI** (`crates/ui/src/views/production/scenes/`): the Add menu lists
   every `SourceKindTag` already; add the kind's settings to the item's
   menu in `source_settings.rs` (or a settings module of its own, as
   `slideshow_settings.rs`), with its strings in the catalog.
6. **Composition root**: pass the adapter to the preview and the program
   canvas in `apps/desktop/src/main.rs` and `recording/windows.rs`. Until
   that is done the source shows its "not drawn" sentence, and the
   documentation must say so.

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
(`tests/tests/`). `muxing.rs` is a frozen port: a new container is an
additive change and needs an ADR.

**A stream transport.** `PublishTransport` and `PublishConnection` in
`ports/streaming.rs` are the transport side of the stream service; RTMP
and RTMPS are implemented by `RtmpTransport` in `crates/streaming`. A
transport says which targets it can serve (`target_capabilities`) and
fails an unsupported one with `StreamFailure::UnsupportedProtocol` without
touching the network, which is what SRT and WHIP targets get today. The
fan-out, reconnects and per-destination isolation are in the
application's `StreamingService` and need no change for a new transport.
Wire it in `go_live` in `apps/desktop/src/main.rs`. Network tests run on
loopback only (`ffmpeg -listen 1` on Linux CI, see below).

## How to add a setting

Settings that belong to the user are kept in `preferences.json`
(`PreferencesStore`, `crates/application/src/ports/preferences.rs`),
except destinations, scenes, the audio routing, the workspace layout and
the upload settings, which have files of their own.

1. **Type.** Put the value's type and its validation (`is_valid`) where
   it belongs: the domain for a domain concept, the preferences port
   module otherwise.
2. **Port.** Add a getter and a setter to `PreferencesStore` with default
   bodies (the getter returns `Ok(None)` or the default, the setter an
   error saying it is not kept), so every existing store and fake still
   compiles. `canvas_set` and `file_splitting` are examples.
3. **Storage** (`crates/storage/src/preferences.rs`): add the optional
   field, raise `VERSION` (16 at the time of writing), and add a test that
   a file of the previous version reads with the new value absent and the
   rest kept. A corrupt file is set aside and a newer one refused; keep
   both tests passing.
4. **UI.** Add the control to its Settings page in
   `crates/ui/src/views/settings/`, read and saved off the UI thread as
   the other pages do, with its strings in the catalog. Each page has
   headless tests that drive it from the keyboard.
5. **Use.** Read the value where it applies: in a service, or in the
   composition root when the adapter needs it at start. A setting that is
   saved but not applied must not be shown as if it were.

## User-facing strings

Strings shown to the user go through the catalog in
`crates/ui/src/locale/` ([ADR-0118](../adr/0118-localization-catalog-and-language-choice.md)):
one `Key` per string in `catalog.rs`, and an English and a French table
per area (`english*.rs`, `french*.rs`). Tests check that every key has
both texts and that French spacing rules hold;
`coverage_tests.rs` checks that the views it lists use no literal string.
Much of the Production tab is still literal English: new code should use
the catalog. The locale files are shared by many changes at once, so keep
edits to them small and commit them quickly.

## Tests and the gate

**The gate.** CI ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml))
runs on Windows, Linux and macOS:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p xtask --locked -- check-architecture
cargo test --workspace --no-fail-fast
```

and [`deny.yml`](../../.github/workflows/deny.yml) runs `cargo deny check`
(licences, advisories, sources). Clippy warnings are errors. A change is
done when the gate passes and its evidence is written down.

**Kinds of tests.**

- **Unit tests** in each crate, next to the code (`#[cfg(test)]`
  modules, often in a `*_tests.rs` file beside it).
- **Headless UI tests** in `openrecord-ui`
  ([ADR-0040](../adr/0040-headless-ui-test-harness.md)): GPUI's
  `TestAppContext` and `VisualTestContext`, enabled by GPUI's
  `test-support` feature as a dev-dependency. No real window opens. The
  `render-probe` feature counts renders and allocations for the
  render-cost tests. These tests check layout, keyboard paths, accessible
  names and what reaches the services; they do not show what the screen
  looks like.
- **Integration tests** in `tests/tests/`: whole pipelines, containers
  decoded by ffprobe, recovery after faults, RTMP against a local
  receiver.
- **Hardware and long tests** are marked `#[ignore = "<why and how to
  run>"]`: live capture of the desktop, NVENC, WASAPI devices, writes to
  the real credential store, benchmarks. They never run in CI. Run one by
  name, in release when its reason says so:
  `cargo test --release -p <crate> --test <file> -- --ignored --nocapture`.
- **Direct3D 11 tests** that need no particular GPU use the WARP software
  adapter (`AdapterPreference::Warp` in `openrecord-gpu`), so they run on
  any Windows machine and in CI.

**Environment variables used by tests.**

| Variable | Effect |
|----------|--------|
| `OPENRECORD_REQUIRE_FFPROBE=1` | Container tests fail instead of skipping when ffprobe is missing (set on Linux CI). |
| `OPENRECORD_REQUIRE_FFMPEG=1` | RTMP receiver tests fail instead of skipping when ffmpeg is missing (set on Linux CI). |
| `OPENRECORD_REQUIRE_MF=1` | Media Foundation tests fail instead of skipping where Media Foundation is missing. |
| `OPENRECORD_KEEP_MEDIA` | Keep the media files some tests write, for a look afterwards. |

Benchmarks and soak tests read more variables (`OPENRECORD_BENCH_*`,
`OPENRECORD_SOAK_*`); each is documented in its test module.

**Evidence.** A feature is recorded in
[`docs/progress.md`](../progress.md) with its commits, the tests that
cover it, the platform and what was not verified. Measurements go to
[`docs/benchmarks.md`](../benchmarks.md) with their method. "Compiles"
is not "works", and a figure is never written without a run behind it.
Tests that need a person or hardware are listed in
[`docs/testing/hardware-test-plan.md`](../testing/hardware-test-plan.md).

## The ADR process

Architecture decisions are recorded in [`docs/adr/`](../adr/README.md).

1. Copy [`0000-adr-template.md`](../adr/0000-adr-template.md) to
   `NNNN-short-title.md` with the next free number (check the index and
   open pull requests, as numbers are sometimes reserved for work in
   progress).
2. Fill in the context, the decision, the options considered with their
   licences, the consequences and what is not done. Status: **proposed**.
3. Add its row to the index in [`docs/adr/README.md`](../adr/README.md), in
   numeric order.
4. Reference the ADR in the code and the commits that implement it.
5. The owner accepts it. An accepted ADR is not rewritten: a later ADR
   amends or supersedes it, and the earlier one points to it.

Write an ADR for a new port or adapter, a file format or version change,
a dependency, a threading or durability choice, or anything a later
change would need to know the reason for.

## Security model

- **Secrets.** Stream keys, SRT passphrases and relay keys are kept in
  the operating system's credential store (`OsCredentialStore`,
  [ADR-0014](../adr/0014-destinations-platform-catalog-and-credential-storage.md),
  [ADR-0085](../adr/0085-srt-passphrase-credential-kind.md)), never in
  the JSON files, the logs or the clipboard. A destination list kept in
  memory never writes keys to the system store.
- **Files.** Settings files are versioned and written atomically; a
  corrupt file is moved aside, a newer one is refused and left as it was.
  Recordings are written with a checksummed recovery journal
  ([ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md)),
  and repairs only ever write copies.
- **Logs.** Log lines carry keys and counts, never a user path (which
  holds the account name), a window title, a device name, a stream key or
  a token. Nothing is sent anywhere: there is no telemetry.
- **Network.** RTMPS for destinations that offer it; the update check
  reads the GitHub releases; the OAuth service (not in the app yet)
  accepts plain HTTP only on loopback addresses
  ([ADR-0189](../adr/0189-oauth-sign-in-with-pkce-and-a-loopback-redirect.md)).
- **Elevation.** The app asks for administrator rights only to install
  or remove the virtual camera, through one Windows prompt; the elevated
  process does that step and exits
  ([ADR-0033](../adr/0033-virtual-camera-self-install.md)).
- **Plugins.** The plugin manifest, capability gate and process host are
  designed and partly written
  ([ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md),
  [ADR-0086](../adr/0086-plugin-manifest-file-and-capability-gate.md));
  no plugin can be loaded by the app yet.

Report vulnerabilities privately as [SECURITY.md](../../SECURITY.md) says.

## Troubleshooting

- **`rustc` too old or unknown features in GPUI.** The pinned toolchain
  was not used: run `rustup show` in the repository, and do not override
  the toolchain.
- **Linux link errors about xkbcommon, wayland or fontconfig.** Install
  the packages listed in the [README](../../README.md#build).
- **No log output from a release build on Windows.** A release build is a
  windowed program with no console; run a debug build to see the log.
  `RUST_LOG` sets the filter (the default is `info,openrecord=debug`).
- **Settings, scenes or the layout are not kept.** In a debug build,
  `OPENRECORD_UI_DEMO`, `OPENRECORD_UI_START`, `OPENRECORD_UI_THEME` and
  `OPENRECORD_UI_FOCUS` keep the preferences and the layout in memory
  (the demo also keeps destinations and scenes in memory), so that they
  never write over your own. Unset them. The log also says when a file
  could not be read and was moved aside.
- **Testing with a clean configuration.** Set `OPENRECORD_CONFIG_DIR` to
  an empty folder: the app keeps its files there instead of the per-user
  folder.
- **A container test prints that it skipped the decode check.** ffprobe is
  not installed; install ffmpeg, or ignore it outside Linux CI.
- **Record says the software encoder is used, or records 640×360.** No
  NVENC was found: an NVIDIA GPU with driver 570 or newer is needed.
  Settings > Advanced shows what the probes found.
- **The virtual camera cannot be installed.** The camera component DLL
  must sit next to `openrecord.exe`; build it with
  `cargo run -p xtask -- camera-source --next-to <the executable>`.
- **A build fails in a crate you did not touch** while several changes
  land at once: check `git status` for files still being edited, and build
  a clean copy of the commit (`git archive`) to tell your change from
  theirs.

## API documentation

There is no published API or SDK documentation yet: the crates are not
published (`publish = false`) and the plugin interface is not stable.
`cargo doc --no-deps -p <crate>` builds a crate's documentation from its
doc comments into `target/doc` (run for `openrecord-application` while
writing this guide; it builds, with a few warnings about intra-doc
links). The `ports` module of `openrecord-application` is the place to
start.
