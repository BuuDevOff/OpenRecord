# Troubleshooting

Part of the [developer guide](README.md). Where the app writes what it
knows, how safe mode works, and the build and test failures people hit
most.

## Contents

1. [Logs](#logs)
2. [Crash logs](#crash-logs)
3. [Safe mode](#safe-mode)
4. [The settings folder](#the-settings-folder)
5. [Variables the app reads](#variables-the-app-reads)
6. [Build failures](#build-failures)
7. [Test failures](#test-failures)
8. [The app at run time](#the-app-at-run-time)

## Logs

The app logs through `tracing` to its standard output (`init_tracing`
in `apps/desktop/src/main.rs`). There is **no log file**: nothing is
written to disk but crash logs.

- A **debug build** is a console program: run it from a terminal
  (`cargo run -p openrecord-desktop`) and the log appears there.
- A **release build** on Windows is a windowed program
  (`windows_subsystem = "windows"`) with no console, so its log goes
  nowhere. Use a debug build to read the log.
- `RUST_LOG` sets the filter, in `tracing-subscriber`'s syntax; the
  default is `info,openrecord=debug`. For example
  `RUST_LOG=debug,openrecord_audio=trace`.

Log lines carry keys, counts and the last component of a file name,
never a user path, a window title, a device name, a stream key or a
token. A file that could not be read is reported with the name of the
copy it was moved to.

## Crash logs

From the first statement of `main`, a panic on any thread writes a crash
log (`crates/telemetry/src/crash_log.rs`,
[ADR-0219](../adr/0219-graceful-shutdown-crash-logs-safe-mode-and-telemetry-consent.md),
[ADR-0265](../adr/0265-crash-logs-safe-mode-and-graceful-exit-in-the-app.md)):

- **Where**: the `crash-logs` folder of the settings folder, for example
  `%LOCALAPPDATA%\OpenRecord\crash-logs` on Windows.
- **Name**: `crash-<unix milliseconds>-<process id>-<n>.log`.
- **What**: the version, the system and architecture, the thread's name,
  where the panic happened, its message, a backtrace and the last lines
  of the log, cut to 64 KiB.
- **Redacted** (`crates/telemetry/src/redact.rs`): the home folder, the
  user and computer names, the contents of every quoted string, URL
  paths and queries, absolute paths, values after `key=`, `token:`,
  `password=` and the like, and long words shaped like keys. An unquoted
  title or name written as plain words is not caught: keep such values
  out of panic messages.
- **Kept**: the newest ten; older ones are removed after each write.
  They are sent only if the user allows it in Settings > Privacy
  ([ADR-0367](../adr/0367-crash-and-error-reports-the-user-allows.md)).

Settings > Privacy says crash logs are written and where. After the hook
writes its file, the panic goes on to Rust's default hook, so a debug
build also prints the panic, unredacted, to the terminal.

The backtrace is always captured (`Backtrace::force_capture`), whatever
`RUST_BACKTRACE` says. Its frames have names only where the build has
symbols: the release profile strips them (`strip = "symbols"` in the
root `Cargo.toml`), so to read a crash of an optimised build, reproduce
it with `cargo build -p openrecord-desktop --profile release-debug`,
which keeps them. The release profile also has `panic = "abort"`: a
panic on any thread ends the process once the crash log is written.

## Safe mode

A safe start opens no saved scene collection, no saved layout, no saved
audio routing (so none of the devices it names) and no plugin
(`crates/application/src/services/safe_mode.rs`, ADR-0265). It writes
nothing over the saved files: the next normal start finds them as they
were.

It happens in two ways:

- **Asked for**, with the `--safe-mode` argument:
  `openrecord.exe --safe-mode`, or `cargo run -p openrecord-desktop --
  --safe-mode`.
- **After failed starts**: each start is counted as unfinished in
  `start-history.txt` in the settings folder before anything opens. It
  is settled once the window has been up for 30 seconds
  (`SETTLE_AFTER`) or the app exits cleanly. When **two** starts in a row
  did not settle (`UNFINISHED_STARTS_FOR_SAFE_MODE`), the next one is
  safe.

A strip above every tab says safe mode is on, why, and how to leave it:
start again without `--safe-mode`, or, after failed starts, just start
again (a safe start that settles resets the count). The mixer says the
saved routing was left closed.

When the app crashes at start: look at the newest crash log, start once
with `--safe-mode`, and if that start works, open the saved parts one at
a time (the scene collection, the routing, each plugin) to find the one
that fails. A start history that cannot be read never blocks a start.

The decision and the launch's lightness are tested without opening the
app:

```sh
cargo test -p openrecord-application --lib safe_mode
cargo test -p openrecord-desktop --bin openrecord lifecycle
```

## The settings folder

Settings, destinations, scenes, the audio routing, the workspace layout,
plugins and the files above live in the per-user settings folder:
`%LOCALAPPDATA%\OpenRecord` on Windows,
`~/Library/Application Support/OpenRecord` on macOS, and
`$XDG_CONFIG_HOME/openrecord` (or `~/.config/openrecord`) on Linux.
[`docs/security/privacy.md`](../security/privacy.md#the-settings-folder)
lists every file. Each JSON file is versioned and written atomically,
and a file the app cannot use is never written over:

- an **unreadable** file is moved aside (the log names the copy) and
  that part starts from its defaults, or, for some files, the session
  keeps that part in memory and leaves the file as it is;
- a file of a **newer** version, written by a later build, is refused
  and left untouched, and that part of the settings is kept in memory
  for the session.

The log says which happened.

Stream keys and sign-in tokens are not in these files: they are in the
operating system's credential store.

## Variables the app reads

| Variable | Builds | Effect |
| --- | --- | --- |
| `RUST_LOG` | all | The log filter |
| `OPENRECORD_CONFIG_DIR` | all | Use this folder as the settings folder: a clean configuration for a test run, without touching yours |
| `OPENRECORD_RECORDINGS_DIR` | debug | Write recordings into this folder instead of the one chosen in Settings |
| `OPENRECORD_UI_DEMO` | debug | Sample channels and scenes; destinations, scenes, preferences and layout kept in memory |
| `OPENRECORD_UI_START`, `OPENRECORD_UI_THEME`, `OPENRECORD_UI_FOCUS` | debug | Open a given page, theme and focus for interface checks (`crates/ui/src/views/settings/debug_start.rs`), or a page of the first steps with `welcome/0` (the question about reports) to `welcome/6`; preferences and layout kept in memory |

If settings, scenes or the layout are not kept between runs, check that
none of the debug variables is set: an empty value counts as unset.

## Build failures

- **Errors inside GPUI about unstable or unknown library features.** The
  pinned toolchain was not used. `rustup show active-toolchain` must
  print 1.100.1 and name `rust-toolchain.toml`; remove any override.
- **`link.exe` not found, or MSVC errors, on Windows.** The Visual
  Studio C++ build tools are missing; install them with the "Desktop
  development with C++" workload, as rustup's installer says.
- **Link errors about xkbcommon, wayland, xcb or fontconfig on Linux.**
  Install the packages listed in the [toolchain section](building-and-testing.md#the-toolchain).
- **"Access is denied" writing `openrecord.exe`.** The app is still
  running from that build folder (Windows locks a running executable).
  Close it, then build again.
- **`check-architecture` fails.** A crate depends on one its layer may
  not use, an inner layer uses a third-party crate outside its
  allow-list, or a new crate has no layer in `xtask/src/architecture.rs`
  ([Architecture](architecture.md#crates-and-layers)).
- **Clippy passes on Windows but fails in CI on Linux or macOS** with
  dead code or unused imports. Code used only by `#[cfg(windows)]` code
  needs the same `cfg` ([Building and testing](building-and-testing.md#the-gate)).
- **`cargo deny check` fails.** A new or updated dependency brings a
  licence, an advisory or a source `deny.toml` does not allow. Adding a
  dependency needs an ADR and the owner's agreement in any case.
- **A build fails in a crate you did not touch.** Check `git status` for
  half-finished local edits. To tell a local change from a broken
  commit, build a clean copy of the commit:
  `git archive HEAD | tar -x -C <empty folder>`, then build there with
  the same `CARGO_TARGET_DIR`.

## Test failures

- **A container test says it skipped the decode check.** ffprobe is not
  on the `PATH`. Install FFmpeg, or ignore it outside Linux CI, where
  `OPENRECORD_REQUIRE_FFPROBE=1` makes it fail.
- **A Media Foundation test skips.** The system offers no Media
  Foundation AAC encoder or decoder (Windows editions without the media
  features). `OPENRECORD_REQUIRE_MF=1` makes it fail instead.
- **A GPU test fails only on one machine.** Run the same target on WARP
  only, if it has a WARP case, to tell a driver difference from a bug;
  report the adapter and driver version with the failure
  ([GPU tests and WARP](building-and-testing.md#gpu-tests-and-warp)).
- **A test fails only when the machine is busy.** It depends on timing:
  fix the test to wait for a condition rather than a fixed time.
- **An ignored test fails.** Ignored tests need hardware or a person;
  read the reason in `#[ignore = "…"]` and the
  [hardware test plan](../testing/hardware-test-plan.md) for what it
  needs.

## The app at run time

- **Record uses the software encoder, or records 640×360.** The app takes
  the first of these that opens (`VideoPath` in
  `apps/desktop/src/recording/plan.rs`): NVENC, on an NVIDIA GPU with
  driver 570 or newer (`MINIMUM_DRIVER` in `crates/nvenc/src/library.rs`);
  the H.264 encoder the graphics driver gives to Media Foundation (AMD,
  Intel and others); Windows' own software H.264 encoder; software AV1.
  Only AV1 makes a scene's canvas smaller (1920×1080 becomes 640×360).
  Without a scene, the display is recorded at 1920×1080 with the first
  two, 1280×720 with software H.264 and 640×360 with AV1.
  An NVIDIA GPU is therefore not needed. For software H.264 on a machine
  with a GPU, look at its driver first. AV1 means no H.264 encoder of
  Media Foundation could be used either, as on a Windows N edition
  without the Media Feature Pack. Settings > Output says why each encoder before the one in use was
  passed over.
- **The virtual camera cannot be installed.** The camera component DLL
  must sit next to `openrecord.exe`; build it with
  `cargo run -p xtask -- camera-source`
  ([Building and testing](building-and-testing.md#first-build)).
- **A plugin does not start.** It is not started in safe mode; one that
  failed its file or signature check, or stopped four times within ten
  minutes, is turned off and the window says why
  ([Plugins](plugins.md#in-the-app)).
- **A recording was cut by a crash.** The next start lists it in the
  recovery report and can repair a copy
  ([`docs/architecture/crash-safety.md`](../architecture/crash-safety.md)).
