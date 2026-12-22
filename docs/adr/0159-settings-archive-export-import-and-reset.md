# ADR-0159: Settings archive: export, import and reset

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.4 (versioned settings, atomic writes,
  migrations, backup and reset) and 2.6c.2b (the `SettingsArchive`
  port); ADR-0063 ("Backup, reset, import and export" and "Ports"), which
  this ADR carries out and departs from where said below; ADR-0014
  (settings folder, credential store), ADR-0026 and ADR-0129 (scenes and
  scene collections), ADR-0064 (plugin data never in an archive).
- **Code:** `crates/application/src/ports/settings_archive.rs`
  (`SettingsArchive`), `crates/application/src/stand_ins/settings_archive.rs`
  (`UnavailableSettingsArchive`), `crates/storage/src/settings_archive.rs`
  and `settings_archive/` (`FsSettingsArchive`, `apply_pending`),
  `crates/ui/src/views/settings/backup.rs` (the Settings backup section
  of the Advanced page).

## Context

ADR-0063 decided how settings are backed up, exported, imported and
reset, and named the port in outline: `export`, `check_import`,
`schedule`, with `SettingsFile { Preferences, Scenes, AudioRouting,
Destinations }`. Since then the settings folder gained `workspace.json`
(ADR-0041) and the `scene-collections` folder (ADR-0129), and the
preferences file is bumped often (format 11 today). The task is to
write the port, its adapter and the controls, with tests on temporary
folders.

## Decision

1. **What an archive holds.** Six kinds of settings, each byte for
   byte: `preferences.json`, `workspace.json`, `scenes.json`, every
   `scene-collections/collection-<digits>.json` and its `current` file,
   `audio-routing.json` and `destinations.json`. Names are read from a
   fixed list; any other name makes the archive damaged, so an archive
   cannot reach outside the settings folder or carry the plugin trust
   store, the plugin state, copies left by migrations, or the pending
   request. Secrets are never in it: stream keys, OAuth refresh tokens
   and SRT passphrases stay in the credential store, and
   `destinations.json` holds none (ADR-0014). The archive lists them
   under `not_included` for a person reading it.

2. **The format.** `{"format": "openrecord.settings-export", "version":
   1, "files": {name: text}, "not_included": [...]}`. Each file is kept
   as a JSON string of its exact text rather than as embedded JSON
   (ADR-0063 said "its JSON"): reading and writing a `serde_json::Value`
   reorders keys and can change the last digit of a float without the
   `float_roundtrip` feature, and the archive must give back the bytes it
   was given. A newer version is refused with the versions named; at
   most 64 MiB is read; each file is at most 16 MiB; at most 1000 scene
   collections.

3. **Checking.** Every file of an archive, on import and on export, is
   written into a fresh private scratch folder under the system's
   temporary folder and opened there by the repository that reads it in
   the app (migrations and invariants included). A file that repository
   would set aside, refuse as newer or not read fails the check; the
   scratch folder is removed afterwards. This reuses each reader as it is
   without touching the stores' modules, and the settings folder is
   never read through a repository while the live ones hold their
   claims. An import that fails a check writes nothing. An export leaves
   out a kind this build cannot read and says which.

4. **Export target.** The archive replaces the file the user named
   atomically (temporary file, sync, rename): the system save dialog has
   already asked before replacing a file. ADR-0063 said `create_new`; it
   is kept for the request copies below instead. A target inside the
   settings folder is refused, so an archive never replaces a settings
   file.

5. **Import and reset apply at the next start**, as ADR-0063 decided:
   `schedule` checks an import again and copies its files into
   `pending-settings.json` (`openrecord.pending-settings`, version 1),
   or writes the kinds to reset. `apply_pending(config_dir, secrets)`,
   called by the composition root before any repository opens, moves
   each file of a kind it replaces or resets to a free
   `<file>.import-<unix seconds>[-n]` or `<file>.reset-<unix
   seconds>[-n]` beside it (the backup), writes the imported files
   atomically, and removes the request last. A start cut short applies
   the request again and ends with the same files. A damaged request is
   set aside as `.corrupt-<unix seconds>` and a newer one is left as it
   is; neither stops the start. A scene collection set is replaced as a
   whole: the collections the archive does not hold are moved aside too.

