# ADR-0249: The kept language choice and the Recovery page's controls

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0118 (the localization catalog and the language
  choice, whose proposal of a `language` field this ADR takes up),
  ADR-0161 (the additive pattern of a preference: a trait method with a
  default and one format version more), ADR-0025 and ADR-0031 (the
  startup recovery and its report), ADR-0126 (dismissed recordings),
  ADR-0036 (the Updates page's switch, the shape the Recovery switch
  copies), ADR-0040 (headless UI tests); `TASK.md` 3.5, 8.6 and 11.7.
- **Code:** `crates/application/src/ports/preferences/startup.rs`
  (`is_valid_language_tag`, `RecoveryPreferences`),
  `crates/application/src/ports/preferences.rs`
  (`PreferencesStore::interface_language`, `save_interface_language`,
  `recovery_preferences`, `save_recovery_preferences`),
  `crates/application/src/in_memory.rs`,
  `crates/application/src/services/startup_recovery.rs`
  (`scans_at_start`), `crates/storage/src/preferences.rs`,
  `crates/ui/src/locale/mod.rs` (`stored_tag`, `saved_choice`, `init`),
  `crates/ui/src/views/settings/language.rs`,
  `crates/ui/src/views/settings/recovery_settings.rs`,
  `crates/ui/src/views/recovery/mod.rs` (`scanned_elsewhere`) and
  `recovery/model.rs` (`show_outside_scan`).

## Context

The language chosen in Settings > General held for the session only:
the preferences port had no field for it (ADR-0118, Consequences). The
Recovery page of Settings showed what the last look for unfinished
recordings found and how recordings are kept safe, with no control
(`docs/progress/ui-status.md`, 11.7 parent).

What the recovery code can be told decides which controls are real.
The startup scan is started by the composition root
(`apps/desktop/src/recovery.rs`, `start`) and can run again at any time
through `StartupRecovery::scan`, which the report's Check again uses.
The recovery port writes a repaired copy next to its recording
(`RecoveryPort::repair`: `<stem>.recovered.<ext>`), and its validation
and the reuse of an earlier session's copy look for it there. Nothing
expires: a dismissal marker records when it was written "for people,
not checked" (`crates/recovery/src/dismissal.rs`), and nothing is ever
removed without the user's confirmation (ADR-0025).

## Decision

1. **The language** is kept with the preferences as a primary BCP 47
   language subtag, 2 to 8 lowercase ASCII letters (`fr`), or nothing
   for System (`is_valid_language_tag`). `PreferencesStore` gains
   `interface_language` and `save_interface_language`, with defaults
   that read nothing and refuse to save, as ADR-0161 did. A valid tag of
   a language this build does not speak is kept as it is and read as
   System (`locale::saved_choice`), so a newer build's choice never
   leaves the interface without words and an older file never fails to
   load.
2. **Restored at start.** `locale::init`, which the shell calls once as
   the window opens, applies the kept choice over the system's
   languages. The read is of what the store holds in memory; nothing
   changes in `apps/desktop`.
3. **Saved on choosing.** The Language section saves the choice on the
   background executor right after applying it. A choice made while a
   save runs is saved once that save returns, so the last choice is the
   one kept. A failed save is said under the choice, in the language of
   the frame; the language still applies for the session.
   `locale::choose` itself does not save, so the many tests that switch
   the language leave no preference behind.
4. **What the startup recovery is told** is `RecoveryPreferences`, one
   field for now: `scan_at_start`, on by default. `PreferencesStore`
   gains `recovery_preferences` and `save_recovery_preferences` with
   defaults. `services::startup_recovery::scans_at_start` reads it, and
   answers on when the preferences cannot be read, so a preferences file
   that fails to load never hides an interrupted recording.
