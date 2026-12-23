# ADR-0351: One copy of a settings file is kept per older format version

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.4 (versioned settings, migrations); ADR-0063
  (storage layout, whose rule 7 this changes), ADR-0014
  (`destinations.json`), ADR-0026 (`.v<n>` copies of the scenes).
- **Code:** `crates/storage/src/original.rs`.
- **Tests:** the unit tests of `original.rs`;
  `crates/storage/tests/going_back.rs`;
  `crates/storage/tests/contracts_storage.rs`.
- **Supersedes / superseded by:** changes rule 7 of ADR-0063, for the
  settings files other than the scenes.

## Context

Rule 7 of ADR-0063 copies a file in an older version to a free
`<file>.v<old version>[-n]` name before the first save that migrates it.
`destinations.json` and `workspace.json` are written in the lowest version
that holds what the user set up, so their version rises and falls as a
stream profile is added and removed, or a panel detached and closed. Every
rise looked like an update and left one more copy. After 1000 of them no
name was free, and the save was refused.

## Decision

1. Before a save raises the version of a file this build read, the file is
   copied to `<file>.last-v<old version>`. The next copy of that version
   replaces it, atomically. If the copy fails, the save fails.
2. A file this build cannot read keeps the names of ADR-0063,
   `<file>.v<version>[-n]` and `<file>.corrupt-<unix seconds>[-n]`. They
   are never replaced or deleted by Open Record, not even by a copy of the
   same version made under 1.
3. Nothing is kept of a file that was not there when its store opened: no
   other version of Open Record read it.
4. The scenes stay under ADR-0063 as it is. They are always written in the
   newest version, so an update leaves one copy.

## Options considered

- **Keep every copy and drop the oldest.** It deletes files under names
  that also hold what could not be read.
- **Always write the newest version.** The version would rise only at an
  update, but an older Open Record could no longer read a file that uses
  nothing new.
- **Keep only the first copy of each version.** Whoever goes back would
  find old settings instead of the last ones that version can read.

## Consequences

- Whoever goes back to an older version finds the newest file it can read
  under one name, and has to rename it: no version does it by itself.
- A copy can hold a channel or a layout removed since, until the next copy
  of that version replaces it (`docs/security/privacy.md`).

## Not done

- The names of rule 2 still stop at 1000, and the save is then refused.
  It takes about as many switches between two versions of the app.
- The tests ran on Windows when this was written.
