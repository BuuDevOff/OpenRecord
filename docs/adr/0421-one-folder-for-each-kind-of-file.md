# ADR-0421: One folder for each kind of file

- **Status:** Accepted (owner, 2026-12-29)
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0027 (the recordings folder), ADR-0084 (the emergency
  reserve), `TASK.md` 8.1.
- **Code:** `crates/application/src/services/recordings_folder.rs`
  (`MediaKind`), `apps/desktop/src/main.rs`, `apps/desktop/src/media.rs`.

## Context

Recordings, clips and screenshots all went straight into the recordings
folder. The owner asked for a folder for each.

## Decision

- Inside the recordings folder, recordings go to `Record`, clips to `Replay`
  and pictures to `Screenshot`. The names are the same in every language: they
  are paths, and changing the language must not move anything.
- A folder chosen in Settings gets the same three. The setting still names the
  folder that holds them, and **Open folder** opens it.
- **One folder per game** stays, inside `Replay`.
- What each folder is named after is still asked at every start; a folder that
  cannot be made fails the start, as before.

## Consequences

- Files made before stay where they are. The Library, the screenshots and the
  recovery scan read the whole recordings folder with its subfolders, so old
  and new files are listed together.
- The emergency reserve is held in the folder of what is being written, on the
  same drive.
