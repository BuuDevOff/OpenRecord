# ADR-0423: The journal of a whole recording is removed

- **Status:** Accepted (owner, 2026-12-29)
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0070 (containers), ADR-0176 (file splitting),
  `docs/guide/user/recovery.md`.
- **Code:** `apps/desktop/src/recording/finish.rs`,
  `apps/desktop/src/recording/replay.rs`.

## Context

Every recording had a `.orjournal` file next to it, for ever. It serves when a
recording is cut short. Next to a finished file it is only clutter.

## Decision

- When a recording ends well, its journal is removed. "Well" means that the
  stop was clean, that the file was finished in its final form when its
  container asks for it, and that the journal's last record says so and is on
  the disk.
- The same for each part of a split recording, once the whole recording is
  stopped, and for clips.
- In every other case the journal stays: the app or the computer stopped, the
  disk was lost, the file could not be finished.
- A journal that cannot be removed is a warning in the log, nothing more.

## Consequences

- The Library and the recovery scan already took a file without a journal that
  reads to its end for a whole one, so nothing is lost by its absence.
- Journals of recordings made before stay. They can be deleted by hand next to
  a recording that plays.
