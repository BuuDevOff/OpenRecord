# ADR-0063: Storage layout, formats, migrations and the recording library

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1g (this ADR), 3.4 (versioned settings,
  atomic writes, migrations, backup and reset), 8.4 and 8.5 (disk space
  and the emergency reserve), 8.7 (recording library), 13.4 (crash
  logs). Umbrella over ADR-0013 (recovery journal), ADR-0014
  (configuration directory, `destinations.json`, OS credential store),
  ADR-0021 (`audio-routing.json`), ADR-0025 and ADR-0031 (recovery),
  ADR-0026 (`scenes.json`, size cap, migration table, `.v<n>` copies)
  and ADR-0027 (recordings folder), with the unmerged branch
  `feat/recordings-folder` (commit `8fc904f`). ADR-0064 (plugin data)
  and ADR-0065 (platform ports).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0159 (carries out "Backup, reset, import and
  export" and departs from it where it says so); ADR-0228 (writes the
  `RecordingLibrary` port as a list of a folder, without the index and
  its `refresh`, with its adapter in `openrecord-recovery`); ADR-0322
  (proposed; builds the library index and `data_dir`).

## Context

Open Record already keeps several files, each decided on its own:

- `destinations.json` in the per-user configuration directory, with
  stream keys in the OS credential store (ADR-0014);
- `preferences.json`, the appearance settings (`TASK.md` 3.4b, no ADR);
- `scenes.json` (ADR-0026);
- `audio-routing.json` (ADR-0021);
- the recordings folder, `Open Record` in the user's Videos folder
  (ADR-0027); the unmerged `feat/recordings-folder` lets the user choose
  another one, kept in the preferences (format 3), and checks it with a
  probe file (`crates/storage/src/folder_check.rs` on that branch);
- the recovery journal beside each recording, `clip.mp4.orjournal`
  (ADR-0013), scanned and repaired at startup (ADR-0025, ADR-0031).

This ADR does not restate those decisions. It writes down once the
rules they share, says where each file departs from them, and decides
what is still open: the roles of the directories on each system, backup
and reset, one migration framework, the recording library index, disk
space thresholds and the emergency reserve, crash logs, and what never
goes to disk. It names the storage ports the application layer gains.

The application layer has an unused stub, `ports::storage::StoragePort`
(async `load` and `store` of blobs by key). It is left unchanged;
removing it is the owner's decision.

## Decision

### Shared conventions

Every file Open Record writes for itself follows these rules. They are
the code of `crates/storage/src/atomic.rs` and `claim.rs` and of the
scene store; this section makes them the rule for new files.

1. **Versioned envelope.** A JSON object whose first fields are
   `"format": "openrecord.<name>"` and `"version": <n>`. Unknown fields
   are ignored when reading (no store sets `deny_unknown_fields`) and
   lost when writing, so adding a field raises the version.
2. **Atomic write.** A new temporary file next to the target,
   `<file>.tmp-<pid>-<n>`, created with `create_new` (mode `0600` on
   Unix), written, flushed and synced, then renamed over the target; on
   Unix the directory is synced. Directories are created on the first
   write (mode `0700` on Unix). Opening creates nothing. Memory changes
   only after the disk did. Temporary files left by a crash are skipped,
   never deleted.
3. **Path claim.** A path is open once per process (`PathClaim`). Two
   processes on one file are not coordinated; the last writer wins.
4. **Corrupt file set aside.** A file that does not parse, is not of its
   format, or breaks an invariant moves to a free
   `<file>.corrupt-<unix seconds>[-n]` name; the defaults apply and the
   caller is told where it went. If it cannot be moved, opening fails,
   so it is never overwritten.
5. **Newer version refused.** A version above the build's own makes
   opening fail and leaves the file byte for byte as it was.
6. **Size cap.** Reads stop at the cap plus one byte; a file over the
   cap is refused like a newer one (a newer build may have written it),
   and the build never writes a file larger than it would read.
7. **Older version migrated.** Older versions are migrated in memory
   when opened, one step per version, and the original bytes are copied
   to a free `<file>.v<old version>[-n]` with `create_new` just before
   the first save overwrites the file. If the copy fails, the save
   fails. The settings files other than the scenes, some of which are
   written in the lowest version that holds their contents, keep the
   last file of each older version instead, as
   `<file>.last-v<old version>`, which the next one of that version
   replaces; `<file>.v<version>[-n]` is then only a file the build could
   not read, never replaced (`crates/storage/src/original.rs`).
