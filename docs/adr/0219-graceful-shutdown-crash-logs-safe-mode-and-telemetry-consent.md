# ADR-0219: Graceful shutdown, redacted crash logs, safe mode and the telemetry consent

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.4 (graceful shutdown, crash logs with
  redaction, optional consent-based telemetry off by default, safe mode
  and configuration recovery); ADR-0002 and ADR-0004 (layers and
  ports); ADR-0014 (per-user config directory, corrupt files set aside);
  ADR-0064 (plugins out of process).
- **Code:** `crates/application/src/services/shutdown.rs`,
  `services/safe_mode.rs`, `ports/start_history.rs`,
  `ports/telemetry_consent.rs`; `crates/telemetry/src/crash_log.rs`,
  `redact.rs`, `state_files.rs`, `tests/crash_hook.rs`,
  `tests/safe_mode_start.rs`.
- **Supersedes / superseded by:** none

## Context

Before this decision the desktop app's exit ran its stop helpers one
after another in `main.rs` (`stop_live_on_exit`, `cancel_on_exit`,
`stop_camera_on_exit`, `stop_media_on_exit`, `flush_scenes_on_exit`).
Three of them wait up to 60 s each (`EXIT_WAIT`), so a stream that
hangs could hold the exit for a minute before the recording was even
asked to stop. Nothing reported what each step did.

A panic in a release build on Windows left no trace: the app uses the
`windows` subsystem, so the default panic hook writes to a standard
error that does not exist. Tracing goes to standard output, unredacted.

There was no way to start without the saved scenes and layout after a
crash at startup, and the Privacy page already says that Open Record
sends no telemetry, usage data, crash report or log.

Configuration recovery already exists: the JSON stores of
`openrecord-storage` move a corrupt file aside as
`<file>.corrupt-<unix seconds>` and start from the defaults (ADR-0014,
ADR-0026, ADR-0041); this ADR does not change that.

## Decision

### Graceful shutdown

`GracefulShutdown` (application layer) runs steps in four phases, in
order: `StopOutputs` (streams, virtual camera, recordings), `FinishFiles`
(trailers, remuxes), `FlushJournals` (recovery journals, unsaved scenes),
`ReleaseDevices` (audio engine, capture). Within a phase, steps run in
the order they were added. Each step has a limit of its own, and the
whole shutdown has one budget. Each step runs on a thread of its own and
is passed the smaller of its limit and the time left, less a margin (a
second, or a third of a wait under three seconds; 100 ms before
2026-12-22, which a loaded machine overran), as the longest it should
wait, which is what the existing
`*_on_exit(…, wait)` helpers take. The service waits for it that
smaller time at most. A step that fails, panics or does not return in
time is reported (`Failed`, `Panicked`, `TimedOut`) and the next steps
still run. A step reached with no time left is `Skipped` and never
started. The automatic remux is cancelled in `StopOutputs`, before the
recording stops, as today: a stop at exit must not start a remux.
`run` returns a `ShutdownReport` and logs each step.

### Crash logs

`openrecord_telemetry::install_panic_hook(folder, redactor, version)`
puts a hook in front of the current one. Each panic writes one file,
`crash-<unix ms, 20 digits>-<pid>-<n, 2 digits>.log`, opened with
`create_new` so that no log is overwritten, then calls the previous hook.
The file holds the version, operating system and architecture, time,
thread name, location, message and a forced backtrace. Every field
passes through the `Redactor`, and the text is cut to 64 KiB. The
folder (`crash-logs` in the per-user config directory) keeps the newest
ten logs. Older ones are removed when the hook is installed and after
each write. Files that are not named like crash logs are never touched.
The hook never panics: a log that cannot be written is given up.

The `Redactor` works by structure, because a window title or a device
name cannot be recognised by its content:

