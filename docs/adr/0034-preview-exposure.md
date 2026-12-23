# ADR-0034: Render only what can be seen (preview exposure)

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.2c to 13.2e (13.2a to 13.2c before the
  merge; idle resource release, adaptive preview); ADR-0002 (hexagonal
  architecture); ADR-0015 (resource monitor, sampled only while shown);
  ADR-0028 (program preview).
- **Supersedes / superseded by:** none

## Context

The owner's rule: if the scene is not in view, do not render the preview.
Render it only when it can be seen. A window on a second screen that sits
under another window cannot be seen, so it must not be rendered. Load and
process only what must be loaded or can be seen.

GPUI 0.3.0 only offers `Window::is_visible` and `observe_window_visibility`.
On Windows these report `WS_VISIBLE`, minimised and cloaked (another
virtual desktop). They do not report:

- a window wholly covered by other windows, which stays "visible";
- a display turned off;
- a locked session.

Windows itself has no notification for a window becoming occluded.

## Decision

1. **A port in the application layer**, `ports::exposure`:
   - A view registers a rectangle of its native window's client area, in
     physical pixels (`ClientRect`, relative to the client area so that
     moving the window needs no new registration).
   - It gets an `ExposureWatch` holding the newest `Exposure`: `Visible`,
     `Covered`, `OffScreen`, `Minimized`, `Hidden`, `Cloaked`,
     `DisplayOff`, `SessionLocked` or `Unknown`.
   - The watch has a coalescing change stream (`ExposureChanges`, built on
     `futures` like the scene notifier). Bursts collapse to the newest
     value.
   - `Exposure::should_render` is true only for `Visible` and `Unknown`.
   - `UnknownExposure` is the default implementation and is used outside
     Windows. `ManualExposureTracker` is for tests.
2. **The Windows adapter** is `openrecord-platform::SystemExposureTracker`.
   - **Occlusion.**
     1. Map the region to the screen with `ClientToScreen` and clip it to
        the displays.
     2. Walk the top-level windows above ours in Z order (`EnumWindows`,
        stopping at ours).
     3. Subtract every opaque one, using its DWM extended frame bounds (or
        its window region's box when it has a simple region).
     4. The answer is `Covered` only when nothing of the region is left.
   - **Windows that never cover:**
     - invisible, minimised, cloaked or zero-area windows;
     - `WS_EX_TRANSPARENT` windows;
     - layered windows, unless they are layered with constant alpha 255
       and no colour key;
     - windows with a complex region;
     - the shell's desktop window;
     - every window of the watched window's own process.
   - **Rectangle arithmetic** is a pure module (`region`), at most 512
     pieces. Past that the answer is `Visible`.
   - **The rules about what covers** are a pure module (`occlusion`),
     behind a `WindowFacts` trait, tested without Win32.
3. **Triggers.**
   - **Thread.** One thread runs while at least one watch exists. It owns
     a message loop (`MsgWaitForMultipleObjectsEx`) and out-of-context
     `SetWinEventHook` hooks for these events:
     - `EVENT_SYSTEM_FOREGROUND` and `EVENT_SYSTEM_MOVESIZEEND`;
     - `EVENT_SYSTEM_MINIMIZESTART` and `EVENT_SYSTEM_MINIMIZEEND`;
     - `EVENT_OBJECT_SHOW` to `EVENT_OBJECT_REORDER`;
     - `EVENT_OBJECT_LOCATIONCHANGE`;
     - `EVENT_OBJECT_CLOAKED` and `EVENT_OBJECT_UNCLOAKED`.

     Only events about a whole top-level window (`OBJID_WINDOW`,
     `CHILDID_SELF`) count, plus a reorder reported on the desktop window.
     Carets, cursors and scroll bars do not.
   - **Schedule.** A pure module (`schedule`) decides when to check:
     - at most one check per 16 ms while every region is drawn;
     - a change is checked at once while some region is not drawn, so
       that becoming visible is never delayed;
     - a safety check every 2 s while some region is not drawn;
     - no wake-ups at all while everything is drawn and nothing happens.
   - **Display and session.** A hidden window receives
     `GUID_SESSION_DISPLAY_STATUS` (off, on, dimmed; dimmed counts as on)
     from `RegisterPowerSettingNotification`. It receives lock and unlock
     from `WTSRegisterSessionNotification`.
4. **The bias is towards drawing.** When the tracker cannot tell, the
   answer is `Visible` (or `Unknown`, which also draws):
   - a failed call;
   - a window it cannot read;
   - too many pieces;
   - the watched window missing from the Z order.

   A preview drawn for nobody costs work. A preview the user is looking
   at but that is not drawn is a bug.
5. **The UI bridge** is `crates/ui/src/exposure.rs`.
   - `Exposed` is an entity fed by a probe element (`Exposed::probe`)
     laid over the element whose visibility matters.
   - The probe turns its bounds into a `ClientRect`: logical pixels times
     the scale factor, rounded outwards.
   - It takes the HWND from GPUI's `HasWindowHandle` (raw-window-handle,
     already in the lock file through GPUI).
   - It notifies the entity on every change.
   - `Exposed::shows(window)` combines GPUI's visibility with the
     tracker's answer.
   - The Production tab's resource sampling uses it over the whole tab.
     The preview canvas will use it over the canvas, in a few lines shown
     in the module's documentation.