6. **Destinations.** A reset deletes every secret of the listed
   destinations from their credential store first, as ADR-0063 decided,
   then moves the file aside; a secret that cannot be deleted is counted
   and logged without its name. An import keeps the profile identifier
   it was exported with, departing from ADR-0063 ("join the current
   profile"): on the computer it came from, its keys are found again; on
   another, each destination needs its key, and the dry run says so.
   A key is found again only by the destination it was saved for: an
   identifier is given again after a removal (ADR-0014), and an archive
   is a file anyone can edit, so a list with the profile saved here is
   compared with the one saved here first. The secrets of every
   destination whose platform, channel, protocol or server differs, or
   that only one of the lists holds, are deleted before the list is
   replaced, and the dry run says how many destinations lose theirs. When
   the credential store cannot delete one, the list is written under a
   new profile identifier, so that it finds none of them. A list with
   another profile than the one saved here cannot be compared: its keys,
   if this computer holds any, are found again as they are.

7. **The controls** are a Settings backup section on the Advanced page:
   Export settings…, Import settings… and Reset to defaults…. Import
   shows the dry run (what it replaces, adds and leaves, the destinations
   without keys) and asks before scheduling; Reset asks first and says
   that keys are deleted. A change waiting for the next start is shown
   with a button that cancels it. Nothing restarts the app.

## Consequences

- Import and reset take effect only once the composition root calls
  `apply_pending` before it opens the settings and gives `UiServices`
  an `FsSettingsArchive`; until then the section shows
  `UnavailableSettingsArchive`'s reason. The two lines belong to
  `apps/desktop/src/main.rs`.
- The section (`backup.rs`) and its tests are committed but not yet
  reachable: `UiServices::settings_archive` (defaulting to
  `UnavailableSettingsArchive`), `mod backup;` and the `backup` field
  in `views/settings/mod.rs`, and the `backup_panel` child of the
  Advanced page in `info_pages.rs` wait for those shared files to be
  free of other changes in progress. Until then `cargo test -p
  openrecord-ui backup` runs none of the section's tests; they passed
  with the three hooks applied in the working tree.
- A preferences save still waiting for its 400 ms delay is not in an
  export made within that time.
- A URL the user pasted into a destination's ingest field is part of
  `destinations.json`, so it is in an archive; a key pasted into a URL
  would be too. The Destinations page already keeps keys in their own
  field.
- The section's text is English; it moves onto the catalog (ADR-0118)
  with the rest of the Advanced page.

- **Amended 2026-12-22: the files kept with another kind's.** An archive
  also holds `studio.json` with the scene collections, whose scenes it
  names (ADR-0273), `audio-buffers.json` with the audio routing, whose
  inputs it names (ADR-0285), and `upload.json` with the destinations,
  whose streams its relay forwards (ADR-0179). Each goes where its kind
  goes, on export, import and reset, without a kind of its own in the
  pages. One this build cannot read is left out of an export without
  costing the settings it is kept with, as the app starts without it; in
  an archive it is refused like any damaged file, and so is one without
  its settings. An imported destination list without `upload.json`
  leaves the saved one.
  - The relay's key saved on this computer serves an imported relay only
    when its URL is the one saved here; otherwise it is deleted, or, when
    the store refuses, the imported list gets a new profile, as for the
    channels' keys.
  - An archive with one of these files is format version 2, which older
    builds refuse by name; without any it is still written as version 1.

## Evidence

- `cargo test -p openrecord-storage settings_archive`: export byte for
  byte with no secret, a damaged kind left out, a target inside the
  settings folder refused, the dry run leaving the folder byte-identical,
  corrupt, foreign, newer, oversized and outside-naming archives refused
  with their messages, import applied with copies, applied twice to the
  same files, reset deleting the stream key first and keeping copies,
  cancel, and damaged or newer requests not blocking the start.
- `cargo test -p openrecord-application settings_archive`.
- `cargo test -p openrecord-ui backup`: the section's text, and import,
  refusal, reset and export driven from the keyboard in GPUI's test
  window over a fake archive.

## Alternatives considered

- **Apply an import at once.** The live repositories keep their files
  in memory and would overwrite them at their next save.
- **A `pub(crate)` check function in each store.** Smaller scratch work,
  but it edits five stores, one of them bumped several times a day, and
  duplicates what `open` already decides.
- **Embed each file as JSON.** Not byte-exact (decision 2).
