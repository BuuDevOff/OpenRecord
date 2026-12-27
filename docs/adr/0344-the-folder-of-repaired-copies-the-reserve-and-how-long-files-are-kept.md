# ADR-0344: The folder of repaired copies, the reserve and how long files are kept

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 8.4, 11.7 and 13; ADR-0025 (recovery),
  ADR-0063 and ADR-0084 (disk space and the emergency reserve), ADR-0126
  (dismissed recordings), ADR-0219 and ADR-0265 (crash logs, the phases
  of the exit), ADR-0036 (updates), ADR-0249 (the Recovery page).
- **Code:** `crates/application/src/ports/preferences/upkeep.rs`,
  `ports/copies_folder.rs`, `ports/own_files.rs`,
  `services/copies_folder.rs`, `services/own_files.rs`,
  `services/startup_recovery/copies.rs`, `services/recorder_space.rs`
  (`ReserveSource`); `crates/recovery/src/repair.rs`;
  `crates/telemetry/src/own_files.rs`;
  `crates/updates/src/kept_installers.rs`;
  `crates/storage/src/preferences/upkeep.rs`;
  `crates/ui/src/views/settings/upkeep.rs`; `apps/desktop/src/upkeep.rs`;
  tests beside each and `crates/recovery/tests/copies_folder.rs`.
- **Supersedes / superseded by:** none. Point 3 of the decision replaces
  "the 256 MiB reserve is not a setting" of ADR-0084.

## Context

Settings > Recovery and Settings > Privacy listed four things as coming
later: a folder for repaired copies, the size of the emergency reserve,
how long data is kept, and crash reports. Repaired copies could only go
next to their recording, which fails when that disk is the full one, the
usual reason a recording was cut. The reserve was always 256 MiB: a lot on
a small disk, little for the end of a 100 Mb/s recording.

What Open Record writes for itself was looked up in the code. Crash logs
are kept to the newest ten. An update installer that was downloaded and
not started stays until the next update. The file of a delayed stream goes
when the delay stops, or at the next start after a crash. There is no log
file, and the library's pictures are never written to disk.

## Decision

1. **Preferences version 29** adds `upkeep`: the folder of copies, the
   size of the reserve in MiB and the days files are kept, each `null`
   until the user chooses. Older files load with nothing chosen.
2. **The folder of copies is read as each repair starts.** A folder is
   checked when it is chosen, as the recordings folder is (made if
   missing, a file written and deleted in it). A repair never makes it: a
   folder on a disk that is not connected would otherwise be made
   somewhere else. When it is missing, full or cannot be written, the copy
   is written next to the recording and the report says why. A failure of
   the recording itself is not tried twice. A copy takes a name that is
   free, in any folder, so it replaces nothing.
3. **The original is let go under the same rule as before**: only after a
   copy that this session made or found passed its check. The adapter
   checks a copy outside the recording's folder only where it put or found
   it itself.
4. **The size of the reserve is 64 to 4096 MiB**, 256 by default, read as
   each recording or replay save starts. These bounds are a choice, not
   a measurement: under 64 there is little room left to finish a file in,
   and above 4096 the reserve only takes space. The stop level still comes first: where the reserve does not fit
   above it, the recording starts without one, as ADR-0084 decided.
5. **Removing files by age is off until the user turns it on**, 1 to 365
   days, 30 proposed. It covers crash logs and update installers and
   nothing else. Each adapter lists only regular files with the exact
   names it gives, in its own folder, and never the installer noted as
   started. A crash log's age is the time in its name; an installer's is
   when it was last written. The page reads what would go, shows it by
   kind with that no recording is ever removed, and asks. Files go when
   the choice is saved and in the last phase of a clean exit, never at a
   start, which stays as light as it was.
6. **Crash logs are shown, opened and deleted on the Privacy page.**
   Whether a report is sent is decided apart (ADR-0367).
7. **Dismissed recordings do not expire.** The old text promised how long
   they stay out of the list. A dismissal already ends when the recording
   or its journal changes, and nothing else gives a reason to bring one
   back; the promise is dropped.

## Options considered

- **Refusing a repair when the folder is missing**: the user came to get a
  recording back; next to it is where they look first.
- **Making the folder again at the repair**: on Windows a drive letter or
  a mount point taken by another disk would get a stray folder.
- **Looking for copies in the chosen folder at each start**: one more
  folder read at launch. A repair looks there first instead, so a copy
  made by an earlier session is used again rather than made twice; until
  then the report does not mention it.
- **Retention on by default**: files would go that the user never agreed
  to lose, and an old crash log can still be the one a report needs.
- **Settings backups (`.corrupt-`, `.import-`, `.reset-`) among the files
  removed**: they are the user's only way back, and stay.
- **A thread that sweeps while the app runs**: nothing here grows during a
  run.

## Consequences

- `RepairedCopy` says where a copy went, and `RecoveryPort` has
  `repair_into` and `copies_in`, both with defaults: a port without them
  keeps copies next to recordings.
- A run that crashes sweeps nothing; the next clean exit does.
- The folder of copies is in `preferences.json`, so in a settings archive,
  like the recordings folder.

## Verification

- `cargo test -p openrecord-application --lib -- upkeep own_files
  copies_folder startup_recovery recorder_space`
- `cargo test -p openrecord-storage --lib --test upgrade -- preferences`:
  a version 28 file, written by the build before this one, loads.
- `cargo test -p openrecord-recovery --test copies_folder`: real
  fragmented MP4 recordings; the folder missing or full; a file of the
  user's with the name a copy would take.
- `cargo test -p openrecord-telemetry --lib -- own_files` and
  `cargo test -p openrecord-updates --lib -- kept_installers`: other files
  in the same folders stay.
- `cargo test -p openrecord-ui --lib -- upkeep`: the controls in GPUI's
  headless window, over the real services.
- `cargo test -p openrecord-desktop --bin openrecord -- upkeep`: what the
  app composes: a real cut recording repaired into the folder chosen and
  next to it when the folder is gone, the reserve held by a recording, and
  files gone at the end of a run, never at its start.

Not verified: the pages seen in the app's window, the system's folder
dialog, a real disk that fills up or is unplugged during a repair.
