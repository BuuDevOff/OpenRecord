# ADR-0410: Screen capture comes back with the display on macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.2e; ADR-0398 (the systems other than Windows),
  ADR-0197 (Reconnect), ADR-0409 (displays off).
- **Code:** `crates/capture/src/macos/session.rs` and `watch.rs`.

## Context

macOS ends every ScreenCaptureKit stream when it turns the display off, with
the error `noCaptureSource` (-3815). The session took any such end for good:
a recording went on in black after the display woke, until the user pressed
Reconnect. Open Record keeps the display awake while it records, but the user
or a closed lid can still turn it off.

## Decision

- `noCaptureSource` interrupts the session instead of ending it: it says
  `SignalLost`, as when a captured game leaves the screen.
- The thread that already watches the source starts a new stream of the same
  source once the displays are on, and tries again every half second. The
  session then says `SignalRestored`.
- While the displays are off the thread concludes nothing. Once they are on, a
  display missing for two seconds or a closed window ends the session as before.
- Any other error still ends it. The user's own stop from the menu bar is one
  of them: that capture never starts again without the user.

## Consequences

- The recording or the stream shows black while the display is off, then the
  screen again, without a new file.
- The frames keep one clock, so sound and picture stay together.