- values it is given (the home directory and its folder name, the user
  and computer names from the environment, and any value the caller
  adds) are removed as whole words, ASCII case ignored. When such a
  value touches a `/` or `\`, the whole word around it becomes `<path>`;
- the contents of every quoted string (how `Debug` prints strings,
  paths, error messages and struct fields such as `title`);
- everything after a URL's host, and any `user:password@`;
- words that start like absolute paths (`C:\`, `C:/`, `\\server`, `\`,
  `/dir/…`, `~/`). Relative paths such as `crates\ui\src\app.rs:10:5`
  are kept, because they say where the crash happened;
- the value of a secret name (`key`, `*key`, `*token`, `*secret`,
  `password`, `passphrase`, `authorization`, `cookie`, `signature` and a
  few more) after `=`, `:` or a standalone separator, and the credential
  after `Bearer` or `Basic`;
- opaque words of 20 characters or more made of letters, digits, `_`
  and `-` with at least one letter and one digit.

### Safe mode

`StartupMode` is safe when the `--safe-mode` argument is given, or when
the last two starts in a row did not settle (`StartRecord` through the
`StartHistory` port). `StartGuard::begin` reads the history, decides,
and counts this start before anything else opens. The composition root
calls `settled` once the run has been up for `SETTLE_AFTER` (30 s) or
exits cleanly, which sets the count back to zero. A run killed after
that point, from the task manager for example, is not counted. A safe
start that settles makes the next start a normal one. A history that
cannot be read or written never stops a start: the start is normal
unless safe mode was asked for.

A safe start does not open the saved scenes (and so their sources),
uses the default layout and loads no plugins. It keeps its scenes and
layout in memory and never writes over the saved files. Plugins are not
loaded at startup in any mode yet, so today "no plugins" changes
nothing.

`FileStartHistory` keeps the count in `start-history.txt`, one line
`unfinished-starts <n>`, replaced through a temporary file and a rename.

The thresholds (two unfinished starts, 30 s to settle, ten logs, 64 KiB,
the margin of a step) are design choices, not measured figures.

### Telemetry consent

`TelemetryConsent` is `Off` by default and when nothing is kept or the
kept answer cannot be read. `TELEMETRY_ENDPOINT` is `None`: Open Record
has no telemetry endpoint, so `may_send` is false whatever the consent,
and no code in the workspace sends crash logs or usage data anywhere.
`FileTelemetryConsent` keeps the answer in `telemetry-consent.txt` (`on`
or `off`), apart from the preferences file. No setting shows or changes
it yet.

## Consequences

- Once `main.rs` builds its exit with `GracefulShutdown` (not wired by
  this ADR's change), the exit is bounded as a whole. A stream that hangs
  past its own limit no longer delays the recording's stop or the release
  of the devices. A step whose limit is longer than what is left can
  still use up the budget, so limits are set per step.
- A thread left running by a timed-out step keeps running until the
  process ends.
- Crash logs lose quoted text and URL paths that would have helped
  debugging. That is the price of keeping titles, device names and keys
  out of them. An unquoted title or name written into a panic message as
  plain words is not removed unless it is a given value. Neither is the
  part of an absolute path after a space when the path holds no given
  value.
- The default panic hook still runs after the crash log is written. In a
  debug build it prints the unredacted message to standard error.
- Tracing output is not redacted by this change.
- Adding a telemetry endpoint later needs its own ADR, a setting the user
  can see, and a change of the Privacy page's wording.

## Alternatives considered

- **Sentry or another crash reporter**: a new dependency and a network
  endpoint, against the Privacy page's promise. Rejected.
- **Pattern lists of known titles**: titles cannot be listed. The
  structural rules plus given values were chosen instead.
- **A field in `preferences.json` for the consent and the start count**:
  the start count is written at every start, before the window opens,
  and at every settle. In the preferences file it would depend on that
  file's format version and validation: a preferences file that cannot
  be read, which is one way a start can go wrong, would lose the count
  too. A field also needs a new format version and upgrade fixtures,
  which this count does not need. The consent is kept apart in the same
  way, so that adding or removing telemetry later does not change the
  preferences format. Separate files were chosen.
- **Running shutdown steps in parallel**: faster, but the order (outputs
  before files before devices) matters. The audio engine must outlive
  the recording that reads it. Sequential phases were chosen.
