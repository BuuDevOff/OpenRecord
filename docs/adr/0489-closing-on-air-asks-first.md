# ADR-0489: Closing on air asks first, on every system

- **Status:** Proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff, mikrotikpb-afk (the proposal and its first version)
- **Related:** `TASK.md` 11.6 and 18.5; ADR-0265 (the exit in phases),
  ADR-0314 (one Open Record per user), ADR-0391 (Open Record without its
  window), ADR-0413 (End Live asks first).
- **Code:** `crates/ui/src/views/leave_question.rs`,
  `crates/ui/src/native/background.rs`, `crates/ui/src/app.rs`,
  `UiServices::on_air` in `crates/ui/src/services.rs`,
  `crates/application/src/ports/system_quit.rs`,
  `crates/platform/src/system_quit/macos.rs`, `run_window` in
  `apps/desktop/src/main.rs`.
- **Supersedes:** in ADR-0391, "In every other case closing ends Open Record as
  before" while something is on air, and "Linux and macOS keep the former
  behavior"; in ADR-0413, "Closing the app while the stream plays out is
  unchanged".

## Context

Closing the window during a stream or a recording ended both at once, and so
did Quit in the notification area. End Live asks first because one press ended
a stream by mistake; the window's button is as easy to press by mistake.

The systems do not close alike:

- **Windows:** the button, Alt+F4 and the taskbar close the window. The icon
  quits. An installed update quits, and already refuses to on air. The end of
  the session closes no window.
- **Linux:** the button and the keys of the desktop close the window.
- **macOS:** the button closes the window, but GPUI kept the application, with
  no window and nothing to open one, and a recording went on unseen. Quit in
  the Dock, and the other programs that ask, end the process inside AppKit:
  the window hears nothing, and `main` never goes on to finish the recording.
  Open Record sets no menu, so there is no Cmd+Q.

## Decision

1. **One question for every way out**, while something is on air: "Close Open
   Record?", with Keep running and End and close. The ways out share one
   function, and a second request while it is asked changes nothing.
2. **On air** is read from the Record control, the recordings of sources and
   the Go Live control: a recording that starts, runs or is paused, one of a
   source or of a canvas, and a stream from its start to its end, its channels
   connecting or connecting again and Instant Delay playing out included. What
   was already told to stop is not: the exit finishes it, as before.
3. **Ending ends at once.** What Instant Delay holds is not played out; the
   question says how much the viewers would not see.
4. **Open Record draws the question**, in the language of the interface. Keep
   running has the focus, so a held Enter ends nothing; Escape keeps running
   too.
5. **The last window ends Open Record on macOS too**, as ADR-0391 and `run`
   already said.
6. **On macOS the delegate answers `applicationShouldTerminate:`**, a method
   added to GPUI's class before the application starts. The answer is no while
   the question is asked. It is always yes when the session ends, the system
   restarts or shuts down.
7. **On macOS the end of the run is called while the application quits**, after
   the views saved and went, since `terminate:` does not return. Elsewhere it
   is called where the event loop returns, as before.

Off air nothing changes, hiding the window for clips included.

## Alternatives considered

- **The dialog of the system (`window.prompt`).** On Windows its caption is
  "Warning" in every language, on macOS the keyboard starts on End and close,
  and on Linux GPUI draws one the keyboard cannot answer.
- **Hide the window on air.** A stream would go on without the user knowing.
- **Play out the delay, then close.** It can take twenty minutes with the
  window asked to close. End Live does it, and the question leaves that open.
- **Change the vendored GPUI.** Its macOS part is not one of the copies.

## Consequences

- Closing on air takes two presses.
- On macOS, quitting on air now takes the time to finish the file, and so does
  the end of a session.
- A kill of the process, or the end of a Windows session, asks nothing; the
  recording is then repaired at the next start, as before.

## Verification

`background_tests.rs` (every way out, each state on air, the keyboard, no
second question, no notification area, a system that quits by itself) and
`app_tests.rs` (the order of the end), in GPUI's test window. Not verified: the
question on a real screen, and every part of macOS and Linux, which the CI
compiles and tests without a desktop.
