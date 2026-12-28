# ADR-0197: Source statuses in the source tree and the inspector

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4 (camera hotplug and reconnect), 4.5b (source
  loss), 4.10 (protected content), 5.4 (source inspector); ADR-0028 (what
  the program preview draws), ADR-0076 (window capture, a closed window
  reported as source loss), ADR-0132 (protected content and capture
  consent), ADR-0144 (the source inspector), ADR-0164 (video device
  settings and polled hotplug).
- **Code:** `crates/application/src/ports/source_status.rs`
  (`SourceStatus`, `SourceStatusPort`, `CaptureProtection`,
  `ContentProtectionProbe`),
  `crates/application/src/services/source_status.rs`
  (`PreviewSourceStatus`, `SourceReconnects`, `ReconnectCursor`,
  `video_device_status`), `ProgramCanvas::with_reconnects`,
  `crates/capture/src/windows/protection.rs`
  (`WindowsContentProtection`); in the UI,
  `views/production/scenes/source_status.rs` (`statuses_port`) and
  `views/production/inspector/status.rs`.
- **Supersedes / superseded by:** none.

## Context

The preview already said which sources it does not draw, and why, as one
line over the stage (`PreviewStatus::Running::not_drawn`). Nothing told
the user, at the source itself, that a window had closed, that a display
was waiting for its first picture, or that a window was black because it
protects its content. A lost source stayed lost: its input reopens only
when the scene stops and starts showing it, or when its settings change.

`ports/program.rs` is frozen and the views build `NotDrawn` and
`PreviewStatus` by hand, so the status cannot be a new field there. The
program preview's service is another lane's, so the scene inputs it holds
cannot be wired from here either.

## Decision

### 1. One status per source, typed

`SourceStatus` is `Open`, `Waiting` (being opened, or no first picture
yet), `Protected` (the system draws the window black, ADR-0132),
`Excluded` (the window is left out of capture), `AwaitingDevice` (a camera
or capture card unplugged or stopped; it comes back by itself, ADR-0164),
`Lost { reason }` (a window closed, a display or device gone, a capture
that could not open; Reconnect tries again) and `NotDrawn { reason }`
(a setting to choose, a kind this build does not draw). Reasons are the
application's own sentences; no status carries a window title, a device
name, a capture key or a file path.

### 2. Read from what the preview reports

`PreviewSourceStatus` implements `SourceStatusPort` over the scene
service and the preview's port; the views build it from the scenes and
the preview of `UiServices`, so they get statuses without any change to
the composition root. While the preview runs, the active scene
is laid out with the sizes the preview drew it with: a source with a
layer is `Open`, one the layout could not size is `Waiting`, and one the
preview names in `not_drawn` is `Lost` when it is a display or window
with a target that delivered no picture, and `NotDrawn` otherwise (the
layout's own reasons, compared with `Skipped::reason`, never make a
source lost). An open window source asks a `ContentProtectionProbe`
whether the system draws it black or leaves it out. **Amended
2026-12-28:** so does one still `Waiting`, since Windows 11 sends no
picture at all of a window protected before its capture starts. While the preview is
stopped or unavailable no source has a status, so a stale "lost" is never
shown. A hidden item, or a source of another scene, has none.

The camera's states come from its reconnect link: `video_device_status`
maps `LinkState` (Idle, Opening, Active with and without a first frame,
Lost, Stopped and why) to a status. Nothing drives a link in the app yet,
so this mapping is used by tests only.

### 3. Reconnect

`SourceReconnects` holds how many times each source was asked for. Each
holder of scene inputs keeps a `ReconnectCursor`, which sees each request
once, from its creation on; `close_asked` closes the asked inputs that
the scene still needs, so the holder's next `Inputs::reconcile` opens
them again. The program canvas takes one with `with_reconnects`. The
program preview has to do the same in its draw (see Consequences).
`SourceStatusPort::reconnect` returns `false`, and the views grey out
Reconnect with the reason, when no `SourceReconnects` was given.

### 4. Protection on Windows

`WindowsContentProtection` parses a window key, checks the window still
exists and belongs to the same process, and reads
`GetWindowDisplayAffinity`: `WDA_MONITOR` is drawn black, and
`WDA_EXCLUDEFROMCAPTURE` left out. It only reads, as ADR-0132 allows;
DRM-protected video is not visible to it. Other systems use
`NoContentProtectionProbe`.

### 5. The views

The rail reads the statuses once a second (`STATUS_INTERVAL`) and is
drawn again only when they changed. A row whose source is not simply
open gets an icon (Info for Waiting, Warning otherwise, in the error
colour for Lost) with its status in a tooltip and in the row's
accessible description; the item's menu starts with the status line and,
for a lost source, Reconnect. The inspector shows a status line under its
heading, with a Reconnect button (a Tab stop) for a lost source when the
build can reconnect, and reads it once a second while open.

## Options considered

- **A field on `PreviewStatus` or `NotDrawn`.** Rejected: the port is
  frozen and the views build both by hand.
- **Matching the reason sentences.** Rejected: a reworded sentence would
  silently change a status. The kind of the source and whether it
  delivered a picture decide instead.
- **Reconnect by restarting the preview.** Rejected: it would close and
  reopen every capture of the scene, and the recording's canvas would
  not follow.
- **Telling a black window from its pixels.** Rejected: a black window is
  not a protected one, and ADR-0132 says a black frame is not a lost
  source.

## Consequences

- In the app today the tree and the inspector show Open, Waiting, Lost
  and Not shown from the preview, with no change to `main.rs`.
- Pending in files other work holds: `UiServices` gaining
  `source_reconnects` and `content_protection`, which `statuses_port`
  passes on (the tests hand them over through a test-only global until
  then); `main.rs` creating one `SourceReconnects` for those services, the
  program preview and `ProgramCanvas::with_reconnects`, and setting the
  probe to `WindowsContentProtection` on Windows; the program preview
  keeping a `ReconnectCursor`, calling `close_asked` before its
  `reconcile` and drawing again when a request arrives. Until then
  Reconnect is greyed out with the reason and no window reads as
  protected in the app.
- A display or window source whose capture is missing from the build
  (`capture_unavailable`) reads as lost, and Reconnect will not help.
- Not done: camera sessions in the scene inputs (so `AwaitingDevice` is
  never shown in the app), a status for sources of nested scenes beyond
  what the preview draws of them, and localized texts (the scenes rail
  and the inspector are English only, like the rest of them).

## Owner test plan

Once the pending lines are in `main.rs` and the preview:

1. Add a window source of a Notepad window, close Notepad: within about a
   second the row shows a warning icon; its tooltip and its menu say
   "Lost: The window was closed."
2. Open Notepad again and choose Reconnect in the row's menu: the icon
   goes away and the window is drawn.
3. Select the source and press Alt+Enter: the inspector says "Open: Its
   picture is drawn." under its heading.
4. Capture a window of an application that protects its content (a
   password manager or a DRM-capable player that sets display affinity):
   the row says Protected or Excluded.

Tested with fakes only (preview, capture port, protection probe), in
GPUI's headless test window; nothing was looked at on screen and no
protected window was captured.
