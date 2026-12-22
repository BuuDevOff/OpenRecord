# ADR-0148: Replay, Screenshot and the recordings library in the Production tab

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.7 (replay save, screenshot, recording library
  and remux), 11.3b (tooltips for Replay and Screenshot once enabled),
  11.6 (transport bar). Code: `crates/ui/src/media.rs` (the ports the
  views call), `crates/ui/src/views/production/capture.rs` (Replay and
  Screenshot), `crates/ui/src/views/production/library/` (the library),
  `crates/ui/src/views/production/controls.rs` (`OutputControls`, the
  status line). Builds on ADR-0121 (replay buffer), ADR-0122
  (screenshots, library, remux), ADR-0027 (Record and its "Show in
  folder"), ADR-0041 (the right rail's dock) and ADR-0126 (dismissal
  markers).
- **Amended by:** ADR-0228 (the library lists through the application's
  `RecordingLibrary` port, and Delete moves the files to the system's
  recycle bin instead of removing them for good).

## Context

ADR-0121 and ADR-0122 built the replay save, the screenshot, the library
listing and the remux as application services, and left their wiring in
the app open. The transport bar drew Replay and Screenshot disabled with
the missing piece named, and nothing in the window listed the
recordings folder. The UI sees application ports only (ADR-0002), the
composition root is edited by another lane, and a library offers a
second way to delete a recording besides the recovery report's
`RecoveryPort::discard`, which says it is the only one.

## Decision

1. **Ports in the UI crate.** `openrecord_ui::media` holds what the views
   call: `ReplaySaver` (save and return the file, or one sentence),
   `ScreenshotTaker`, `RecordingLister`, `RecordingRemuxer`,
   `RecordingFiles` (delete) and `FolderOpener` (open a folder, show a
   file). `ScreenshotService`, `RecordingLibraryService` and
   `RemuxService` implement theirs; the folder opener defaults to GPUI's
   platform calls, and tests give a fake. They sit in
   `UiServices::media` (`MediaServices`), every one optional, so a build
   or a computer without one keeps its control disabled with the reason,
   as before.
2. **Replay and Screenshot** save on the background executor, one save of
   each kind at a time, the control disabled meanwhile. The status line
   then says the file's name, never its folder, with "Show in folder",
   which looks for the file first and says when it was moved. The note
   stays under the pointer on Replay or Screenshot, since a click leaves
   the pointer there, and gives way after ten seconds or at the next
   Record or Go Live press, so the recorder's and the stream's own
   sentences (a low disk, a stop on their own) are not hidden.
   The views log nothing about these files.
3. **The library** is a dock of the right rail (ADR-0041), opened by a
   Library button where the bar has room (1360 px and wider, measured by
   the headless bar test with a stream, a recording and Retry) and by
   Ctrl+Shift+L (Cmd+Shift+L on macOS) everywhere. It reads the folder
   when it opens, on Refresh and after each step, passing the recorder's
   running file and the outputs in progress as being written. A row shows
   name, age (UTC date after a week: the interface has no time zone of
   its own), duration, size and container, and offers Show in folder,
   Convert to MP4 for a finished fragmented MP4 (with Cancel), and Delete.
4. **Delete asks first.** The question names the file and says it cannot
   be restored; Keep takes the focus and Escape answers it. A file being
   recorded cannot be deleted. The adapter behind `RecordingFiles`
   removes the recording, its journal and its dismissal marker and
   refuses a file in progress. `RecoveryPort::discard` remains the only
   deletion the recovery report makes on its own judgement; the library's
   is a user's explicit choice of a file, after a question.

## Consequences

- The desktop composition root fills `MediaServices`; until it does the
  controls keep their reasons and the library says it is not available.
- A recording deleted from the library is gone, not in a recycle bin: no
  dependency here reaches the platforms' trash.
- The library re-reads the whole folder at each step; ADR-0063's index
  is still not built.

## Options considered

- **New application ports for the replay save and the deletion:** closer
  to ADR-0002's wording, but the lane owning the UI could not change the
  application crate, and the traits name nothing beyond what the
  application services already return.
- **The library as a Settings page:** reachable without room in the bar,
  but far from the Record control it follows, and the Settings pages
  were being reworked by other lanes; a shortcut covers narrow windows.
- **Move to the recycle bin:** safer, but needs a platform API or a
  dependency per platform; left for later.
