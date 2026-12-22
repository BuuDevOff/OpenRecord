# ADR-0166: Canvas preview switches and fullscreen projectors

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5 (per-canvas preview enable/disable,
  fullscreen projector, studio mode and transitions); ADR-0130 (canvas
  set and idle canvases), ADR-0028 (program preview), ADR-0034 (exposure
  of the preview), ADR-0040 (headless GPUI tests), ADR-0078 (studio
  mode).
- **Supersedes / superseded by:** none.

## Context

ADR-0130 decided that a canvas runs only while an output reads it or its
preview can be seen, and `plan()` takes the canvases "whose preview can
be seen". Nothing let the user turn a canvas's preview off, so a
streamer who only needs the PC preview still paid for drawing the Mobile
one whenever it was on screen. The item also asks for a fullscreen
projector: one canvas or one scene shown alone on a display of the
user's choice (a second monitor facing the presenter, a confidence
monitor, a capture card's input), closed with Escape.

Constraints:

- A switched-off preview must cost nothing: no drawing, no capture
  opened for it alone, and its port not even read.
- Opening a window is a side effect of the window system; the tests must
  never open a real one (owner rule) and the window system's context
  (`gpui::App`) is neither `Send` nor `Sync`.
- GPUI 0.3.0 opens windows asynchronously (`App::open_window` returns a
  task), on a display chosen by `WindowOptions::display_id`, fullscreen
  with `WindowBounds::Fullscreen`.
- Display names can identify the user's hardware and must not be logged.

## Decision

### Preview switches (`services::canvas_previews`)

- `PreviewSwitches` keeps the canvases whose preview is switched off;
  every preview is on until switched off, and removed canvases are
  forgotten.
- `PreviewSwitches::previews(set, shown, projected)` gives
  `CanvasDemand::previews`: enabled canvases shown with their preview
  on, and enabled canvases a projector shows whatever their switch. A
  switched-off canvas that no output reads is therefore idle in the plan:
  its captures are not listed and none is opened.
- `CanvasPreviews` drives one `ProgramPreview` port per canvas: a
  switched-off canvas's port is never started or read, and switching off
  a running preview stops it at once (closing the captures it opened).
- The switch never stops an output: a recording, stream or projector of
  that canvas keeps running.

### Projector model (`openrecord_domain::projector`)

- `ProjectorSource` is a canvas (what it sends out, its Program in studio
  mode) or one scene drawn at a canvas's size.
- `Screen` is a connected display: an opaque `ScreenKey` whose `Debug`
  hides it, its desktop bounds and whether it is primary. Screens are
  named for the user by position only ("Display 2 (1920 × 1080)").
- `Projectors` opens a projector only on a connected screen, for an
  enabled canvas of the set, and an existing scene. One projector per
  screen: opening on an occupied screen replaces the former one (two
  fullscreen windows on one screen hide each other). `reconcile` closes
  projectors whose screen was disconnected, canvas removed or disabled,
  or scene removed, and says why. Identifiers are never reused.

### The window port and the service

- `ports::projector::ProjectorWindows` lists the screens and opens or
  closes a projector window. It is not `Send`/`Sync`; the service takes
  it by `&mut` for each call instead of owning it, so the GPUI adapter
  can borrow `&mut App` for one call.
- `services::projectors::ProjectorService` keeps the model and the
  windows in step: a replaced projector's window closes first; a window
  that fails to open leaves no projector; `window_closed` forgets a
  projector whose window closed by itself without closing it again.

### The GPUI view and adapter (`crates/ui`, `views::projector`)

- `ProjectorView` is the window's root: black, the picture fitted to the
  canvas's aspect ratio and centred. It takes the focus; Escape (without
  modifiers) closes it. It starts its frame feed (a `ProgramPreview`) at
  the picture's size in physical pixels, polls it about 60 times a
  second, and stops it once when it closes or is released. Every feed
  call and the copy of each new frame run on the background executor,
  as the preview stage's do, since `stop` waits for captures to close.
- `GpuiProjectorWindows` is the adapter: screens from `App::displays`
  (key: the display's UUID, or its GPUI number), a window opened with
  `WindowBounds::Fullscreen(display.bounds())`, `display_id`, no title
  bar and an opaque background. Since GPUI opens windows asynchronously,
  a projector's slot is `Opening` until the window exists; a projector
  closed meanwhile has its window closed as soon as it arrives, and a
  window that fails to open drops its projector.
- `ProjectorHost`, a GPUI global, holds the service, the slots and the
  feed factory (`FeedFactory`, given by the composition root), and
  offers `open`, `close`, `close_all`, `reconcile`, `screens`,
  `projectors` and `projected_canvases`. Window closes from inside are
  deferred so they never update the window being dispatched.

## Options considered

### Option A: model in the domain, port passed per call, GPUI adapter (chosen)

- Pros: every rule is unit-tested without windows; the adapter is tested
  on GPUI's test platform (no real window); the composition root only
  installs the host.
- Cons: the port's `open` cannot report GPUI's asynchronous failure
  synchronously; it is reported later as a closed projector.
- License: no new dependency.

### Option B: open projector windows straight from the view code

- Pros: less code.
- Cons: the rules (one per screen, closing on unplug or canvas removal)
  live in UI code and need a window to test.
- License: no new dependency.

### Option C: a preview switch stored in the canvas set

- Pros: saved with the canvases.
- Cons: changes the canvas set, its stored format and every reader of it
  for a view choice; the switch is not a canvas setting.
- License: no new dependency.

## Consequences

- Positive: a canvas preview can be switched off at no cost, proven with
  counting ports (preview port, capture list, capture opener) and
  through the canvas plan; projectors open on a chosen display, close
  with Escape and follow display, canvas and scene changes; no test opens
  a real window.
- Negative: the switches are kept for the session only; the projector's
  feed polls instead of being woken by the feed's frame subscription. No
  feed draws what a projector asks for yet: `ProgramPreviewService` draws
  the active scene on one canvas size, so a scene projector, or a canvas
  other than the one that service is configured for, would show the
  wrong picture until a feed per source exists. Two paths have no test:
  the window system's own close (GPUI's test platform does not expose a
  should-close simulation) and a window GPUI fails to open.
- Follow-up, not done here: saving the switches in the preferences; a
  switch beside each canvas in the preview stage; a projector menu (on a
  canvas and a scene) listing the screens; the composition root
  installing `ProjectorHost` with a feed per projector (a
  `ProgramPreviewService` at the projected canvas's size, or the program
  pipeline's frames); calling `reconcile` when displays change; a
  studio-mode Preview projector; hiding the pointer over a projector.

## Compliance and license notes

None: no dependency is added.

## References

- GPUI 0.3.0: `App::open_window`, `WindowOptions::display_id`,
  `WindowBounds::Fullscreen`, `PlatformDisplay::uuid`.
- ADR-0130, section "What runs".
