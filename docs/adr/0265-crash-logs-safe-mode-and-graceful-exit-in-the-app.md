# ADR-0265: Crash logs, safe mode and the graceful exit in the app

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.4; ADR-0219 (the pieces this wires: the
  panic hook and redactor, `StartGuard`, `GracefulShutdown`, the
  telemetry consent); ADR-0118 (string catalog); ADR-0129 (scene
  collections); ADR-0177 (no remux from the exit's Stop).
- **Code:** `apps/desktop/src/lifecycle.rs` and `lifecycle/tests.rs`,
  `plugins.rs` (`at_launch`);
  `crates/ui/src/startup.rs`, `views/safe_mode.rs`,
  `views/settings/telemetry_consent.rs`, `views/settings/info_pages.rs`,
  `locale/english_startup.rs`, `locale/french_startup.rs`.
- **Supersedes / superseded by:** none

## Context

ADR-0219 built the crash log hook, safe mode's start history, the
phased shutdown and the telemetry consent, and left them unwired: the
app wrote no crash log, never started in safe mode, stopped its outputs
one after another without a budget, and showed no consent.

## Decision

### At start

1. The first statement of `main` finds the per-user config directory
   and installs the panic hook there (`crash-logs`, the redactor read
   from the environment, the package version). It only resolves a path
   and lists the folder to keep ten logs. A panic on any thread from then
   on, the elevated virtual camera step included, leaves a redacted log.
2. After the elevated virtual camera step has had its chance to exit,
   and after logging starts, `Run::begin` reads `start-history.txt` and
   the `--safe-mode` argument, decides the mode and counts this start.
   The elevated step is never counted as a start, nor is one that finds
   Open Record running and hands over to it (ADR-0314).
3. A safe start opens:
   - no saved scene collection, so none of its sources: the scenes are an
     empty collection in memory; importing and exporting a scene file the
     user picks still works;
   - no saved layout: the default one, in memory;
   - no saved audio routing, so none of the devices it names: the audio
     engine runs the default routing, and the mixer says safe mode left
     the saved routing closed;
   - no plugin: `plugins::at_launch` is given the mode and starts none
     of those the user turned on before unless
     `StartupMode::loads_plugins` is true; they stay turned on for the
     next normal start.
   Nothing a safe start does is written over the saved scenes, layout or
   routing. A destination removed while the routing is closed is noted in
   `removed-destinations.txt`, since the next one added can get its
   identifier (ADR-0014): the next start that opens the routing drops the
   mixes of the destinations noted, then removes the file. Studio mode kept between runs (ADR-0273) is neither read nor
   written either, as it is kept only beside saved scenes. What a safe
   start still does as a normal one does: the encoder probe on a thread
   of its own (ADR-0178), and the default routing's loopback of the
   default playback device, the audio a first start has.
4. When the window is about to open, a thread settles the start after
   `SETTLE_AFTER` (30 s); a clean exit settles it too.
5. `UiServices::startup` tells the interface the mode, whether crash logs
   are written, and the consent kept in `telemetry-consent.txt` with its
   store. These reads are two small files: no device, GPU or network is
   touched by any of this at launch, which `lifecycle/tests.rs` checks.

### What the user sees

- On a safe start, a strip above every tab says safe mode is on, why
  (asked for, or the number of starts that did not finish), what it
  leaves closed, and how to leave it: start again without `--safe-mode`
  when it was asked for, or just start again after failed starts. It is
  always shown, whatever the window's width, and is a `Status` for
  screen readers.
- Settings > Privacy says crash logs are written, where, what is removed
  from them, that ten are kept and none is sent, in place of "writes no
  log file" when the hook is installed.
- Settings > Privacy has a Telemetry section with an "Allow telemetry"
  switch, off by default, saved through the consent store on the
  background executor. Its help says nothing is sent either way, since
  no endpoint exists (`TELEMETRY_ENDPOINT` is `None`). A save that fails
  is said in a notification and the switch goes back.

### At exit

`lifecycle::exit` settles the start, then runs `GracefulShutdown` within
`EXIT_BUDGET` (90 s), each step limited to `EXIT_WAIT` (60 s):

| Phase | Step | What it does |
| --- | --- | --- |
| Stop outputs | live | The stream ends on every destination |
| Stop outputs | remux | No automatic remux, library conversion or stem export starts any more; running ones are cancelled and remove their files |
| Stop outputs | virtual camera | The camera stops with its feed |
| Stop outputs | plugins | Every running plugin stops; those turned on stay so for the next start |
| Finish files | recording | The recording stops and its file is finished |
| Finish files | saves | A replay or a screenshot being written is waited for |
| Flush journals | scenes | The open scene collection is saved, when it is the saved one |
| Flush journals | studio mode | Studio mode is written once more, when it is kept |
| Release devices | audio engine | The engine and its device streams stop, after the recording that reads it |
| Release devices | adaptive policy | The policy's thread, told to stop when the window closed, is joined; last, as its reading can wait on an output that hangs |

The plugins and studio mode do their exit work when their guards are
dropped; `Run::stop_at_exit` and `Run::flush_at_exit` hold the guards
until the exit and drop each as a step of its own, after the steps of
the table's phase that come before it. Nothing else does exit work after
the exit.

The recording is in Finish files because its stop is what writes the
file's end; the remux step stays before it so that the exit's Stop
starts no remux (ADR-0177). A step that hangs is left behind after its
limit and the next steps run: a stream that never drains no longer keeps
the recording from being finished or the devices from being released.

The thresholds (90 s budget, 60 s per step, 30 s to settle) are design
choices, not measured figures.

## Consequences

- A crash at start twice in a row gives a start that opens no saved
  scene, layout, routing or plugin; once that start runs 30 s or exits
  cleanly, the next start is normal again.
- The exit steps run on threads of their own instead of the main
  thread. `AppAudio::stop` and the virtual camera's stop were already
  called from threads other than the ones that started them; on a real
  device this is not verified.
- The panic hook is process-wide; the default hook still runs after it,
  so a debug build still prints the panic, unredacted, to standard
  error.
- The French name of safe mode, "mode sans échec", holds the word the
  catalog's wording test treats as a failure; the four keys are allowed
  there with that reason.

## Alternatives considered

- **A title-bar badge**: hidden under the compact width and it cannot
  say how to leave safe mode. A strip above the tab was chosen.
- **A notification at start**: it leaves the screen after a while and
  the user may not see it; safe mode lasts the whole run.
- **Keeping the saved audio routing in safe mode**: a device the routing
  names is one of the things that can crash a start, and a safe start is
  meant to open no saved source.
- **A read-only consent line instead of a switch**: the consent is a
  preference the user owns; the switch records it now, so that a later
  version with an endpoint cannot send anything without it.
