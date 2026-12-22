# ADR-0126: Dismissing unrecoverable recordings, and a repair of the confirmed part only

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.6g; ADR-0013 (the recovery journal), ADR-0025
  (scanner, repair, validation and discard), ADR-0031 (recovery at
  startup and the recovery report, which left both out), ADR-0073
  (salvage and fragment checksums).
- **Code:** `crates/recovery/src/dismissal.rs` (the marker),
  `crates/recovery/src/scanner.rs` (reading it),
  `crates/application/src/ports/recovery.rs` (`Dismissal`,
  `RecoveryPort::dismiss`), `crates/application/src/ports/startup_recovery.rs`
  (`StartupRecovery::{choices, repair_confirmed, dismiss}`,
  `ConfirmedDismissal`, `RecordingChoices`, `ConfirmedPart`),
  `crates/application/src/services/startup_recovery.rs`,
  `crates/ui/src/views/recovery/`.
- **Supersedes / superseded by:** none. Completes two items ADR-0031
  "Left out for now".

## Context

The recovery report lists every recording with a journal that was not
stopped cleanly. A recording nothing can be recovered from (an empty
file, a header cut short, a missing file whose journal remains) has no
action: it comes back at every start, and the only way to silence it is
to delete files by hand. ADR-0031 left a "Dismiss" out because keeping
the choice across restarts needs a file of its own, a new on-disk format.

ADR-0025 also built a repair of the confirmed part only
(`RepairExtent::ConfirmedOnly`): after a power cut, fragments written but
never synced can look whole and hold stale data, and the journal says how
far the disk confirmed. No caller used it; every repair copied every
complete fragment.

Forces:

- **Never make things worse.** The recording and its journal are
  evidence. A scan never writes; a dismissal must not change, rename or
  remove either of them.
- **A dismissal must not hide something new.** A later recording that
  reuses the name, a file that changed, or a newer version that can
  recover more must bring the recording back.
- **Fail open.** A damaged or unknown marker lists the recording again; it
  never hides one.
- **Frozen port items.** `RecoveryItem` and `RecoveryList` are built by
  struct literal in UI code outside this area, so they cannot gain
  fields.

## Decision

### The marker

Dismissing `clip.mp4` writes `clip.mp4.ordismissed` next to it, a small
binary file (about 90 bytes), little-endian:

| Bytes | Field |
|---|---|
| 8 | magic `ORDISMIS` |
| 4 | version, 1 |
| 2 + n | the recording's file name, UTF-8, 1 to 1 024 bytes |
| 1 + 8 + 1 + 8 + 4 | recording: present, length, time known, seconds and nanoseconds since 1970 of its modification time |
| 1 + 8 + 4 | journal: present, length, CRC-32 of its bytes |
| 8 | when it was dismissed, seconds since 1970 (for people; not checked) |
| 4 | CRC-32 of every byte before it |

It holds a file name, never a folder. The journal is bound by its
content (it is small: at most the scanner's journal cap, 64 MiB by
default); the recording by its length and modification time, since it
can be many GB.

**Writing.** `RecoveryPort::dismiss(session)` accepts an `Unrecoverable`
session only (`NotDismissable` otherwise). It reads the recording's
metadata and the journal again and refuses with `ChangedSinceScan` when
either differs from what the scan read (a recording the scan found
missing must still be missing). It writes `<marker>.tmp` with
`create_new` (removing a leftover of an earlier write first), syncs it,
and renames it over the marker, replacing an earlier marker of the same
recording. A crash leaves no marker, the earlier one, or the new one
whole. The recording and its journal are only read.

**Reading.** After classifying a recording, the scan reads its marker
when the folder lists one (at most 4 KiB) and the recording is not being
written. The result is `SessionScan::dismissal`:

| Marker | Result |
|---|---|
| none | `Dismissal::None` |
| version 1, CRC good, same file name, both files bound as they are now and as the scan read them, still `Unrecoverable` | `Dismissed` |
| version 1 but the files changed, or the recording is no longer unrecoverable | `Outdated`, with a problem: listed again |
| damaged, cut, too large, another file name, version 0 | `Unreadable`, with a problem: listed again |
| a later version | `NewerVersion`, with a problem: listed again |

A scan never removes or rewrites a stale marker; a new dismissal
replaces it. `SessionReport::needs_attention` is false for a dismissed
recording, and its sentence says it was dismissed. The temporary name
and the marker are no recording, copy or unfinished copy to the scanner.

### The report

`StartupRecovery` gains three default methods, so existing adapters and
fakes keep compiling unchanged:

- `choices()`: per listed recording, whether it can be dismissed and,
  when its journal confirms some but not all of its complete fragments,
  the `ConfirmedPart` (duration, fragments, unconfirmed fragments after
  it). It is read with `status()` and does not change until the next
  scan; this is how the UI learns what `RecoveryItem` cannot carry.