5. **The Recovery page** (`recovery_settings.rs`) has:
   - what the last look found, beside **Scan now**, which runs
     `StartupRecovery::scan` on the background executor and then says
     "Looked again just now." before what it found, or why it could not
     look (the port's refusal, such as another step still running). It
     is off while a look runs and where nothing can be checked;
   - the switch **Look for unfinished recordings at startup**, saved as
     the Updates page saves its switch; a change applies at the next
     start;
   - how recordings are kept safe: a repair writes a copy and the
     original is removed only when the user confirms; the copy goes
     next to its recording as `clip.recovered.mp4`; nothing is removed
     on its own; a dismissed recording stays on disk and is listed again
     if it or its journal changes; the disk reserve;
   - Coming later: a folder of their own for repaired copies, how long
     dismissed recordings stay out of the list, and a choice of the disk
     reserve.
6. **No control without an effect.** A folder for repaired copies and a
   time after which dismissed or repaired items go are not offered: the
   recovery port writes and checks copies next to the recording, and
   nothing in the recovery code expires. Offering either would save a
   value nothing reads. They stay listed as coming later.
7. **The report follows a scan made in Settings.** A successful Scan now
   bumps a GPUI global (`OutsideScans`) that the report observes; the
   report reads the status and the choices again on the background
   executor and shows them (`RecoveryUi::show_outside_scan`): the
   notice comes back even if the user hid it, since they asked to look,
   and a question about the earlier list is dropped, as its keys are
   gone. While a step of the report runs, the report's own read after
   it comes next.
8. **Storage.** `preferences.json` gains `language` (a string or
   `null`) and `recovery` (`{ "scan_at_start": bool }` or `null`) in
   format version 20; version 19 reads both as `null`. A tag
   that is not valid makes the file corrupt, as for every other field.

## Consequences

- A user who picks Français sees the interface in French at the next
  start; one who picks System follows the computer again.
- The switch is saved and shown, but **the composition root does not
  read it yet**: `apps/desktop/src/recovery.rs` belongs to the
  app-wiring lane. Until it calls `scans_at_start` before
  `scan_in_background`, Open Record still scans at every start. The
  lines are given to that lane.
- With the startup scan off, the report's watch reads the status every
  500 ms until a scan runs (it stops once one has); the read is a
  mutex, never the disk.
- The page's strings are in English and French through the catalog;
  `StatusRepairAtStartup` (said whatever the switch said) and
  `LanguageMemory` are gone, replaced by the switch and
  `LanguageSaved`.

## Evidence

- `cargo test -p openrecord-application --lib startup` and
  `preferences` (the tag rule, the default, the in-memory store, and
  `scans_at_start` with unreadable preferences).
- `cargo test -p openrecord-ui --lib locale` (`saved_choice`,
  `stored_tag`, catalog completeness, French spacing, coverage),
  `settings::recovery` (the page's sentences in both languages; Scan
  now runs the fake port's scan once and says what it found; a refused
  scan is said in French and changes nothing; the switch saves off then
  on and scans nothing; the page draws where nothing can be checked),
  `settings::language` (French chosen from the keyboard is saved, the
  last of two quick choices is the one kept, the next start over the
  same preferences speaks French, System saves nothing and follows the
  computer again, an unknown saved language follows the system) and
  `recovery::` (a scan made in Settings brings the hidden notice back
  with the new list; a question about the earlier list is dropped).
- `cargo test -p openrecord-storage --lib preferences` (a version 19
  file reads both as `null` and keeps them once chosen; a language that
  is not a subtag, or a `recovery` that is not one, makes the file
  corrupt) and `--test upgrade` (the version 19 fixture, written by the
  code of `8a23685c`, loads and is written back as version 20 without
  losing a value).
- Not verified: the app's window was not opened; the switch has no
  effect on the app until the composition root reads it.

## Alternatives considered

- **Save in `locale::choose`.** Every caller, tests included, would
  write a preference; the save's failure would have no page to be said
  on.
- **Store the language as the `Language` enum's name.** A tag is what
  the system and ADR-0118 already speak, and survives languages added
  later without a format change.
- **A folder for repaired copies.** Needs the recovery port's repair,
  validation and copy reuse to look elsewhere than next to the
  recording, with its own crash-safety review; out of scope here.
- **Retention of dismissed items.** Needs the scanner to read the
  marker's time and a rule for what "expired" lists; it would change
  what ADR-0126's marker means.
