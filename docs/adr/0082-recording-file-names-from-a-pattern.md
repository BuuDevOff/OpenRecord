# ADR-0082: Recording file names from a pattern

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1f (configurable naming). Code in
  `crates/domain/src/naming.rs` (the pattern, its tokens and the safe
  name), `crates/application/src/services/recorder.rs` (the names tried
  at a start), `crates/application/src/services/recordings_folder.rs`
  (the saved pattern, read at every start),
  `crates/storage/src/preferences.rs` (format version 7) and
  `crates/ui/src/views/settings/recording_names.rs` (the File names
  section of the Recording page). Builds on
  [ADR-0027](0027-record-control-from-the-app.md) (the Record control,
  its folder and its names) and
  [ADR-0025](0025-startup-recovery-scanner-and-repair.md) (the names of
  repaired copies).

## Context

Recordings were named `Open Record <date> <time>.mp4`, then ` (2)` up to
` (99)` when that name was taken; the launcher creates the file with
`create_new`, so a taken name is refused rather than overwritten. Users
want to name files after what they record and to number takes. A name
built from user text and from canvas or scene names must still be a
valid file name on Windows, macOS and Linux, must never overwrite a
file, and must not read as one of Smart Recovery's copies.

## Decision

- **A pattern with five tokens.** `{date}` (`2026-12-13`), `{time}`
  (`14-05-09`, no colons), `{canvas}`, `{scene}` and `{counter}`;
  `{{` and `}}` write braces. The default, `Open Record {date} {time}`,
  gives the old names byte for byte, ` (n)` included.
- **Checked when typed.** At most 100 characters; no `/ \ : * ? " < > |`,
  no control or bidirectional formatting characters, no unknown token,
  no unmatched brace. A start never fails on the pattern: a pattern that
  cannot be read from the preferences names the file by default.
- **Made safe when rendered.** Whatever a canvas or scene is called
  (each cut to 40 characters): forbidden and control characters become
  `_`, runs of spaces become one, leading and trailing spaces and dots go,
  Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`,
  `LPT0`-`LPT9`, with superscript digits too) get a `_` before the first
  dot, a stem ending in `.recovered` or `.recovered-<n>` has that dot
  become `_`, and the stem is cut on a character boundary to 180 bytes,
  so that ` (9999)`, `.recovered-99`, `.mp4` and `.orjournal` still fit
  in 255 bytes or UTF-16 units. A stem left empty falls back to the
  default.
- **Never overwrite.** The recorder tries attempt 1, 2 …; the launcher
  stays the only judge of whether a name is free. `{counter}` is the
  attempt number (`001`, `002` …, the first free one); without it,
  attempts after the first add ` (n)`, as before. A cut that may have
  removed the counter also adds ` (n)`. A pattern with `{time}` tries 99
  names (as before); any other tries 9 999, so `Take {counter}` can be
  recorded thousands of times into one folder.
- **Saved with the preferences.** `file_name_template` in the
  preferences file, format version 7; `null` (and versions 1 to 6) mean
  the default. A stored pattern that does not parse, or parses to other
  text, makes the file corrupt, like a camera name. Saving the default
  stores `null`, so a later default applies.
- **Canvas and scene are empty for now.** Record captures the primary
  display, not a canvas, so the recorder passes neither; the tokens
  render as nothing and leave no double space. The Recording page says
  so.

## Consequences

- One rule names every recording; the UI's example and the recorder use
  the same code.
- A counter does not persist between sessions: it is the first free
  number in the folder, so deleting `Take 002.mp4` makes the next take
  `Take 002` again.
- Up to 9 999 existence checks at a start in a folder full of takes:
  each is one metadata lookup, before any capture or encoder opens.
- Other work on 8.1f that also raises the preferences format must
  reconcile the version number.
- Not done: filling `{canvas}` and `{scene}` once Record captures a
  canvas; a full path longer than Windows' `MAX_PATH` still fails the
  start through the launcher.
