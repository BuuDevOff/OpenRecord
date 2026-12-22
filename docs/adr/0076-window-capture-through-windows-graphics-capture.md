# ADR-0076: Window capture through Windows.Graphics.Capture

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.1b (window capture via WGC); ADR-0006 (capture
  abstraction), ADR-0008 (Windows display capture), ADR-0017 (GPU
  texture interop), ADR-0026 (scene sources and capture targets),
  ADR-0028 (program preview of the active scene).
- **Code:** `crates/capture/src/windows/top_windows.rs` (listing),
  `crates/capture/src/windows/window_watch.rs` (closing),
  `crates/capture/src/windows/mod.rs` (ids, `describe_window`, open),
  `crates/application/src/services/program_preview/inputs.rs` (preview).
- **Supersedes / superseded by:** none.
- **Amended by:** ADR-0140 (the window key and its matching rule across
  restarts).

## Context

ADR-0008 captures whole displays with WGC and left window capture for
later. WGC captures a window from its `HWND` through
`IGraphicsCaptureItemInterop::CreateForWindow`; everything after the
capture item (frame pool, CPU readback or pooled GPU textures, timestamps,
resize handling) is the same as for a display.

Four questions had to be settled: which windows to offer, how to name a
window in a source key, how to notice that a captured window closed, and
how a test can capture a window without touching the user's windows or
Open Record's own.

Window titles are user content (ADR-0026): they may name documents,
people or sites.

## Decision

**Listing.** `WindowsCapturePort::enumerate` returns the displays first
(primary first, as before), then the top-level windows from `EnumWindows`
in Z order (front to back) that are visible, not cloaked (DWM
`DWMWA_CLOAKED`: another virtual desktop, a suspended UWP frame), not
tool windows, not child windows, have a non-blank title and a non-empty
frame (`DWMWA_EXTENDED_FRAME_BOUNDS`), and do not belong to this process.
The facts are read cheapest first, and a window of this process is
refused before its title is read, because reading it sends `WM_GETTEXT`
to a thread that may be busy.

**Keys.** A window's source id is `windows.window:<hwnd hex>:<pid>`. The
handle is only valid while the window exists; the owning process id keeps
a handle reused by another process from matching. Opening checks that the
handle still names a window of that process and reports
`CaptureError::SourceClosed` otherwise.

**Closing.** The session registers WGC's `GraphicsCaptureItem::Closed`,
and a window session also runs a small watch thread that checks every
100 ms (`IsWindow`, `GetWindowThreadProcessId`) that its window still
exists for the same process. Whichever notices first emits
`CaptureEvent::SourceClosed`, once. Measured: `Closed` never fired within
20 s for a destroyed window of this process; the watch reported it 94 to
96 ms after the window closed.

**Own windows.** They are not listed, so a user cannot capture Open
Record into itself by picking it, but `WindowsCapturePort::describe_window`
describes any top-level window by handle and `open` accepts it. The tests
use this with a plain Win32 popup of their own.

**Titles.** A title becomes the descriptor's `display_name` (and so the
capture target's label) and goes nowhere else: no log, no error, no test
output. Logs name the source id, which carries a handle and a process id.

**Preview.** A scene's window source is opened like a display source:
found by key among the port's `Window` sources, started on a helper
thread, and shown as "The window was closed." when it closes.

## Options considered

### Keys: handle and process id (chosen)

- Pros: unique among live windows; cheap to check; no title in the key.
- Cons: does not survive the window being closed and reopened, or an
  application restart. A saved scene then shows "This window is not
  open." until the user picks the window again.

### Keys: executable, window class and title, matched at open (as OBS)

- Pros: survives restarts.
- Cons: the title would be stored in the key and matched loosely; needs
  rules for several matching windows; more than this slice needs. It can
  be added later as a re-match of a stale handle key.

### Closing: WGC `Closed` only

- Pros: no thread.
- Cons: measured not to fire for a window of this process; OBS also checks
  `IsWindow` on its own.

### Closing: `SetWinEventHook(EVENT_OBJECT_DESTROY)`

- Pros: event-driven.
- Cons: needs a message loop on a thread of its own anyway, thread-local
  state for the callback, and a separate wait on the process for a crash.
  The 100 ms check of two user32 queries is simpler and covers both.

## Amendment, 2026-12-22: the full-screen game

A game is a poor window source: its window changes at every start, its
title and class say little, and a streamer changes games. ADR-0132 rules
out the other way to capture one, code loaded into its process. So the
port lists one more source, of kind `Game`, between the displays and the
windows (`GAME_SOURCE_ID`, `crates/capture/src/windows/game.rs`):

- It follows the front-most window of another program that covers a whole
  display, has no title bar and is not maximized. Overlays, which let
  clicks through or never take the focus, and the desktop's own windows
  are left out. It is looked for twice a second.
- That window is captured as any window is. While it lasts it stays the
  source, so leaving a game for the desktop does not empty it; another
  full-screen program in front takes its place.
- When it closes, the session stays open and reports `SignalLost`, and the
  scene shows nothing there instead of the last picture; the next game
  brings `SignalRestored`.
- It opens through `open_with_consent` as a screen capture, like the
  displays and windows.

It is chosen in a window source's menu, so the scene file does not change.
A browser or a player in full screen is followed too: nothing tells one
from a game without looking into its process.

## Consequences

- Window sources work in the program preview when a scene carries a
  window key. *Amended 2026-12-21, with the owner's approval to change the
  frozen `ports/program.rs`:* `CaptureTargets::windows` lists the windows
  of `enumerate`, and a window source's menu offers the front twelve by
  title (shown, never logged), with the one in use. A key names a window
  handle, so a chosen window does not survive a restart of that window or
  of the system yet. The chosen window's title is saved with the source
  in the scene collection, as a display's name is, and so goes into an
  exported collection.
- Callers that take the first enumerated source as the primary display
  must filter on `VideoSourceKind::Display`; the desktop recording does.
- Minimized windows are listed but WGC delivers no frames for them until
  they are restored.
- Windows 11 draws its yellow capture border around a captured window;
  borderless capture (`IsBorderRequired`) is not requested.
- *Amended 2026-12-22:* a window's frame pool is opened with room for the
  largest display, not for the window's size at that moment. A window
  that draws nothing more after a resize gives WGC one frame at its new
  size; that frame used to be spent on `Recreate`, and no other came, so
  the capture stayed at the old size until the window drew again. The
  cost is two display-sized textures per captured window. A window larger
  than every display still goes through `Recreate`.
- Verified live on a window of the test's own, off the desktop, delivered
  on a WARP device: grown, shrunk, then closed while captured
  (`wgc_window`, run by default).
- Not verified live: `Closed` for another process's window, and any real
  game. The rules of the full-screen source are tested on sizes and
  styles, its session over fake captures. A game in exclusive full screen
  that bypasses the desktop compositor is expected to come out black.

## Compliance and license notes

No new dependency: more features of the `windows` crate already in use
(`Win32_Graphics_Dwm`, `Win32_UI_WindowsAndMessaging`, and
`Win32_System_LibraryLoader` for the tests' window class).

## References

- Microsoft Learn: Screen capture (Windows.Graphics.Capture),
  `IGraphicsCaptureItemInterop::CreateForWindow`, `DWMWA_CLOAKED`.
- OBS Studio `libobs-winrt` window capture (checks `IsWindow` on its own).
