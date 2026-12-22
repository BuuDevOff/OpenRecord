# ADR-0228: The recording library port, its adapter and the recycle bin

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.6c.2b (the `RecordingLibrary` port), 2.6d
  (its adapter and wiring) and 8.7 (the recording library); ADR-0063
  ("The recording library index" and "Ports"), which this ADR carries out
  in part and departs from where said below; ADR-0122 and ADR-0148 (the
  library's listing and its Delete), ADR-0025 (the recovery scanner),
  ADR-0065 (platform ports).
- **Code:** `crates/application/src/ports/recording_library.rs`
  (`RecordingLibrary`), `crates/application/src/ports/recycle_bin.rs`
  (`RecycleBin`), `crates/application/src/stand_ins/recording_library.rs`
  (`InMemoryRecordingLibrary`, `InMemoryRecycleBin`),
  `crates/application/src/services/recording_library.rs` (`arrange`,
  `LibraryOrder`, `LibraryFilter`, `RecordingTrash`),
  `crates/recovery/src/library.rs` (`FileRecordingLibrary`),
  `crates/platform/src/recycle_bin.rs` and `recycle_bin/win32.rs`
  (`SystemRecycleBin`), `crates/ui/src/views/production/library/`,
  `apps/desktop/src/media.rs`.

## Context

The recordings library (ADR-0122, ADR-0148) listed the recordings folder
through an application service that mapped a recovery scan to entries,
reached by the views through a trait of the UI crate. ADR-0063 had
planned a `RecordingLibrary` port with `list()` over a `library.json`
index and `refresh(cancel)` to rebuild it; neither the port nor the
index existed. A repaired copy (`<stem>.recovered.<ext>`) was listed
with its name only: no size, no duration. The list had one order and no
filter. Delete removed the recording, its journal and its dismissal
marker for good; ADR-0148 left "Move to the recycle bin" for later.

## Decision

1. **The port lists a folder.** `RecordingLibrary::list(folder,
   in_progress) -> Result<Library, LibraryError>`, synchronous, never
   writing. The entry types (`Library`, `LibraryEntry`, `LibraryState`,
   `LibraryError`) move unchanged from the service to the port, and stay
   reachable from the service's module. ADR-0063's `list()` and
   `refresh(cancel)` over an index are not part of the port: the folders
   are the truth and nothing is cached yet. When the index is built, it
   comes with its own refresh; until then each list reads the folder.

2. **The adapter is in `openrecord-recovery`.** `FileRecordingLibrary`
   lists through the crate's own scanner (ADR-0025), which walks boxes and
   clusters without a decode. ADR-0063 called it a storage port; the
   adapter sits with the walker it uses, since an adapter may not depend
   on another adapter (ADR-0002). Repaired copies, which the scan names
   without reading, are now read by the same header walk, so a copy shows
   its size, modification time, duration, tracks and codecs.

3. **Order and filter are use cases.** `arrange(entries, order, filter)`
   sorts and filters what the port answered without reading the disk
   again. Orders: newest (the default), oldest, name (case ignored),
   largest, longest; a value not known sorts last and ties go by name.
   Filters: all, finished, repaired copies, needs attention (interrupted,
   unreadable, newer version), being recorded. The library view cycles
   them with two buttons under its toolbar; a new read keeps them.

4. **Delete moves to the recycle bin.** A new platform port,
   `RecycleBin { unsupported_on() -> Option<&str>, recycle(&[PathBuf]) }`,
   moves files in one operation, so one undo restores them together; a
   file not there is skipped. `RecordingTrash` refuses a file being
   recorded and hands the recording with its `.orjournal` and
   `.ordismissed` to the port. This replaces ADR-0148's permanent delete;
   the question now says the file goes to the Recycle Bin and can be
   restored from there.

5. **Windows: `IFileOperation` with undo.** `SystemRecycleBin` runs the
   operation on a thread of its own, initialised as a single-threaded
   apartment, as the interface requires. Flags: `FOF_ALLOWUNDO`,
   `FOFX_RECYCLEONDELETE`, `FOF_NOCONFIRMATION` (the library asked
   already), `FOF_SILENT`, `FOF_NOERRORUI`, `FOFX_EARLYFAILURE` and
   `FOF_WANTNUKEWARNING`. A file that cannot be recycled (its drive has
   no Recycle Bin, or it is larger than the bin may hold) is never
   destroyed silently: the shell asks first, as File Explorer does, and a
   "No" keeps the file and is reported as kept.
   Revised by ADR-0241: the volume is checked before the shell is asked,
   a progress sink stops any delete that would not recycle, and a delete
   for good is refused rather than left to the shell's question.

6. **Elsewhere: refused by name.** On macOS and Linux the port answers
   `Unsupported { system }` and the library's Delete is disabled with the
   reason. It never falls back to removing the files for good.

7. **Reveal stays with GPUI.** Show in folder keeps the platform call
   GPUI already makes (`reveal_path`); a second one through the port
   would do the same and could only be tested by opening the file
   manager. The view now looks for the file first, on the background
   executor, and says when it is no longer there.

## Consequences

- The UI's `RecordingLister` trait is gone: the views list through the
  application port.
- On macOS and Linux the library can no longer delete a recording; the
  recovery report's discard (ADR-0031) is unchanged.
- A large recording on a drive with a small Recycle Bin brings up the
  shell's own question; that window belongs to the shell, not to Open
  Record.
- The `library.json` index of ADR-0063 is still not built. (Built since,
  behind a port of its own: ADR-0322.)

## Options considered

- **Keep the permanent delete as a fallback on other systems:** the
  question would have to change with the system, and a fallback that
  destroys files is what the recycle bin is meant to avoid.
- **`SHFileOperationW`:** simpler, but limited to `MAX_PATH` and
  superseded by `IFileOperation`.
- **A progress sink refusing any delete that would not recycle
  (`PreDeleteItem` without `TSF_DELETE_RECYCLE_IF_POSSIBLE`):** no
  dialog, but implementing a COM interface needs `windows-core` as a
  direct dependency of the platform crate; the shell's own question
  gives the user the same choice.
- **The adapter in `openrecord-storage` over `Arc<dyn RecoveryPort>`:**
  no new code in the recovery crate, but it could not read the repaired
  copies' headers.

## Verification

- Order, filter and the trash use case: unit tests with the in-memory
  recycle bin (`services/recording_library/tests.rs`).
- The adapter: real recordings written to temporary folders and listed
  through the real scanner (`crates/recovery/tests/library.rs`), the
  folder checked unchanged, a whole repaired copy listed with its
  duration and tracks.
- The platform adapter: only the skip of missing files is tested; no
  test sends a file to the real Recycle Bin. The Windows operation, the
  shell's question for a file that cannot be recycled and the restore
  from the Recycle Bin are not verified by a test and need a check by
  hand.
