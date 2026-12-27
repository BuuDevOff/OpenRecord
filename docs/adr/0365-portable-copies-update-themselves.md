# ADR-0365: Portable copies update themselves

- **Status:** Proposed
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 14.8; ADR-0036 (the update check and the
  installer), ADR-0314 (one running Open Record).
- **Code:** `crates/updates/src/portable.rs`,
  `crates/updates/src/installer.rs`, `apps/desktop/src/main.rs`.
- **Supersedes / superseded by:** replaces the point of ADR-0363 that a
  copy the setup did not install opens the release page; the rest stands.

## Context

Yes in the update question opened a web page in a portable copy: the user
then had to download, unpack and replace the files. The owner asked that an
update be proposed, then install by itself.

## Decision

- A portable copy on Windows downloads the release's
  `OpenRecord-<version>-windows-x64.zip` and checks its SHA-256, as the
  installer's is checked. The guards of ADR-0036 hold: nothing is replaced
  while a recording or a stream runs.
- The archive is unpacked with the `tar.exe` of Windows, called by its full
  path, into a folder beside the program. The files of the running version
  are renamed into that folder and the new ones take their place. If one
  move fails, all are undone. Files that are not in the release are not
  touched, and a renamed program keeps its name.
- The new program is started and waits until the old one has ended, at most
  60 seconds, so that the one-instance rule does not turn it away. The old
  files are removed at the next start.
- A copy whose folder cannot be written to still opens the release page.

## Consequences

- Yes installs the update in both kinds of copies.
- Version 0.1.0-alpha.2 and older do not have this: their portable copies
  open the page once more.
- The replacement and its undoing are tested on files. An update from one
  published version to the next has not been run yet.

## Alternatives considered

- **Run the setup from a portable copy:** it would install a second copy
  elsewhere and leave the old one in place.
- **A separate updater program:** one more file to ship and to replace;
  Windows allows a running program to be renamed.
- **A zip crate:** a new dependency for what Windows has.
