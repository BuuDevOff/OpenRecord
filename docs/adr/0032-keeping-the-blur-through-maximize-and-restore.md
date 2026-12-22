# ADR-0032: Keeping the blur through maximize and restore

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.2 (themes, opacity and blur); ADR-0002
  (hexagonal architecture), ADR-0004 (GPUI pin), ADR-0034 on branch
  `feat/preview-exposure` (not merged; it defines the same
  `NativeWindow` type).
- **Supersedes / superseded by:** none

## Context

The owner reported that the window loses its blur for a moment when it
is maximized with the title bar button and when it is restored. With the
glass at low opacity (their settings: Acrylic, opacity 25 %, blur 20 %),
whatever lies behind the window shows sharp through it.

GPUI 0.3 asks the compositor of each system for its native blur: on
Windows the accent acrylic (`SetWindowCompositionAttribute`) for
`Blurred` and the DWM system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`) for
Mica; an `NSVisualEffectView` on macOS; the KDE blur protocol on
Wayland. Only the compositor can blur what lies behind a window; the app
never sees those pixels.

Measurement on Windows 11 (build 26300, NVIDIA GeForce RTX 3090 Ti,
3440 x 1440): striped forms placed directly under a topmost Open Record
test window, one outside the normal window but inside the maximized one
(maximize) and one inside the normal window (restore); the sharpness of
each region is the mean absolute Laplacian of its luma, read with
`BitBlt` every ~15 ms. Bare stripes read about 130, the same stripes
seen through the blurred window 3 to 6; above 6 counts as sharp. Every
run cycles maximize and restore three times in one instance, with
`SC_MAXIMIZE` and `SC_RESTORE` posted to the app's own window.

- Accent acrylic, the app as it was (release build of `75ec301`, four
  runs): after a maximize the stripes stay sharp (about 43) for 135 to
  173 ms; after a restore for 33 to 322 ms. Debug and release builds
  measured the same, so the time is the compositor's, not the app's
  frame time. Mica showed the same after a maximize (about 150 ms).
- No capture or preview restarts during a resize (the capture log shows
  one start and one stop per instance).
- Re-applying GPUI's backdrop after each resize changed nothing.

## Options

1. **DWM's own acrylic** (`DWMSBT_TRANSIENTWINDOW`, with GPUI's surface
   kept clear through its Mica path). No sharp sample after any
   maximize, 23 to 32 ms after a restore. But it is another material: a
   black/white flip of the form behind the window (read 1.2 s after each
   flip) moves the window's mean luma by 0.9 where the accent acrylic
   moves it by 41.8 in the same run; and once the window loses the focus
   the material turns to a solid colour (0.0, against 22.7). Open Record
   is out of focus most of the time while someone plays or streams, and
   the see-through glass is its look. Rejected.
2. **Both at once** (accent acrylic and DWM's acrylic): the gaps stay
   (153 to 166 ms after a maximize, 310 ms after a restore). Rejected.
3. **No compositor animation while blurred**
   (`DWMWA_TRANSITIONS_FORCEDISABLED`): the window changes size at once
   and the compositor never drops the blur. Set on the old build from
   outside, then by the app itself: no sharp sample over three maximize
   and three restore cycles, with the accent acrylic unchanged (the flip
   moves the luma by 46.9). Chosen.

## Decision

- A port, `ports::window_backdrop::WindowBackdrop`, with one call,
  `animate_resizes(NativeWindow, bool) -> bool`: whether the compositor
  animates the window's size changes. `ToolkitBackdrop`, the default,
  declines. `NativeWindow` has the same shape as the one ADR-0034 adds on
  its branch; merging both keeps one.
- The platform adapter `SystemWindowBackdrop` sets
  `DWMWA_TRANSITIONS_FORCEDISABLED` on Windows (`backdrop/win32.rs`, the
  crate's fourth FFI module, same unsafe policy as ADR-0027). It
  declines on macOS and Linux, whose compositors are expected to keep
  their blur through resizes; that is not verified on those systems.
- The UI turns the animation off while the backdrop is blurred (Acrylic
  or Mica) and back on when it is opaque or clear, at startup and on
  every appearance change, asking again only on a change. It reads the
  window's handle through `raw-window-handle`, which GPUI implements and
  does not re-export (already in the lock file through GPUI).
- The app draws its own transition instead (owner request,
  2026-12-13): each time the window is maximized, restored, or enters or
  leaves full screen, by its button or by a double-click on the title
  bar, the window's surface settles from 96 % of its size and 70 %
  opacity to full in 240 ms (ease-out quint). GPUI has no scale
  transform for a tree of elements, so the surface is inset by the share
  it lacks; the wrapper stays when settled, so the element tree and its
  state never change. It plays where the compositor does not animate the
  change itself: on Windows while the backdrop is blurred, and on macOS
  and Linux, where the adapter declines. On Windows with an opaque or clear
  backdrop the compositor animates, and the settle holds, as it does when
  the system asks for reduced motion. Around an opaque surface its margin
  takes the window's colour: the system shows the desktop through pixels
  the app does not paint.
- The whole empty title bar moves the window and maximizes or restores it
  on a double-click, through the system: the space above and between the
  tabs, which was client area, is a drag area too, and each tab occludes
  it so a press on a tab only picks the tab. On macOS the drag areas
  already call GPUI's title-bar double-click.

## Consequences

- On Windows, while the backdrop is blurred, the window opens, closes,
  minimizes, maximizes and restores without the compositor's animation:
  the attribute covers all of the window's DWM transitions. The app's
  own settle replaces the maximize and restore animation.
- GPUI answers `WM_NCHITTEST` from the last pointer position it saw,
  not from the message's point. Checked by moving GPUI's pointer to each
  point first (a posted `WM_MOUSEMOVE`): caption across the empty bar,
  above and between the tabs included, client on the tabs, and the
  minimize, maximize and close codes on the buttons, normal and
  maximized. A posted `WM_NCLBUTTONDBLCLK` on the bar maximized the
  window and a second one restored it.
- The settle redraws the window for 240 ms with a relayout per frame,
  then nothing: an idle window draws nothing.
- Not verified: macOS and Linux (the adapter declines there; the settle
  and the title bar are the only changes, and their compositors may also
  animate a zoom), Windows 10, other GPUs, a real pointer's
  double-click, and a machine under heavy load, where the owner saw the
  blur missing for longer.

## Sources

- `DwmSetWindowAttribute`:
  <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmsetwindowattribute>
- `DWMWINDOWATTRIBUTE` (`DWMWA_TRANSITIONS_FORCEDISABLED`,
  `DWMWA_SYSTEMBACKDROP_TYPE`):
  <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute>
- `DWM_SYSTEMBACKDROP_TYPE`:
  <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type>
- GPUI 0.3.0 sources: `gpui_platform_windows/src/window.rs`
  (`set_background_appearance`), `gpui_platform_windows/src/events.rs`
  (`handle_hit_test_msg`, non-client double-clicks),
  `gpui_platform_macos/src/window.rs` (`NSVisualEffectView`),
  `gpui_platform_linux/src/linux/wayland/window.rs` (KDE blur).