8. **Error text without paths.** No error `Display` and no log line
   holds a path, a file name the user chose, or anything read from a
   file; logs carry kinds and counts. The UI may show a path on the
   user's own screen (as `feat/recordings-folder` does), never a log.
9. **Off the UI thread.** Every call that touches the disk runs on a
   background executor.

Where each file stands today:

| File | Decided in | Version | Claim | Set aside | Newer refused | Cap | Migration |
|------|-----------|---------|-------|-----------|---------------|-----|-----------|
| `destinations.json` | ADR-0014 | 1 | yes | yes | yes | none | none; below 1 is corrupt |
| `preferences.json` | `TASK.md` 3.4b | writes 2, reads 1 and 2; 3 on `feat/recordings-folder` | no: two stores are "not coordinated" | yes | yes | none | inline, no `.v<n>` copy |
| `scenes.json` | ADR-0026 | 1 | yes | yes | yes | 16 MiB | table (empty) and `.v<n>` copy |
| `audio-routing.json` | ADR-0021, ADR-0071, ADR-0074 | 3 | yes | yes | yes | none | none |
| `<recording>.orjournal` | ADR-0013, ADR-0025 | journal header | `create_new` | never changed by a scan | yes (`NewerVersion`) | 64 MiB read | none |

`TASK.md` 3.4b says "Versioned (v1)"; the code
(`crates/storage/src/preferences.rs`, `VERSION = 2`) writes version 2.
The journal is not a settings file: it sits beside its recording and is
only appended to, so rules 2, 4 and 7 do not apply to it.

### One migration framework

`openrecord-storage` gains a private module, `versioned.rs`, that the
four settings files move onto one at a time:

- `FileSpec { format, version, oldest, max_bytes, migrations }`, where a
  migration is the scene store's
  `Migration { from, apply: fn(&mut serde_json::Value) -> Result<(), ()> }`.
- One `open` that reads at most `max_bytes + 1`, checks the envelope,
  refuses a newer version, migrates an older one in memory and keeps
  the original bytes for the `.v<n>` copy, and sets a corrupt file
  aside; one `save` that writes the `.v<n>` copy first when one is
  pending, refuses a file over the cap and writes atomically.
