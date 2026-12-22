# ADR-0149: Output choices in the preferences

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5 (containers), 8.3 (replay buffer), 8.7
  (optional automatic remux). Port in
  `crates/application/src/ports/preferences.rs` (`ReplayPreferences`,
  `AUTO_REMUX_TARGETS`, `is_valid_auto_remux` and six `PreferencesStore`
  methods), the in-memory store in `crates/application/src/in_memory.rs`,
  the container read in
  `crates/application/src/services/recordings_folder.rs`, the file in
  `crates/storage/src/preferences.rs` (format 11), the Output section in
  `crates/ui/src/views/settings/recording/output.rs`. Builds on ADR-0121
  (replay buffer), ADR-0122 (remux), ADR-0123 (recording container) and
  ADR-0084 (how the disk space levels were added to the preferences).
- **Supersedes / superseded by:** none. Settles decision 5 of ADR-0123
  ("the choice lives in memory until the preferences can keep it").

## Context

ADR-0121, ADR-0122 and ADR-0123 built a replay buffer with a length and a
memory cap, an automatic remux that is off or names a target, and a
choice of recording container. None of the three outlived the session:
the preferences port had no field for them and Settings had no control.
The port is used by the UI and by several adapters; its existing items
cannot change, and several lanes add preferences at the same time.

## Decision

1. **Six additive port methods, each with a default.**
   `recording_container` / `save_recording_container`
   (`Option<RecordingContainer>`, `None` for fragmented MP4),
   `replay_preferences` / `save_replay_preferences`
   (`Option<ReplayPreferences>`, `None` for 15 s in 64 MiB) and
   `auto_remux` / `save_auto_remux` (`AutoRemux`, off by default). A store
   that does not implement them reads the defaults and refuses a save
   with `ApplicationError::NotImplemented`, so every store still builds
   and nothing pretends to keep a choice it drops.
2. **Plain values the port can check.** `ReplayPreferences` holds whole
   seconds and whole MiB, valid within the bounds of `ReplaySettings`
   (1 to 1200 s, 1 to 4096 MiB), and turns into them with `settings()`.
   An automatic remux may only target classic MP4
   (`AUTO_REMUX_TARGETS`), the remuxer's one target. A store refuses to
   save or return anything else.
3. **Format 11 of the preferences file.** `recording_container`
   (`"fragmented_mp4"`, `"matroska"`, `"webm"`), `replay_buffer`
   (`{"seconds", "max_mib"}`) and `auto_remux` (`"classic_mp4"`, or `null`
   for off). Names are written out, not extensions, so `"mp4"` cannot be
   read as either MP4. Version 10 and older files load with the defaults
   and are rewritten as 11. An unknown name or a value outside its bounds
   makes the file corrupt, so it is set aside, as for the disk space
   levels.
4. **The container is read at every start.** `RecordingsFolderService`
   reads the saved container each time the recorder asks, like the file
   name pattern, so a choice made in Settings applies to the next
   recording without a restart. A choice made for the session with
   `choose_recording_container` comes first; a setting that cannot be
   read records fragmented MP4.
5. **Settings > Recording > Output.** The format and the conversion are
   segmented controls saved as soon as they are picked; the replay length
   and memory are fields checked as they are typed, each problem in its
   field, saved with Enter, Save or Use defaults. One save at a time; a
   failed save says why and shows the old choice again. Every control is a
   Tab stop, and after Save or Use defaults the keyboard returns to the
   length field.

## Consequences

- The replay buffer (`apps/desktop/src/recording/replay.rs`) reads its
  settings through `replay_preferences`; the automatic remux launcher
  (`apps/desktop/src/recording/auto_remux.rs`) takes a policy closure that
  can read `auto_remux` at each stop.
- The default of each choice is stored as `null`, so a later change of a
  default reaches users who never chose.
- WebM still refuses H.264 and AAC by name at the start (ADR-0123); the
  section says so under the format when WebM is chosen.

## Alternatives considered

- **One struct for the three choices.** Fewer methods, but a save of one
  would rewrite the others from a possibly stale read, and each has its
  own default and validity. Rejected.
- **Store the container as its extension.** Shorter, but `"mp4"` would
  mean fragmented MP4 in one field and classic MP4 in the other.
- **Accept MM:SS for the replay length.** Whole seconds match the
  buffer's settings and the disk space fields; MM:SS can come with the
  delay settings of section 17.
