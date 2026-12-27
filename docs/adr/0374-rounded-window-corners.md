# ADR-0374: Rounded window corners

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0032 (the window backdrop port).
- **Code:** `crates/application/src/ports/window_backdrop.rs`,
  `crates/platform/src/backdrop/win32.rs`, `crates/ui/src/views/shell.rs`.
- **Supersedes / superseded by:** nothing; it adds a call to the port of
  ADR-0032.

## Context

The owner asked for rounded corners while the window is not maximized. The
app draws its own frame, with a square 1 px outline, and what is blurred
behind it is the compositor's: rounding what the app draws would leave square
corners of glass.

## Decision

1. The compositor cuts the corners: `DWMWA_WINDOW_CORNER_PREFERENCE` with
   `DWMWCP_ROUND`, asked for once as the window opens. Windows 11 leaves it
   aside on a maximized window.
2. The app rounds its outline by the same 8 px, only when the compositor said
   yes, and squares it when the window is maximized or full screen.
3. It holds for the main window, the panels in windows of their own and the
   installer. Projectors stay as they are.

## Consequences

- Windows 10, Linux and macOS keep the frame they had.
- The radius is Windows' and cannot be chosen.
