# ADR-0322: The recordings library keeps an index in the data folder

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.6d and 8.7; ADR-0063 ("The recording library
  index"), which this ADR carries out and departs from where said below;
  ADR-0228 (the library port, which left the index for later), ADR-0025
  (the recovery scanner), ADR-0002 (ports and adapters).
- **Supersedes / superseded by:** none
- **Code:** `crates/application/src/ports/library_index.rs`
  (`LibraryIndex`), `crates/storage/src/library_index.rs`
  (`FsLibraryIndex`), `crates/storage/src/paths.rs` (`data_dir`),
  `crates/recovery/src/library.rs` (`FileRecordingLibrary::with_index`)
  and `scanner.rs` (`scan_unknown`), `apps/desktop/src/media.rs`.

## Context

Each time the recordings library is shown, it reads the headers of every
recording of the folder: a fragmented MP4 is walked fragment by fragment,
so a list costs more with each hour recorded. ADR-0063 decided on a cache,
`library.json`, and ADR-0228 wrote the port without it.

## Decision

1. **A port of its own.** `LibraryIndex { recordings(folder),
   replace(folder, recordings) }`, which never fails: an index that
   cannot be read or written costs reading the recordings again.
   `FileRecordingLibrary` uses it when it is given one. The library port
   is unchanged and has no `refresh`: every list looks at the folder and
   refreshes the index.
2. **The folder decides.** Each list goes through the folder and opens
   every recording for its length and modification time. A recording is
   taken from the index only when both, and those of its recovery
   journal, are the ones it was read with. One that is gone, or that is
   being recorded, is not taken from it.
3. **Finished recordings and repaired copies only.** Interrupted,
   unreadable and newer ones are read each time: they are few, and their
   state may change without the file. So is a recording changed within the
   scanner's recent window (15 seconds), whose next change could carry the
   same modification time on a coarse file system.
4. **The file** follows ADR-0063's shared rules: the versioned envelope
   `openrecord.library`, atomic writes, a corrupt file set aside, a newer
   or oversized one (over 16 MiB) left alone with the index kept in memory
   for the run. It is written only when a list changed what it holds.
5. **Entries carry the version of Open Record that read them** and are
   dropped by another one: a version may read more in a recording than the
   last did.
6. **Departures from ADR-0063:** no identifiers for the folders or the
   recordings, since nothing refers to one yet (thumbnails are not built);
   the state is not written, since only finished files are; and the 8
   folders listed last are kept.
7. **`data_dir()`** is ADR-0063's data directory. A run that keeps its
   settings in memory writes no index.

## Options considered

- **No index:** simplest, and what ran until now; every opening of the
  library reads every recording.
- **Trust the index until the user asks for a refresh:** faster still, but
  a recording deleted or added outside the app would be listed wrongly.
- **Keep it in the recovery crate:** the crate would repeat the storage
  crate's file rules, and an adapter may not depend on another one.

## Consequences

- A list still opens each file once, so its cost follows the number of
  recordings, no longer their length. The gain was not measured.
- Two running copies of Open Record would each write the file; the last
  one wins, and the other's entries are read again.
- The file holds the names and folders of the recordings, in the user's
  own profile, like the settings. The settings export leaves it out
  (ADR-0063).

## Compliance and license notes

No new dependency.
