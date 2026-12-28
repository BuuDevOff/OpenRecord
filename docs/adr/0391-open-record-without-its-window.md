# ADR-0391: Open Record without its window

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.5; ADR-0314 (one Open Record per user), ADR-0364
  (clips without recording), ADR-0380 (alpha and beta versions), ADR-0389
  (clips by game).
- **Code:** `crates/application/src/ports/notification_area.rs` and
  `system_start.rs`; the adapters of the same names in `crates/platform`;
  `crates/ui/src/native/background.rs`,
  `views/settings/recording/clip_background.rs`;
  `apps/desktop/src/background.rs`.

## Context

Clips are kept for hours while the player looks at a game. The main window is
then in the way, but closing it ends Open Record, and clips with it.

## Decision

1. **An icon in the notification area** while Open Record runs, on Windows. A
   press shows the window; its menu shows it, saves a clip, turns clips on or
   off and quits. The two entries about clips do what the shortcut and the
   switch in Production do.
2. **Closing the window can hide it instead**, off by default. It does only
   while clips are on, nothing records or streams, and the icon is there: a
   window is never hidden with nothing to bring it back. In every other case
   closing ends Open Record as before.
3. **Start with Windows**, off by default, is one value of the user's `Run`
   key. The registry holds the choice, not the preferences. Windows notes
   beside it when the user turned a program off in its own settings: that is
   read and shown, never changed.
4. **A start made by Windows opens hidden** where closing would hide it too.
   It shows the window when there is something to answer or a safe start, and
   when no icon appeared within a minute.
5. **Another start brings the hidden window back**, as it does a window behind
   others.

## Alternatives considered

- **A service, or a small program that only clips:** less memory, but a second
  program to install, update and sign, and two that capture.
- **Close the window and keep the process:** the interface ends its loop with
  its last window, and everything it holds would have to be built again.
- **A scheduled task instead of the `Run` value:** starts earlier, but is not
  in the list where Windows lets users turn programs off.

## Consequences

- A hidden Open Record keeps the memory of its window.
- The uninstaller does not remove the `Run` value yet. Windows ignores one
  whose program is gone.
- The icon, its menu and the registry calls are run by no test: they would
  change the computer that runs them. Their logic is tested over fakes.
- Linux and macOS keep the former behavior.