- `dismiss(&ConfirmedDismissal { key, name })`: refused unless the
  recording is unrecoverable, not dismissed yet, not being written, and
  still named `name` (`ConfirmationOutdated`). Steps `Dismissing`,
  `Dismissed` and `DismissFailed { reason }` are added to `RecoveryStep`.
- `repair_confirmed(key)`: the repair with `RepairExtent::ConfirmedOnly`,
  refused with `NoConfirmedPart` when the confirmed part is all of it or
  nothing. It never reuses an earlier copy (those hold every complete
  fragment). Its copy is partial (`validation.complete` is false), so the
  removal question already says what is lost with the original.

In the report, an unrecoverable row offers "Dismiss…", which asks at the
foot of the report: "Dismiss "clip.mp4"? Nothing can be recovered from
it. Nothing is deleted: it stays on disk as it is, and it is not listed
again unless it changes." Keep listed comes first and takes the focus;
Escape keeps too. A row with a shorter confirmed part offers "Copy the
confirmed part" after its other buttons. Every button is a Tab stop.

## Options considered

### Option A: a record appended to the journal

- Pros: no new file; the journal already has a versioned record format.
- Cons: writes to the evidence ADR-0025 promises never to touch; a
  missing or damaged journal could not hold it; an older version would
  meet an unknown record type in a journal it reads for recovery.

### Option B: remove the journal

- Pros: no new format; a recording without a journal and nothing to
  recover is not listed.
- Cons: deletes evidence; cannot be undone; a recording whose file is
  missing would vanish from every later check.

### Option C: one list of dismissed recordings in the app's settings

- Pros: one file for all.
- Cons: it lives apart from the recordings, so moving or copying a
  folder loses or misapplies it, and it would hold folder paths, which
  carry the account name.

### Option D: a sidecar marker next to the recording, bound to its files (chosen)

- Pros: never touches the recording or its journal; travels with them;
  a file name only; deleting it brings the recording back; any change
  to the files brings it back on its own.
- Cons: one more small file per dismissed recording; a marker whose
  recording and journal are both gone stays behind (nothing lists it).

## Consequences

- A dismissed recording stays on disk with its journal. Deleting
  `<recording>.ordismissed` lists it again; nothing in the app does that
  yet.
- Copying the folder elsewhere keeps the dismissal only if the copy
  keeps modification times; otherwise the recording is listed again,
  which is the safe side.
- A version that can recover more lists a dismissed recording again,
  since the marker only hides one that is still unrecoverable.
- A dismissal is refused for a recording that changed since its scan;
  Check again then shows it as it is.
- `RecoveryActionError` gains `NotDismissable`, `NoConfirmedPart` and
  `Unsupported`; `RecoveryError` gains `NotDismissable` and
  `DismissUnsupported`; `RecoveryProblem` gains `DismissalOutdated` and
  `DismissalIgnored`. Nothing outside the recovery area matches them
  exhaustively.
- The format is new: it is proposed here for the owner's approval, as
  ADR-0031 asked.

## Verification

- `crates/recovery/src/dismissal.rs`: the marker reads back as written;
  cut, changed, longer, foreign and version 0 markers are unreadable; a
  later version is reported with its number.
- `crates/recovery/tests/dismiss.rs`, on temporary folders with the real
  adapter and directory snapshots around every scan: a dismissal adds the
  marker only; a new adapter (a restart) reports it dismissed and the
  report no longer lists it; a grown journal or a changed recording lists
  it again; a damaged or newer marker is ignored and left as it is; a
  marker copied next to another recording is ignored; a recording whose
  file is missing stays dismissed until the file comes back; recoverable
  and changed recordings are refused with nothing written; a half-written
  marker is never listed and is replaced; the use case dismisses through
  the real adapter and the next start lists nothing; and the confirmed
  part alone is copied through the use case (3 of 9 fragments, the copy
  equal to the recording's first bytes), then the original is removed
  only on an answer that says the copy is partial.
- `crates/application`: the use case's choices, dismissal (confirmation
  name, refusals, busy, in progress, failure and retry) and confirmed
  repair with fakes; the report's sentences for dismissed, outdated and
  ignored markers.
- `crates/ui/src/views/recovery`: the view model (questions one at a
  time, dismissal steps, the notice when only dismissed recordings are
  left, the confirmed repair offered only when shorter) and headless
  windows driven from the keyboard alone: Tab reaches Dismiss and Copy
  the confirmed part, the question takes the focus to Keep listed,
  Escape and Keep listed dismiss nothing, Dismiss dismisses once.
- Not verified: the app itself (no window was opened), and how the
  report reads on the owner's screen.
