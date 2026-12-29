# Recovery

Part of the [Open Record user guide](../user-guide.md).

## Recordings cut short

Every recording is written in a form that stays readable up to its last
complete part, with a recovery journal (`.orjournal`) next to it until it is
finished. When Open Record or
the computer stops in the middle of a recording, at most the last
moments are lost.

At each start, unless you [turned that off](#settings--recovery), the app
looks in the recordings folder, on a thread of its own, for recordings
that were not stopped cleanly. When it finds some, a
notice at the top of the window says how many need attention; **Review**
opens the report, **Hide** hides the notice until the next start.

The report, **Earlier recordings**, lists each one with what was found,
and offers, one step at a time:

- **Repair to a copy**: writes a new copy next to the recording, or in
  [the folder you chose](#settings--recovery), with `recovered` added to
  its name (as in `clip.recovered.mp4`), and checks it. The original
  is never changed. MP4, MKV and WebM recordings can be repaired, and
  recordings that were to be finished as classic MP4 or MOV.
- **Copy the confirmed part**: when the journal confirms only part of the
  recording as saved to disk, copies that part. The report says how much
  the copy keeps and how much is missing.
- **Keep as is**: for a recording that is complete but was not stopped
  cleanly; it is checked, then kept as a finished recording.
- **Remove the original…**: after a repair, removes the original, only
  after a question that says whether the copy is partial. This cannot be
  undone.
- **Dismiss…**: for a recording nothing can be recovered from, after a
  question. Nothing is deleted: it stays on disk and is not listed again
  unless the file or its journal changes.

**Check again** looks at the folder again. When the folder you chose is
not there, for example because its drive is not connected, the notice
says so: connect the drive, then check again. A recording that another
program has open may not be readable: the report says so and never gives
it up; close it there, then check again. A recording written by a
newer version of Open Record is left alone. The file being recorded is
never touched. The report works from the keyboard.

## Settings > Recovery

- **Unfinished recordings** says what the last check found. **Scan now**
  looks again at once.
- **Look for unfinished recordings at startup** turns the check at
  startup off or on; a change applies at the next start.
- **Folder for repaired copies.** **Choose folder** sends the next copies
  there; **Next to each recording** goes back. A copy never replaces a
  file. When the folder is missing or full at the repair, the copy goes
  next to its recording and the report says so.
- **Emergency reserve.** The space held on the drive while recording, 64
  to 4096 MiB, 256 unless you change it, given back when the drive is
  full so the file can be finished. The next recording uses the new size.
- **How recordings are kept safe** explains that nothing is removed on
  its own: originals, copies and dismissed recordings stay until you
  remove them.

The recordings library also marks an interrupted recording ("Interrupted:
the recovery report can repair it") and lists repaired copies
([Recording and the library](recording-and-library.md#the-recordings-library)).

## When Open Record itself crashes

- **Crash logs.** When Open Record crashes, it writes a crash log in the
  `crash-logs` folder of your settings folder, with keys, paths and
  quoted names removed. The last ten are kept. What is
  sent of them is in [What the statistics hold](../../telemetry.md).
  **Crash logs** in Settings > Privacy shows the folder, opens it, and
  deletes the logs after a question.
- **Safe mode.** When the last two starts did not finish, Open Record
  starts in **Safe mode**: it opens none of the saved scenes and their
  sources, the saved layout, the audio routing or plugins, and saves
  nothing over them. A banner says so. To leave safe mode, close Open
  Record and start it again. You can also ask for safe mode by starting
  Open Record with `--safe-mode`; then start it again without that
  argument to leave.
- **Starting it twice.** On Windows, Open Record runs once per user:
  starting it again brings its window forward. If that window does not
  answer for 5 seconds, a new one opens. While Open Record is closing,
  for example to finish a recording, the new start waits for it. To
  start in safe mode, close Open Record first.

Not checked for this guide: a real power cut, and safe mode opened in the
window.