6. **Privacy.**
   - The tracker never reads a window's title or class, nor a process's
     name or path. It compares process ids only.
   - It logs counts and states only.

## What is not detected

These cases are known misses. All of them err towards drawing.

- **Translucent windows.** A window that DWM draws translucent (acrylic,
  Mica, a per-pixel alpha swap chain without `WS_EX_LAYERED`, a
  no-redirection-bitmap window) counts as opaque. A window covering ours
  this way makes the answer `Covered` although some of ours shows
  through. This is the one miss towards not drawing.
- **Shell and system bands.** Shell surfaces that are not top-level
  windows listed by `EnumWindows`, or are in a band above them, are
  ignored.
- **One display asleep.** `GUID_SESSION_DISPLAY_STATUS` describes the
  session's displays as a whole. One monitor of several turned off is not
  detected.
- **Our own windows.** Windows of our own process never count as cover.
- **Win+D.** The shell's desktop window is ignored, so "show desktop" is
  seen only through the windows it minimises or hides.
- **Linux and macOS.** Both answer `Unknown`, so only GPUI's own
  visibility applies.

## Checked on a real desktop

`crates/platform/tests/exposure_live.rs` does to a real Windows session
what the other tests do with fakes. It takes the desktop over and locks
it, so it only runs on a machine made for the run
(`.github/workflows/desktop-session.yml`), again whenever the tracker
changes. On Windows Server 2025, 2026-12-22 (run 51195606437):

- **A window of another process raised in Z order alone**, by
  `SetWindowPos` without being shown, moved, resized or activated: seen
  15 times out of 15, 3.0 ms after at the median and 3.1 ms at most.
  Windows reports it as `EVENT_OBJECT_REORDER` on the desktop window. An
  earlier version of the tracker did not count that event, and once
  noticed such a window only 2.3 s later, at an unrelated one.
- **The display turned off** (`SC_MONITORPOWER`): `DisplayOff` after
  36 ms, `Visible` 9 ms after it was turned on again.
- **The session locked** (`LockWorkStation`): `SessionLocked` after
  154 ms. Nothing there can unlock it again: the unlock notification is
  covered by a unit test only.

## Options considered

1. **GPUI visibility only.** It misses covered windows, displays turned
   off and locked sessions: the owner's main case.
2. **Polling the occlusion on a timer.** This is simpler, but it either
   wakes the CPU all the time or reacts late. Events with a slow safety
   check while hidden give immediate reactions and no idle cost.
3. **DXGI occlusion (`Present` returning `DXGI_STATUS_OCCLUDED`).** It
   belongs to the swap chain of GPUI's renderer, which the app does not
   own, and it says nothing about one region of the window.
4. **Our own tracker behind a port (chosen).** The Win32 code stays in the
   platform crate. The logic is pure and tested. Other platforms can
   follow later behind the same port.

## Consequences

- One more background thread while a region is watched. It sleeps when
  nothing changes.
- One more `UiServices` field (`exposure`), `Unknown` by default.
- **New `windows` crate features** in `openrecord-platform`:
  - `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`;
  - `Win32_System_LibraryLoader`, `Win32_System_Power`;
  - `Win32_System_RemoteDesktop`, `Win32_System_SystemServices`;
  - `Win32_UI_Accessibility`, `Win32_UI_HiDpi`,
    `Win32_UI_WindowsAndMessaging`.
- **New direct dependencies**, both already in the lock file:
  - `raw-window-handle` 0.6 in `openrecord-ui` (MIT OR Apache-2.0 OR
    Zlib);
  - `futures` as a dev-dependency of `openrecord-platform`.
- Views that gate their drawing on `Exposed` must redraw when it changes
  (`cx.observe`). A redraw is what restarts a loop that stopped.

## Compliance and license notes

No new third-party crate. `raw-window-handle` and `futures` were already
in `Cargo.lock`. `cargo deny check` passes.

## References

- [SetWinEventHook](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)
- [DWMWA_EXTENDED_FRAME_BOUNDS](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)
- [Power setting GUIDs](https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids)
- [WTSRegisterSessionNotification](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsregistersessionnotification)
