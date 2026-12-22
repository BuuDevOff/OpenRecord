# ADR-0206: Native file dialogs, notifications, clipboard and window placement

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.3 (native file dialogs, clipboard,
  notifications, shortcuts, DPI scaling, multi-monitor, accessibility
  and window lifecycle); ADR-0014 and `TASK.md` 3.4b (the preferences
  file), ADR-0040 (headless GPUI tests), ADR-0118 (localization).
- **Code:** `crates/ui/src/native/file_dialog.rs`,
  `crates/ui/src/native/clipboard.rs`,
  `crates/ui/src/native/notifications.rs`,
  `crates/ui/src/views/shell/placement.rs`,
  `crates/ui/src/views/shell.rs`, `crates/ui/src/views/title_bar.rs`,
  `crates/ui/src/views/production/capture.rs`,
  `crates/application/src/ports/preferences.rs` (`WindowPlacement`),
  `crates/storage/src/preferences.rs` (format 16).

## Context

Every view that chose a path called GPUI's `prompt_for_paths` or
`prompt_for_new_path` itself and read the nested
`Result<Result<Option<…>>>` its own way: nine call sites, each with its
own reading of a cancel, a closed window and a dialog that did not open.
Nothing told the user about events that finish away from where they
look (a replay saved by a shortcut, a remux, a channel that dropped)
other than a status line that is replaced at the next sample. Nothing
put text on the clipboard but the text field. The main window opened
centred at 1440 × 900 at every start, wherever the user had left it.

## Decision

### 1. One file dialog abstraction

`native::file_dialog` offers `pick_paths(OpenRequest)`, `pick_path` and
`pick_new_path(directory, suggested_name)`. Each returns a future of
`Picked<T>`: `Chosen(T)`, `Cancelled` (the user cancelled, chose
nothing, or the dialog went away with its window) or `Failed` (the
dialog did not open; its error is dropped, as it may hold a path).

By default the requests go to GPUI's path prompts, so GPUI's test
platform still answers them (`simulate_path_prompt_response`,
`simulate_new_path_selection`) and existing tests keep working. A test
may install `FakeFileDialogs` as a GPUI global: it answers at once with
queued answers and keeps every request, so a test can check the prompt
label, the folder and the suggested name.

### 2. Notifications and the notification centre

`native::notifications` holds a pure `Centre`: the latest 50
notifications, newest first, with a count of those not seen. A
notification has a tone (done, info, warning, failure), a title that
says what happened, an optional body that says what to do, and optional
details (an error's whole message, at most 4 KiB) for Copy details.

The shell owns a `Notifications` entity, registered as a global so that
any view posts with `notifications::post(notification, cx)`. It draws:

- toasts in the lower right corner of the window's content, at most
  three, newest at the bottom, for 6 s (12 s for a failure), each with
  a Hide button; they give way to the centre while it is open;
- the centre's panel under the title bar, opened by a button placed
  after the tabs (an Info icon with a badge of unseen notifications),
  with Dismiss per notification, Clear all and Close.

From the keyboard, Ctrl+Shift+N (Cmd+Shift+N on macOS) opens and closes
the centre from anywhere in the window and puts the focus on Close;
Clear all and each card's Copy details and Dismiss (Hide on a toast)
are Tab stops with the shared focus ring while they are drawn, and
Escape closes the panel. Closing gives the focus back to where it was
when the panel opened (or lets it go when that was the notifications),
and a toast or card that goes while one of its buttons has the focus
lets it go too, so that the view under it takes it back with its
shortcuts. The button itself is not a Tab stop, so that the title bar
keeps its single stop (the tab bar) and the Tab walks of the views stay
as they are; its accessible description says the shortcut. The
Production view, which takes the focus back when it is elsewhere, is
told about every stop; there is one set per card place (3 toasts, 50
in the list), made once.

Times are read from GPUI's executor clock, so the expiry is tested with
the test clock. Code on other threads posts to a `NotificationInbox`
(`Send + Sync`, bounded to 50), which the entity empties every 500 ms
on the UI thread; `UiServices` is to carry it for the composition root
(see Consequences).

A saved replay, or the reason it was not saved with that reason as its
details, is posted from the Replay control, and a conversion to MP4 of
the recordings library, done or failed (not when cancelled), from the
library. A channel that dropped (`Live` to `Reconnecting`, or live,
connecting or reconnecting to `Failed`) is found by
`native::stream_watch`: the window's notifications read
`StreamStatusPort::statuses` every second on the background executor,
whichever tab is shown, and compare two reads with a pure function. A
channel is said once, at its change; the channels that dropped the
same way at the same read share one notification. A stop the user asked
for is not a drop. Its title and body are on the catalog (English and
French, `notifications.stream.*`), with the reason the channel rows
give; Copy details holds the reason in English, for a report. Reading
the port rather than the Production view's samples keeps it working
while Settings is shown, at the cost of a second read per second of a
port that never waits.

### 3. Clipboard

`native::clipboard::copy_text` puts text on GPUI's clipboard. Copy
details uses it, and the recordings library's Copy name, which copies
the recordings folder's name, never its path. What is copied is never
logged.

### 4. Window placement across restarts

`PreferencesStore` gains `window_placement` and
`save_window_placement`, with defaults that keep nothing.
`WindowPlacement` is plain data: the restored bounds in whole logical
pixels in the desktop's coordinates (sides 1 to 32768, corners within
32768 of the origin), whether the window was maximized, and the display's
persistent identifier (`PlatformDisplay::uuid`) when the platform gave
one. The JSON store writes it as `window` in preferences format 16;
format 15 files read as never moved, and a value out of bounds makes the
file corrupt as other invalid values do. An unchanged placement does not
touch the disk.

The shell observes the window's bounds, notes each change and saves once
the window rests for one second, and at quit or close when a change is
not saved yet.

`placement::restore(saved, screens, min_width, min_height)` is pure. Its
display is the one with the saved identifier, else the one the saved
bounds cover most. On it, a window wholly within the usable area (without
the taskbar) and at least the minimum size opens where it was; otherwise
it is clamped, and shrunk if need be, onto that display. When no display
matches and none is covered, the window is centred on the primary
display. The result always has its centre on the chosen display, which
is what GPUI's Windows platform checks (`check_given_bounds`) before it
accepts bounds for a display; the display must be passed in
`WindowOptions::display_id` with the bounds.

## Consequences

- The window opening in `crates/ui/src/app.rs` is not changed here: it
  must call `Shell::restored_window(MIN_WIDTH, MIN_HEIGHT, cx)` and, when it
  answers, use its `WindowBounds` and `display_id` in place of the
  centred bounds. Until then the placement is saved but not used.
- The composition root (`apps/desktop/src/main.rs`) must set
  `UiServices::notifications` to an inbox and post the automatic
  remux's result to it; until then only the UI thread's own events are
  posted.
- Every view now chooses paths through `pick_*`; only
  `native::file_dialog` calls GPUI's path prompts.
- The other notifications (the replay, the conversions, the centre's
  own labels) are in English: `native/notifications.rs` and their
  callers' texts are not on the catalog (ADR-0118) yet; the dropped
  channel's are.
- With displays of different scales, GPUI keeps logical positions per
  display; a corner saved on one display can come back a few pixels
  away. Not checked on real monitors, nor with a monitor unplugged; no
  window was opened for this work.
- Not covered: shortcuts beyond the existing ones, DPI changes while
  running, accessibility of the new panel with a screen reader.
