# ADR-0487: The graphics driver loads beside the start

- **Status:** Proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff
- **Related:** ADR-0355 and ADR-0475 (the device the previews share),
  ADR-0478 (a start says its times), ADR-0219 (safe start), ADR-0391 (a
  start without a window).
- **Code:** `apps/desktop/src/early_device.rs`, called in
  `apps/desktop/src/main.rs`.
- **Tests:** those of `early_device.rs`.
- **Supersedes / superseded by:** none.

## Context

The first Direct3D device of a process loads the driver of the graphics
card. In a start that was the window's, made on the main thread after
everything the window needs was read and wired. The previews made the
second one a moment later, on a thread of their own.

## Decision

On Windows the previews' device is the first one made, on a thread of its
own, as soon as the program knows that it runs alone. The main thread reads
the settings and wires the services meanwhile. The thread keeps the device
until the previews have taken it, 15 s at most.

Not in a safe start, which touches nothing it can leave alone, nor when the
system starts the program without its window.

## Consequences

- As many devices as before, in another order.
- If the main thread comes to the window before the driver is loaded, it
  waits for the rest of that load instead of the whole of it.
- The gain can only be measured with the window: the marks `graphics driver
  loaded`, `interface platform made` and `window made` of
  `OPENRECORD_STARTUP_TRACE` say it.
- Linux and macOS are unchanged.
