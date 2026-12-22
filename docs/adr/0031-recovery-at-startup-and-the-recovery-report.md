# ADR-0031: Recovery at startup and the recovery report

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.6d (this ADR) and 8.6e; ADR-0002 (hexagonal
  architecture), ADR-0013 (the recovery journal), ADR-0025 (scanner,
  repair, validation and discard), ADR-0027 (the Record control).
- **Supersedes / superseded by:** none

## Context

ADR-0025 gave the recovery adapter (`FileRecovery`) and the use case
(`RecoveryService`): a read-only scan, a repair into a separate copy, a
validation by byte comparison, and a discard of the original only after
a passing validation made by the same instance. It left the desktop
wiring and the report UI as follow-ups, with two obligations: the
composition root passes the outputs it is recording as in progress, and
a UI says so before it offers to remove an original that a copy does
not fully hold.

The Record control (ADR-0027) now writes interrupted recordings into the
user's folder when the app is killed, so the app has to find them. What
it needs to decide: when the scan runs and on which thread, how the
files being written stay out of every scan, what the UI shows and where,
what counts as a partial copy, and how "nothing is removed without a
confirmation" holds across threads.

## Decision

**A port for the report.** The application layer gains
`ports::startup_recovery::StartupRecovery`: `status()` (cheap, never
reads the disk) and three blocking calls, `scan`, `repair(key)` and
`remove_original(&ConfirmedRemoval)`. The UI holds it in `UiServices`
and calls every method on the background executor, as it does for the
recorder. `StartupRecoveryService` implements it over `RecoveryService`.
Builds without recovery get `UnavailableStartupRecovery`. Everything the
port returns is plain data, and files are named by file name only.

**One adapter for the session.** The composition root builds one
`FileRecovery` for the whole process and gives it to the service, so the
validation made by a repair is the one a later removal is checked
against (ADR-0025). A restart forgets every validation: the next session
must check a copy again, an earlier one or a new one, before it can
remove anything.

**Keys per scan.** Each listed recording has a `RecordingKey { scan,
index }`. A new scan gives new keys, so an action meant for an earlier
list never reaches another recording (`UnknownRecording`).

**One step at a time.** A scan, repair or removal refuses to start while
another runs (`Busy`). The UI shows the step at once and says why the
other buttons wait.

**What a partial copy is.** A checked copy is partial when its
validation is not `complete` (a confirmed-only copy, or one checked
against a later scan) or when the recording was `Recoverable`: an
interrupted recording's cut last fragment is never copied, so the copy
is shorter than the recording even when it holds every complete
fragment. `RepairedCopy::missing` then gives what it lacks: at least the
recoverable duration the copy does not hold plus the scanner's lower
bound for the cut tail, when either is known, and the bytes of the
recording after what the copy holds.

**The confirmation must still match.** The removal question names the
original and the copy, and says plainly when the copy is partial, what
it keeps and what is lost with the original. The answer,
`ConfirmedRemoval { key, copy, partial }`, carries what the question
said. The service refuses it (`ConfirmationOutdated`) unless the
recording still has a checked copy of that name with the same partial
flag, so a question shown for one copy can never remove the original of
another. Only `remove_original` calls `RecoveryService::discard`.

**Files being written stay out.** `ActiveOutputs::in_progress()` returns
the files being recorded and a generation that changes each time one
starts or ends. The desktop wraps the Record control's launcher so a
file is listed from before it is created until its recording is stopped
(or its launch failed). Every scan reads the list before and after; if
the generation changed, it scans again, up to three times, then leaves
out every recording whose file name is in the latest list. Repairs and
removals refuse a recording whose name is being written (`InProgress`).
Nothing is recorded at startup, so the first scan passes an empty list;
the rule matters for any later scan.

**When the scan runs.** At startup, on a named thread of its own, before
the window opens; the window never waits for it. The scan reads the
folder without creating it: a folder not made yet holds nothing to
recover. The UI reads the status every 500 ms until the scan is over,
then only after each step, so nothing repaints in between.