- The cap is 16 MiB for every settings file (the scene store's figure)
  unless its spec states a smaller one.
- Every older version a build reads has a fixture file under the
  crate's tests, decoded by a test.
- `preferences.json` gains a path claim and turns its version 1 reading
  into a table step.

Downgrade is never supported: a newer file is refused (rule 5).

### Directory roles

| Role | Holds | Windows | macOS | Linux |
|------|-------|---------|-------|-------|
| Config | the settings files above | `%LOCALAPPDATA%\OpenRecord` | `~/Library/Application Support/OpenRecord` | `$XDG_CONFIG_HOME/openrecord` |
| Data | the library index, installed plugins | `<config>\data` | `<config>/data` | `$XDG_DATA_HOME/openrecord` |
| Plugin data | one folder per plugin | `<data>\plugin-data\<plugin id>` | same | same |
| Cache | thumbnails and other files that can be rebuilt | `%LOCALAPPDATA%\OpenRecord\cache` | `~/Library/Caches/OpenRecord` | `$XDG_CACHE_HOME/openrecord` |
| Logs | log files and crash logs | `%LOCALAPPDATA%\OpenRecord\logs` | `~/Library/Logs/OpenRecord` | `$XDG_STATE_HOME/openrecord/logs` |
| Recordings | the user's recordings and their journals | ADR-0027 and `feat/recordings-folder` | same | same |

- The config row is ADR-0014's, unchanged. On Windows and macOS the
  local data directory is the same folder as the local config directory
  (`dirs::data_local_dir` and `dirs::config_local_dir` both give
  `FOLDERID_LocalAppData` and `~/Library/Application Support`), so data
  goes into a `data` subfolder rather than beside the settings files.
- Linux follows the XDG Base Directory Specification 0.8:
  `XDG_DATA_HOME` for data, `XDG_CACHE_HOME` for "non-essential data",
  `XDG_STATE_HOME` for state such as logs and history; each defaults
  under `$HOME` when unset or empty, and a relative path is ignored.
- macOS follows Apple's Library directory guide: Application Support
  for app-created data, Caches for data "that can be regenerated", Logs
  for log files that the Console app shows. Apple asks for a
  subdirectory named after the bundle identifier; ADR-0014 chose
  `OpenRecord` before a bundle existed. Moving to the bundle identifier
  is a migration of the folders and waits for the owner's choice of
  identifier.
- Local, not roaming, as ADR-0014 decided: nothing roams.
- When `OPENRECORD_CONFIG_DIR` is set, data, cache and logs go to
  `data`, `cache` and `logs` inside it, so tests and smoke runs never
  touch the user's folders.
- Nothing is created until something is written there.
- The code will be in `crates/storage/src/paths.rs`: `data_dir()`,
  `cache_dir()`, `logs_dir()` and `plugin_data_dir(&PluginId)`, beside
  the `config_dir()` and `recordings_dir()` it has today.

### Backup, reset, import and export (`TASK.md` 3.4)

- **Backup.** The `.v<n>` copy before a migration overwrites a file
  (rule 7), the `.corrupt-…` set-aside (rule 4), and the copies below.
  Nothing deletes them automatically.
- **Export.** One file the user names,
  `{"format":"openrecord.settings-export","version":1,"files":{...}}`,
  holding each settings file's JSON under its file name. Written with
  `create_new`, so it never replaces a file. Secrets are never in it:
  stream keys and tokens stay in the OS store (ADR-0014).
- **Import and reset apply at the next start.** The live repositories
  hold each file under a path claim and keep it in memory, so changing
  a file under them would be lost or overwrite the change. The app
  therefore:
  1. checks an import as an untrusted file, as scene import does: the
     envelope, the cap (64 MiB for the export), and every embedded file
     through its own decoder, migrations included; nothing is written
     if any part fails;
  2. writes the request atomically to `pending-settings.json` in the
     config directory, with a validated import copied into it, so the
     restart does not depend on the user's file;
  3. restarts; before any repository opens, the composition root
     applies the request: each file it replaces or resets is first
     moved to a free `<file>.import-<unix seconds>[-n]` or
     `<file>.reset-<unix seconds>[-n]`, then the imported file is
     written atomically (an import) or the defaults apply (a reset);
     the request file is removed last. A crash part way leaves the
     request in place and the next start applies it again.
- **Destinations.** Resetting them deletes each destination's secrets
  first, in ADR-0014's order, then moves the file aside. Imported
  destinations join the current profile without keys; the result lists
  those that need one.
- A reset never touches recordings, journals, the library index,
  plugins, plugin data or logs.
- The plugin trust store (`plugin-trust.json`) and the plugin state
  (`plugins.json`) of ADR-0064 are never exported, imported or reset by
  this mechanism: an imported file could otherwise add a signing key or
  grant a capability without the user's consent.

### The recording library index (`TASK.md` 8.7)

- **Location.** `library.json` in the data directory.
- **Format.** The envelope, `"format": "openrecord.library"`. It lists
  the folders that hold recordings (`roots`, each with an identifier and
  a path) and one entry per recording: a stable identifier, the root, a
  file name relative to it, size, modification time, duration, codec
  summary, audio track count, and the state the startup scan reported
  (complete, recovered copy, interrupted). The exact fields are fixed by
  the code that adds it.
- **A cache, never the truth.** The folders are the truth. A refresh
  scans the roots (the recovery walker of ADR-0025 reads the headers)
  and rebuilds the entries; a recording missing on disk is dropped from
  the index; the index never deletes or moves a recording. A corrupt
  index is set aside and rebuilt. A newer index is refused, rebuilt in
  memory for the session and not written, so an older build never
  overwrites it.
- **Cap.** 16 MiB. A library past the cap is listed from the scan, in
  memory only.
- **Thumbnails** go to the cache directory, named by entry identifier
  and modification time; deleting the cache loses nothing.
- **Privacy.** Paths and file names never reach the logs.
- **Why not SQLite.** The index is a small cache that can always be
  rebuilt; a JSON file keeps one set of rules and adds no C library.

### Disk space and the emergency reserve (`TASK.md` 8.4, 8.5)

- **Free space** is read per output folder through the new
  `VolumeSpaceProbe` port: the bytes available to this user on the
  volume that holds the folder (on Windows `GetDiskFreeSpaceExW`'s
  `lpFreeBytesAvailableToCaller`, which per-user quotas can make
  smaller than the free bytes). The adapter uses `fs4`, which
  `openrecord-recovery` already uses for the same query (ADR-0025).
- **Thresholds** scale with the write rate of the outputs on that
  folder, with a floor:
  - *low* below the larger of 4 GiB and 10 minutes of writing;
  - *critical* below the larger of 1 GiB and 60 seconds of writing.
  These are proposed defaults, configurable in Settings > Recording, to
  be checked by the fault injection of `TASK.md` 8.8. A recording does
  not start below *critical*. *Low* warns the user (ADR-0065's
  notifier). *Critical* stops the outputs on that folder safely, as
  `TASK.md` 8.5 describes.
- **Polling.** The free space is read once at start, then every 2
  seconds while something is written there, on a background thread,
  never the mux thread.
- **Emergency reserve.** While recording, a file of 256 MiB (the free
  space margin ADR-0025 keeps for a repair) is preallocated in the
  output folder, named `.openrecord-reserve-<pid>-<n>.tmp` like the
  folder probe of `feat/recordings-folder`, so no scan takes it for a
  recording. At *critical* it is deleted first, so that the muxer and
  the journal can finish the last fragment; it is deleted at stop too.
  One left by a crash keeps its name, so the next start can recognise
  it; whether it is then deleted on its own or offered in the recovery
  report (ADR-0031) is decided with 8.4. Whether deleting it really
  frees the space at once on copy-on-write or compressed volumes is not
  known; the reserve is best effort until 8.8 measures it.

### Crash logs (`TASK.md` 13.4)

- Today the desktop logs to standard output only
  (`tracing_subscriber::fmt()`, `apps/desktop/src/main.rs:140`); no log
  file exists.
- A panic hook installed by the composition root writes
  `crash-<UTC yyyymmddThhmmssZ>-<pid>.txt` in the logs directory: the
  app version, the OS version, the thread name, the location, the
  message with the user's home directory replaced by `~` and cut at 512
  characters, and the backtrace. Our own panic and `expect` texts never
  format a path, a secret or user content.
- No memory dump is ever written: process memory holds stream keys
  (ADR-0014 lists crash dumps as a place secrets can reach).
- **Retention.** At startup, crash logs beyond the newest 10, or older
  than 30 days, are deleted.
- Crash logs stay on the machine. Sending one anywhere is opt-in
  telemetry, off by default, and needs its own ADR (`TASK.md` 2.2b lists
  `sentry-rust` among the upstreams to audit).
- Writing ordinary log files to the logs directory is a follow-up;
  doing it with a new crate needs that crate's ADR.

### What never goes to disk

- Stream keys, OAuth tokens, SRT passphrases and plugin secrets: the OS
  credential store only (ADR-0014, ADR-0064).
- Raw video frames and audio samples, except inside a recording the user
  started: the replay buffer (`TASK.md` 8.3) and preview frames stay in
  memory, and the virtual camera ring is shared memory (ADR-0016).
- Process memory dumps.
- Clipboard contents and the text of a field that was not saved.
- Notification text.
- Paths, file names, window titles and device names in log lines.
- Anything for telemetry without the user's consent.

### Ports

The application layer gains, in `crates/application/src/ports/`:

| Module | Trait | Methods | Error | Stand-in | Added |
|--------|-------|---------|-------|----------|-------|
| `volume_space.rs` | `VolumeSpaceProbe` | `space(&Path) -> VolumeSpace` | `VolumeSpaceError` | `InMemoryVolumeSpace` | yes, commit `b4e9708` (`TASK.md` 2.6c.2) |
| `volume_space.rs` | `EmergencyReserve` | `reserve(&Path, u64) -> SpaceReserve` | `VolumeSpaceError` | `InMemoryEmergencyReserve` | with 8.4 |
| `settings_archive.rs` | `SettingsArchive` | `export`, `check_import`, `schedule` | `SettingsArchiveError` | `UnavailableSettingsArchive` | with 3.4 |
| `recording_library.rs` | `RecordingLibrary` | `list`, `refresh` | `LibraryError` | `InMemoryRecordingLibrary` | with 8.7 |

The stand-ins of these ports live in
`crates/application/src/stand_ins.rs`, apart from `in_memory.rs`, which
holds the stand-ins of the older ports.

The first one, added in commit `b4e9708` together with the use case that
applies the thresholds:

```rust
// crates/application/src/ports/volume_space.rs

/// Space on the volume that holds a folder, as this user may use it.
pub struct VolumeSpace {
    /// Bytes this user can still write.
    pub available: u64,
    /// Size of the volume as this user sees it.
    pub total: u64,
}

pub enum VolumeSpaceError {
    /// "The folder or its drive is not available."
    Unavailable,
    /// "Free space could not be read."
    Unreadable,
}

pub trait VolumeSpaceProbe: Send + Sync {
    /// Reads the disk: call it from a background thread.
    fn space(&self, folder: &Path) -> Result<VolumeSpace, VolumeSpaceError>;
}

/// Low and critical levels, each the larger of a floor and a duration
/// of writing at the current rate.
pub struct SpaceThresholds {
    pub low_floor: u64,
    pub low_seconds: u32,
    pub critical_floor: u64,
    pub critical_seconds: u32,
}

impl SpaceThresholds {
    /// 4 GiB or 600 s; 1 GiB or 60 s.
    pub const DEFAULT: Self;
    /// Critical below low, in both terms.
    pub fn is_valid(&self) -> bool;
    /// The level of `available` bytes for outputs writing
    /// `bytes_per_second` in total; saturating arithmetic.
    pub fn level(&self, available: u64, bytes_per_second: u64) -> SpaceLevel;
}

pub enum SpaceLevel { Ample, Low, Critical }
```

The use case is `DiskSpaceGuard`
(`crates/application/src/services/disk_space_guard.rs`), one per output
folder. `before_start` answers `Start`, `StartAndWarn` (below *low*) or
`Refuse` (below *critical*); `poll`, called about every 2 seconds while
something is written there, answers `Continue`, `Warn` once per fall
below *low*, or `StopWithReserve` once per start when space falls below
*critical*. A failed read is returned as the error and changes nothing.

`InMemoryVolumeSpace` returns what the test set (`set(Result<…>)`),
like `FakeSpace` in `crates/recovery/tests/repair.rs`. The adapter,
`FsVolumeSpace` in `openrecord-storage`, maps `fs4::available_space` and
`fs4::total_space`; a missing folder or drive is `Unavailable`. It is
not `openrecord_recovery::SpaceProbe`, which stays the recovery
adapter's own (ADR-0025); merging the two is a later clean-up.

The later ports, in outline (each task fixes the details):

- `EmergencyReserve::reserve(folder, bytes) -> Result<SpaceReserve, VolumeSpaceError>`;
  `SpaceReserve::release(self)` deletes the file, and dropping it does
  too.
- `SettingsArchive`: `export(to: &Path) -> Result<Vec<SettingsFile>, SettingsArchiveError>`,
  `check_import(from: &Path) -> Result<ImportPreview, SettingsArchiveError>`,
  `schedule(&PendingSettings) -> Result<(), SettingsArchiveError>`,
  with `SettingsFile { Preferences, Scenes, AudioRouting, Destinations }`
  and `PendingSettings { Import, Reset(Vec<SettingsFile>) }`. Applying
  the request at startup is the storage adapter's, called by the
  composition root before any repository opens; it is not a port.
- `RecordingLibrary`: `list() -> Result<Vec<LibraryEntry>, LibraryError>`
  (reads the index) and `refresh(cancel: &CancellationToken)` (scans
  the roots).

All are synchronous and `Send + Sync`, like ADR-0014's ports. The crash
log hook lives in `openrecord-telemetry` and is installed by the
composition root; it is not a port.

## Options considered

### Directory layout

#### Option A — everything in the config directory

- Pros: one folder to find and to delete.
- Cons: caches and logs mixed with settings; on Linux it ignores
  `XDG_CACHE_HOME` and `XDG_STATE_HOME`, which users point elsewhere
  to keep them out of backups.

#### Option B — one role per system directory (chosen)

- Pros: follows each system's documentation; caches can be deleted
  safely; the config folder keeps only settings.
- Cons: up to four folders per system.

### Library index

#### Option A — no index, scan the folder each time

- Pros: nothing to keep in step.
- Cons: a library of thousands of recordings reads every header on each
  open.

#### Option B — SQLite

- Pros: queries, partial updates.
- Cons: a C library and a new dependency for a cache that can be
  rebuilt; a second set of storage rules.

#### Option C — a versioned JSON file, rebuilt from the folders (chosen)

- Pros: the same rules as every other file; corruption costs a rescan.
- Cons: the whole file is rewritten on each change; past 16 MiB it
  stays in memory.

### Import and reset

#### Option A — replace the files under the running repositories

- Cons: each repository keeps its file in memory under a path claim; it
  would overwrite the import with its next save.

#### Option B — close and reopen every repository in place

- Cons: every service holding a repository would have to be rebuilt
  while the window runs.

#### Option C — a pending request applied at the next start (chosen)

- Pros: one writer per file at all times; crash-safe by re-applying.
- Cons: the app restarts.

## Consequences

- Positive: one set of rules for every file; tests and smoke runs stay
  inside `OPENRECORD_CONFIG_DIR`; a recording can stop safely before
  the disk is full; no secret and no memory dump reaches the disk.
- `preferences.json` must gain a path claim and a migration table; the
  destination and audio routing files gain the 16 MiB cap. Each is a
  small change with its own tests.
- Set-aside, `.v<n>`, `.import-…` and `.reset-…` copies accumulate; a
  Settings page listing them is a follow-up.
- The thresholds and the 256 MiB reserve are proposals until measured.
- Moving the macOS folders to the bundle identifier is a later
  migration.
- The `StoragePort` stub stays unused; its removal is the owner's call.

## Verification

This ADR is a design. What was checked: the storage code cited above
(`crates/storage/src/{atomic,claim,paths,preferences,destinations,scenes,audio_routing}.rs`,
`scenes/schema.rs`), `crates/recovery/src/space.rs` and
`crates/recovery/Cargo.toml` (`fs4` 1.1, locked at 1.1.1),
`apps/desktop/src/main.rs`, and the branch files read with `git show`
on `feat/recordings-folder`.

Implemented since, on the same branch: the `VolumeSpaceProbe` port with
`SpaceThresholds` and `SpaceLevel`, the `DiskSpaceGuard` use case and
the `InMemoryVolumeSpace` stand-in, with unit tests (commits `b4e9708`
and `e76107c`).

### Not verified

- The rest of this ADR is not implemented: the `FsVolumeSpace` adapter,
  the emergency reserve, the migration framework, the new directory
  functions, backup and reset, the library index and the crash log
  hook. Nothing is wired into `apps/desktop`.
- The thresholds, the polling cost and the reserve's behaviour on
  copy-on-write, compressed or network volumes.
- Whether `fs4::total_space` reports the per-user total on Windows; the
  `GetDiskFreeSpaceExW` page says its total is "available to the user",
  and `fs4`'s own documentation was not read for this ADR.

## Compliance and license notes

This section is analysis for the owner, not legal advice. No new crate:
`fs4` (MIT OR Apache-2.0, ADR-0025) gains a second user in
`openrecord-storage`, and `dirs` 6.0.0 (MIT OR Apache-2.0) is already
its dependency. A crate for log files, if one is chosen, needs its own
ADR. Crash logs stay local; sending them anywhere is opt-in telemetry
under its own decision. Nothing here touches the licence.

## References

Read on 2026-12-13 with a documentation fetcher; dates are the pages'
own.

- XDG Base Directory Specification, version 0.8 (08 May 2021):
  <https://specifications.freedesktop.org/basedir/latest/> (the
  `basedir-spec/latest/` address redirects there).
- Apple, File System Programming Guide, macOS Library Directory Details
  (updated 2018-04-09):
  <https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/MacOSXDirectories/MacOSXDirectories.html>
- Microsoft, KNOWNFOLDERID (`FOLDERID_LocalAppData`,
  `FOLDERID_RoamingAppData`, `FOLDERID_Videos`; updated 2023-08-30):
  <https://learn.microsoft.com/en-us/windows/win32/shell/knownfolderid>
- Microsoft, `GetDiskFreeSpaceExW` (updated 2025-07-01):
  <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdiskfreespaceexw>
- `dirs` 6.0.0, `data_local_dir`, `cache_dir`, `state_dir`:
  <https://docs.rs/dirs/6.0.0/dirs/fn.data_local_dir.html>,
  <https://docs.rs/dirs/6.0.0/dirs/fn.cache_dir.html>,
  <https://docs.rs/dirs/6.0.0/dirs/fn.state_dir.html>
