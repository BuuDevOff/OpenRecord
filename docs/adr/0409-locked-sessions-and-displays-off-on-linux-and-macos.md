# ADR-0409: Locked sessions and displays off on Linux and macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.2e; ADR-0034 (the exposure of a preview), ADR-0398
  (what the desktop shows on Linux and macOS), ADR-0397 (D-Bus).
- **Code:** `crates/platform/src/exposure/session.rs`, `x11.rs` and `macos.rs`.

## Context

The preview stops when nobody can see it. Windows says when the session is
locked and when its displays are off. On Linux nothing was read: behind a lock
screen the preview went on, on X11 under a compositor and on Wayland. On macOS
a covered window was told, not why.

## Decision

- **Linux, X11 and Wayland:** one thread follows logind's `LockedHint` of the
  user's session, and the `ActiveChanged` signal of the desktop's screen saver
  (freedesktop, GNOME, Cinnamon and MATE names). The first reads as locked, the
  second as display off. A screen saver that leaves the bus while it covers the
  screen counts as stopped within 5 seconds.
- **X11:** the server's DPMS 1.2 events tell a display turned off.
- **Wayland** gives a window no name, so the interface asks with
  `NativeWindow::UNNAMED` and gets what holds for the whole session.
- **macOS:** the workspace's notices of displays put to sleep and woken, and
  the window server's session for the lock. Its key for the lock is not in
  Apple's documentation; without it the window reads as covered, which stops
  the preview too.

What cannot be read counts as visible. Recordings and streams do not depend on
any of this.

## Consequences

- No new library; two features of `x11rb` and `objc2-core-graphics` are used.
- An X server older than 21.1 does not tell of its displays.
- The D-Bus part is tested against services of the test's own. The virtual X
  servers at hand (Xvfb, Xephyr, Xorg's dummy driver) have no DPMS, so a
  display turned off was not seen on X11.