**What the user sees.** When the scan lists recordings that need
attention, a notice sits above every tab: a status dot, "1 earlier
recording needs attention." (or the count), Review and Hide. A scan that
fails says "Could not check earlier recordings: …". Review opens the
report docked under the notice, above the tab, so it never covers the
program preview; the tab shrinks instead. The report lists each
recording with its name, its state in a plain sentence, the scan's
details, and one button: "Repair to a copy", "Try again", "Remove the
original…", or a disabled "Repairing…" / "Removing…". The removal
question sits at the foot of the report, on the selected fill shared
with its row, with Keep first. Escape drops the question, else closes
the report. Hide lasts until the app starts again. When every original
is removed the notice says "Recovery is done. The repaired copies are
kept."

**Logs.** Counts, states and error kinds only (`recordings`,
`attention`, `recoverable`, `whole`, `partial`, `removed`); never a path
or a file name, since the folder holds the account name and file names
are user content. `RecoveryError`'s text names files, so it is never
logged.

**Added since (8.6f).** Check again scans the folder anew. Every control
of the notice and the report is a
Tab stop with a focus ring, and the notice turns Tab and Shift+Tab into
the next and previous stop, since no view above it does; the removal
question takes the focus on Keep and gives it back to the row's button.
A whole recording also offers "Keep as is": the port's
`keep_as_is(key)` validates the recording in place, then discards, which
for an in-place validation removes the journal only; the recording is
never touched, and a failed check changes nothing (`KeepFailed`). A
repair first checks the copies earlier sessions made, in the scan's
order, and uses the first that passes and holds all of the complete
part, so a restart no longer writes a second copy of the same fragments.
Its validation is made by this session's adapter, so the removal rule
above is unchanged.

**Left out for now.** "Dismiss" for an unrecoverable recording, so it
comes back at every start: keeping the choice across restarts needs a
file of its own, a new on-disk format for the owner to approve; a
confirmed-only repair (every repair copies every complete fragment);
progress for long repairs, which now also covers reading each earlier
copy in full before a new one is written.

**Added since (8.6g).** "Dismiss" for an unrecoverable recording, kept
across restarts by a marker next to it, and a repair of the confirmed
part only, both from the report: see ADR-0126.

## Options considered

### Option A: a floating popover anchored to the notice

- Pros: the tab keeps its size; the menu pattern exists.
- Cons: it would cover the program preview, which the design guide
  rules out for surfaces; it needs focus handling that Production takes
  back on every render.

### Option B: a page under Settings › Recovery

- Pros: room for more detail; no layout change in Production.
- Cons: the user must leave Production to act on something found at
  startup; the notice would still be needed.

### Option C: a modal dialog at startup

- Pros: impossible to miss.
- Cons: blocks the window at startup over something that can wait;
  GPUI 0.3 has no modal primitive, and a hand-made one would trap the
  focus Production needs.

### Option D: a docked notice and report above the tab (chosen)

- Pros: calm and non-blocking; never covers the preview; the same place
  on every tab; no focus trap.
- Cons: the tab shrinks while the report is open (the list scrolls past
  240 px to limit it).

## Consequences

- Nothing is removed without the question: the only path to `discard`
  goes through a `ConfirmedRemoval` that matches the copy the user was
  told about, after a validation made in this session.
- A copy of an interrupted recording is always called partial, even when
  it holds every complete fragment; the question says how much is lost.
- A whole recording (killed at a fragment boundary) can be kept as it
  is, which needs no free space; repairing it to a copy still needs room
  for a second copy of the file.
- Hiding the notice after a repair, or quitting, forgets the validation:
  the next session checks the earlier copy again before anything can be
  removed, and writes another (`…recovered-2.mp4`) only when no earlier
  copy passes with all of the complete part.
- Escape is taken by the report while it is open, before any other view
  sees it.
- The list shows no scrollbar: past 240 px, the last lines of the list
  sit below its edge with nothing to say so.

## Verification

Unit tests with fakes cover the service (17 tests: keys, a missing and
an unreadable folder, in-progress lists and rescans, full and partial
copies, failed repairs and checks, the confirmation rule, refused and
retried removals, one step at a time), the desktop wiring (5 tests: the
tracking launcher, the scan thread, a later scan with the real
`RecorderService` leaving its file alone, no Videos folder) and the view
model (12 tests: nothing found, a failed scan, found, repairing, repaired
full and partial, failed, refused, confirm, keep, removed, done). The
app was checked on Windows on genuinely killed recordings; see
`docs/progress.md`, 2026-12-13, "Recovery at startup and the recovery
report".

## References

- ADR-0025, "Limits of repair and discard".
- `docs/design/visual-direction.md`, surfaces and status tones.
