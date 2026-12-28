# Building and testing

Part of the [developer guide](README.md). Windows 11 is the platform the
app runs on today; Linux and macOS are built, linted and tested in CI,
but capture, audio devices and recording are not wired there.

## Contents

1. [The toolchain](#the-toolchain)
2. [First build](#first-build)
3. [The gate](#the-gate)
4. [Commands for one crate](#commands-for-one-crate)
5. [Kinds of tests](#kinds-of-tests)
6. [GPU tests and WARP](#gpu-tests-and-warp)
7. [Tests left out of CI](#tests-left-out-of-ci)
8. [Environment variables read by tests](#environment-variables-read-by-tests)
9. [Rules for tests](#rules-for-tests)
10. [Evidence](#evidence)

## The toolchain

[`rust-toolchain.toml`](../../rust-toolchain.toml) pins Rust **1.100.1**
with rustfmt and clippy. GPUI 0.3.0 uses a standard library API that
was stabilised in that release
([ADR-0004](../adr/0004-gpui-version-pin.md)), so an older compiler
fails inside GPUI. rustup installs the pinned toolchain on the first
`cargo` command run in the repository. To see which toolchain is used:

```sh
rustup show active-toolchain
```

It must print `1.100.1-…` and name `rust-toolchain.toml` as the reason.
Do not override it with `+stable` or `rustup override`: CI uses the same
version.

On Windows the MSVC toolchain (`x86_64-pc-windows-msvc`) is used, with
the Visual Studio C++ build tools that rustup asks for (a few
dependencies compile C code). [CMake](https://cmake.org) 3.16 or later must
be on the `PATH` on every system: it builds the bundled libopus
([ADR-0310](../adr/0310-opus-encoder-and-opus-tracks.md)). The Visual Studio
installer offers it with the C++ tools; on Linux it is the `cmake` package
and on macOS `brew install cmake`. The Windows APIs come from the `windows`
crate; no FFmpeg or CUDA installation is linked, and NVENC is loaded
from the NVIDIA driver at run time. On Linux and Apple silicon rav1e is
built with its assembly
([ADR-0396](../adr/0396-assembly-of-the-software-av1-encoder.md)), which
needs `nasm` on x86-64 Linux. On Windows it is not, and `nasm` is not
needed.

On Linux, install the packages CI uses:

```sh
sudo apt install build-essential cmake libfontconfig-dev libwayland-dev \
  libx11-xcb-dev libxcb-randr0-dev libxcb-xfixes0-dev libxkbcommon-dev \
  libxkbcommon-x11-dev nasm pkg-config
```

FFmpeg's `ffprobe` and `ffmpeg` are optional on Windows: the tests that
decode written files or receive a stream use them when they are on the
`PATH` and say they skipped the check otherwise.

## First build

```sh
cargo build -p openrecord-desktop
```

builds the app, the binary `openrecord` of `apps/desktop`. A debug build
is fine for interface work. Record with a release build
(`cargo build -p openrecord-desktop --release`): in debug the software
AV1 encoder falls behind and loses frames.

The Windows virtual camera component is a separate DLL, built with the
static C runtime by

```sh
cargo run -p xtask -- camera-source
```

which copies it into the `debug` and `release` build folders, next to
`openrecord.exe`; `--next-to <executable or folder>` copies it elsewhere.
The app runs without it; only the virtual camera's installation needs it.

To get a build to try or to hand over, use

```sh
cargo run -p xtask -- app <folder>
```

which builds the release app and, on Windows, the component, and puts both
in that folder. Copying `openrecord.exe` alone leaves the component behind.

`xtask` holds the other repository tools:

| Command | What it does |
| --- | --- |
| `cargo run -p xtask -- check-architecture` | Checks the crate layering ([Architecture](architecture.md#crates-and-layers)) |
| `cargo run -p xtask -- check-secrets` | Fails if a tracked file looks like a private key, a stream key or a token ([fuzzing.md](../security/fuzzing.md#secret-scanning)) |
| `cargo run -p xtask -- treemap --check` | Fails if `docs/progress/treemap.svg` is out of date with `TASK.md` |
| `cargo run -p xtask -- treemap` | Rewrites `docs/progress/treemap.svg` from `TASK.md` |
| `cargo run -p xtask -- app <folder>` | Builds the release app, with the camera component on Windows, into a folder (above) |
| `cargo run -p xtask -- camera-source` | Builds the virtual camera component (above) |

## The gate

CI ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)) runs on
Windows, Linux and macOS:

```sh
cargo fmt --all -- --check
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked --keep-going
cargo run -p xtask --locked -- check-architecture   # Linux runner only
cargo test --locked --no-fail-fast -p ...           # four groups of crates
```

The lints and the tests are separate jobs that run side by side, and the
tests of each system are cut into four groups of crates, listed in
[`tools/ci/groups.py`](../../tools/ci/groups.py)
([ADR-0347](../adr/0347-the-ci-workflow-runs-lints-and-groups-of-tests-side-by-side.md)).
`python3 tools/ci/groups.py packages sound` prints the `-p` arguments of
one group. CI compiles without debug information.

`CARGO_BUILD_WARNINGS=deny` refuses every warning that `-- -D warnings`
does, but goes on to the crates that use the one with a warning, so one
run names them all. It also refuses the warnings of cargo itself, such as
a dependency that a crate does not use.

[`deny.yml`](../../.github/workflows/deny.yml) runs `cargo deny check`
(licences, advisories, sources, bans; the policy is
[`deny.toml`](../../deny.toml)). Clippy warnings are errors, and the
workspace turns on clippy's `pedantic` group (`[workspace.lints]` in
the root `Cargo.toml`), so pedantic lints fail the gate too.

Three things catch people who only build on Windows:

- **Dead code on another system.** Linux and macOS run clippy too. Code
  used only by `#[cfg(windows)]` code, or only by tests gated off on one
  system, must carry the same `cfg`, or it fails there as dead code or an
  unused import.
- **Formatting.** `cargo fmt --all -- --check` covers every file. When
  other work is in progress in the same tree, format only the files you
  changed: `rustfmt --edition 2021 <file> …`, then
  `rustfmt --edition 2021 --check <file> …`.
- **New crates.** A new workspace crate fails `check-architecture` until
  it is given a layer in `xtask/src/architecture.rs`, and every test job
  until it is in a group of `tools/ci/groups.py`.

A change is done when the gate passes and its evidence is written down
([Evidence](#evidence)).

## Commands for one crate

The whole workspace takes long to test and some suites use the GPU.
While working, name the crate, and a test target or a filter:

```sh
cargo check -p openrecord-domain
cargo clippy -p openrecord-domain --all-targets -- -D warnings
cargo test -p openrecord-domain delay                     # tests whose name holds "delay"
cargo test -p openrecord-plugins --test example_plugins   # one integration test file
cargo test -p openrecord-application --lib safe_mode      # the library's unit tests only
cargo test -p openrecord-desktop --bin openrecord lifecycle
```

The app's own tests live in the binary: `--bin openrecord` with a module
path as the filter (`lifecycle`, `plugins::tests`, `recording::windows`).

Crate names are the folder names with an `openrecord-` prefix
(`crates/audio-devices` is `openrecord-audio-devices`); the integration
tests in `tests/` are the crate `openrecord-tests`, one test target per
file of `tests/tests/`.

`-q` shortens the output; `-- --nocapture` shows what tests print;
`-- --test-threads=1` runs them one at a time.

## Kinds of tests

[`docs/testing/hardware-test-plan.md`](../testing/hardware-test-plan.md)
puts every test of the workspace in one of ten kinds, with where it runs
and the command for it ([ADR-0216](../adr/0216-upgrade-fixtures-soak-tests-and-the-hardware-test-plan.md)).
In short:

- **Unit tests** in each crate, next to the code (`#[cfg(test)]`
  modules, often in a `*_tests.rs` file or a `tests.rs` beside it). The
  domain and application are tested with in-memory and fake ports; most
  ports ship such a fake in their own module.
- **Headless interface tests** in `openrecord-ui`
  ([ADR-0040](../adr/0040-headless-ui-test-harness.md)): GPUI's
  `TestAppContext` and `VisualTestContext`, from GPUI's `test-support`
  feature as a dev-dependency. No window opens on screen. The
  `render-probe` feature counts renders and allocations for the
  render-cost tests. They check layout, keyboard paths, accessible names
  and what reaches the services, not what the screen looks like.
- **Composition tests** in `apps/desktop` (`*_tests.rs` beside each
  wiring module) check what the app builds at launch. Several check that
  launch stays light: no device, GPU, network or plugin process opens
  until the user asks (for example `lifecycle/tests.rs`,
  `plugins_tests.rs`, `sound_monitor_tests.rs`,
  `preview_media_tests.rs`, `chat_wiring_tests.rs`). New wiring adds such
  a test.
- **Integration tests** in `tests/tests/` and in each crate's `tests/`
  folder: whole pipelines, containers decoded by ffprobe, recovery after
  injected faults, RTMP against a receiver on 127.0.0.1, settings files
  of every earlier version (`cargo test -p openrecord-storage --test
  upgrade`).
- **Malformed-input tests** that feed random and corrupted input to every
  parser of outside data ([fuzzing.md](../security/fuzzing.md)).

## GPU tests and WARP

Direct3D 11 tests that need no particular GPU create a device on
**WARP**, the software rasteriser that ships with Windows
(`D3d11Device::create(AdapterPreference::Warp)` in `openrecord-gpu`).
They run on any Windows machine and on the CI's Windows runner. Some of
them also create the default hardware adapter when the machine has one,
to compare it with WARP; on a machine without a GPU only WARP runs.

Rules:

- **Name the target.** Do not run the whole suite of `openrecord-gpu`,
  `openrecord-compositor`, `openrecord-capture`, `openrecord-encoding`,
  `openrecord-nvenc` or `openrecord-desktop` without a target or a
  filter on a machine used for anything else: some targets drive the
  real GPU, capture the desktop or take minutes. For example, a target
  that runs on WARP only:

  ```sh
  cargo test -p openrecord-compositor --test d3d11_blend
  ```

  The plan's [section 2](../testing/hardware-test-plan.md#2-direct3d-11-on-warp-windows)
  lists the WARP targets.
- **New GPU tests use WARP** unless they test something only hardware
  has. A test that needs a hardware adapter, NVENC, a display or a
  device is `#[ignore]`d ([below](#tests-left-out-of-ci)).
- **Compare with the CPU path.** The compositor's GPU passes are checked
  against the CPU compositor on the same scene (the `*_parity` targets),
  with a tolerance stated in the test.
- **No GPU at launch.** The app must not probe the GPU or open a device
  while it starts; the probes run on a thread of their own when a screen
  first asks ([Architecture](architecture.md#the-composition-root)).

## Tests left out of CI

Tests that need hardware, a person, an outside service or a long time
are marked `#[ignore = "<why, and how to run it>"]`: live desktop
capture, NVENC and the other hardware encoders, real WASAPI devices,
writes to the real credential store, soak tests and benchmarks. The `ci`
workflow never runs them. Two workflows of their own run a few of them on
Windows machines made for the run, when a push to `main` changes the code
they check, or by hand from the Actions page:

| Workflow | Ignored tests | Runs when these change |
| --- | --- | --- |
| [`credential-store.yml`](../../.github/workflows/credential-store.yml) | `os_credential_store_live` (`openrecord-storage`) | `crates/storage/src/credentials.rs`, the test |
| [`desktop-session.yml`](../../.github/workflows/desktop-session.yml) | `exposure_live` (`openrecord-platform`) | `crates/platform/src/exposure/`, the test |

[`pictures.yml`](../../.github/workflows/pictures.yml), run by hand, takes a
picture of every page of the installer and of the first steps, in English
and French, for a person to look at. It checks nothing.

A pull request does not run them: look at these workflows after the
merge. Run an ignored test by its target, in release when its reason says
so:

```sh
cargo test --release -p <crate> --test <file> -- --ignored --nocapture
```

The [hardware test plan](../testing/hardware-test-plan.md) (sections 5
to 10) gives each one's command and what it needs. Check what a test
opens before running it: some capture the screen or play sound.

## Environment variables read by tests

| Variable | Effect |
| --- | --- |
| `OPENRECORD_REQUIRE_FFPROBE=1` | Container tests fail instead of skipping when ffprobe is missing (set on Linux CI) |
| `OPENRECORD_REQUIRE_FFMPEG=1` | RTMP receiver tests fail instead of skipping when ffmpeg is missing (set on Linux CI) |
| `OPENRECORD_REQUIRE_MF=1` | Media Foundation tests fail instead of skipping where its AAC codec is missing |
| `OPENRECORD_KEEP_MEDIA=1` | Keeps the media files some tests write, to look at afterwards |
| `OPENRECORD_WRITE_FIXTURES=1` | `six_track_mf_local` also rewrites its committed fixture `tests/fixtures/audio/six_track_av1_aac.mp4` |
| `OPENRECORD_FUZZ_ITERATIONS`, `OPENRECORD_FUZZ_SEED`, `OPENRECORD_FUZZ_TIMEOUT_SECS` | Longer or reproducible malformed-input runs ([fuzzing.md](../security/fuzzing.md#running-them-longer)) |

Benchmarks and long runs read more (`OPENRECORD_BENCH_*`,
`OPENRECORD_SOAK_*`, `OPENRECORD_DELAY_SOAK_HOURS`,
`OPENRECORD_AUDIO_LIVE_SECS`, `OPENRECORD_PREVIEW_*`); each is described
in its test module. The variables the app itself reads are in
[Troubleshooting](troubleshooting.md#variables-the-app-reads).

## Rules for tests

- **No outside world in CI.** Tests open no device, window or
  connection outside 127.0.0.1, and write only into temporary folders.
- **No timing guesses.** A test must not fail on a slow or heavily
  loaded machine: wait for a condition with a generous deadline rather
  than sleeping a fixed time, and compare counts rather than durations.
- **Real-time paths allocate nothing.** The audio engine's `no_alloc`
  targets and the packet store's allocation tests count allocations;
  keep them at zero after warm-up.
- **Fixtures are committed.** Binary media fixtures may be matched by
  `.gitignore`; add them with `git add -f`.

## Evidence

A feature is recorded in [`docs/progress.md`](../progress.md) with its
commits, the tests that cover it, the platform and what was not
verified. Measurements go to [`docs/benchmarks.md`](../benchmarks.md)
with their method. "Compiles" is not "works", and a figure is never
written without a run behind it. What only a person or particular
hardware can check is listed in
[`docs/owner-checks.md`](../owner-checks.md) and the
[hardware test plan](../testing/hardware-test-plan.md).
