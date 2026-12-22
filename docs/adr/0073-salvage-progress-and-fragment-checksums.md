# ADR-0073: Salvage past damage, recovery progress and fragment checksums

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.6e (salvage past a damaged middle fragment,
  progress reporting for repair and validation, per-fragment content
  checksums), with the recursive scan of the recordings folder done in
  the same package, and 7.5j (recovery of Matroska recordings, refusal
  of classic MP4 and MOV recordings). Code in
  `crates/recovery/src/walk/salvage.rs`, `splice.rs`, `progress.rs`,
  `journal.rs`, `scanner.rs`, `repair.rs`, `validate.rs`, `classify.rs`,
  `matroska.rs`, `matroska/copy.rs`, `ebml.rs`; port in
  `crates/application/src/ports/recovery.rs`; use case in
  `crates/application/src/services/recovery.rs` and
  `startup_recovery.rs`. Builds on
  [ADR-0013](0013-durable-checkpoints-and-recovery-journal.md),
  [ADR-0025](0025-startup-recovery-scanner-and-repair.md) and
  [ADR-0051](0051-one-copy-packets-and-asynchronous-durability.md).
- **Supersedes / superseded by:** none. Revises ADR-0025 in five places,
  listed under "What changes in ADR-0025", and bumps the ADR-0013
  journal format from version 1 to version 2.

## Context

ADR-0025 keeps the complete fragments of a recording up to the first
one that is not whole, and nothing after it: "Fragments after a damaged
one are never salvaged". A single bad sector in the middle of a long
recording therefore loses everything after it, though the fragments
there are intact and self-describing: each `moof` holds its decode time
(`tfdt`) and the layout of its own samples.

The structural walk cannot see damage inside sample data: a flipped
byte in an `mdat` payload keeps every size and offset valid. The
journal records how many bytes, fragments and samples were synced, but
not what they held.

Repairs and validations read the whole recording two or three times.
On a recording of tens of gigabytes that takes minutes, with nothing to
show and no way to stop except between recordings.

The scanner looked at one folder. Users who sort recordings into
subfolders (per day, per project) got no report for those.

Forces:

- Never present damaged data as whole, and never let a copy that
  differs from what the recording holds pass its validation: the
  validation is what allows the recording to be discarded.
- The writer and its durability thread (ADR-0051) must not slow down:
  no per-sample work on the recording path, no change to the sink.
- Old journals must keep reading, and a journal from a newer build must
  keep being refused, as ADR-0025 says.
- No new decoding: recovery stays codec-agnostic.

## Decision

### Journal version 2: a CRC-32 per fragment

`JOURNAL_VERSION` goes from 1 to 2 (exactly one step).
`OLDEST_JOURNAL_VERSION` is 1. Checkpoint and final records gain an
optional `checksums` list, omitted when empty:

```json
{"fragment": 7, "start": 3021, "end": 3418, "crc32": 2864434397}
```

`start` and `end` are the file offsets of the fragment's `moof` and of
the end of its `mdat`; `crc32` is the CRC-32 (IEEE) of those bytes. A
record lists the fragments completed since the previous record, so one
record of the durability thread, which coalesces checkpoints (ADR-0051),
can carry several.

**Read back, not teed.** The `JournalWriter` of the recording path
(`create_journal_file`) opens the recording a second time, read only,
and at each record reads the top-level boxes it has not covered yet,
from its last offset up to the bytes the record declares as written.
It checksums each `moof` and the `mdat` after it with `crc32fast`
(MIT OR Apache-2.0, already in `Cargo.lock`). The muxer sink is not
wrapped, so the `sync_handle`, `can_rewrite` and `rewrite_behind`
contract of the sink is untouched, and the reads happen on the thread
that writes the journal, after the recording bytes were written (and
synced, for a durable record). The bytes of a record that is not
durable may never reach the disk; a crash scan then finds them
missing or not matching, as it would without a checksum. If what
it reads does not add up (another box type, fewer fragments than the
record counts, an I/O error), that record carries no checksums and a
warning is logged once; the recording itself is never affected. The
CRC of the journal lines keeps its own 10-line implementation; the
check function of both is the same CRC-32, which a test asserts.

**Reading.** A version 1 journal reads as before; checksums found in
one are ignored. Versions 3 and above are `NewerVersion`, as before.
Checksums are kept only while fragments and offsets increase.

**Using them.** A fragment whose journal has a checksum is read whole
and must match it, at the offsets the journal recorded; otherwise it is
damaged with the new `Defect::Checksum`. A fragment without a checksum
(version 1 journals, no journal, a record without them) is checked by
structure only. The scan reads fragments whole only when it has to: a
recording whose final record matches the file is clean and is not read
whole (ADR-0025 checks a clean recording no further); every other
recording with checksums is. `RecoveryConfig::verify_checksums`
(default on) turns the check off. The repair and the validation use the
same checksums, re-read from the journal, and refuse a journal changed
since the scan.

### Salvage past damage

When the walk stops on a fragment that is not whole, a salvaging walk
(scan, repair, validation of the recording) searches the bytes after it
for the next fragment it can keep. A candidate is a `moof` whose first
child is a 16-byte `mfhd`, whose sequence number comes after the
fragments kept and is no larger than the skipped bytes could hold (56
bytes per fragment at least), and which passes every check a fragment
in place passes: structure, the layout of its samples in its `mdat`,
and its journal checksum when there is one. A `moof` that sample data
happens to contain fails these checks and is skipped. From an accepted
fragment the walk goes on as usual, expecting the next sequence numbers.
Each track's first fragment after the gap jumps by the gap; a track the
accepted fragment does not hold (the multitrack writer leaves out a
track with nothing ready) makes that jump in a later fragment, which is
not reported again as a timeline gap. Bytes that are not a fragment
between two fragments numbered one after the other are a gap of no
fragment. At most 64 gaps are skipped; after that, what remains counts
as lost.

What is kept is described by ranges, not per fragment: the gaps (start,
end, first fragment, count, what was found there, the time jump, and
whether the fragment after resumes on a sync sample) and the runs of
fragments kept after each. Memory stays bounded however many fragments
a recording has.

**The copy.** The repaired copy holds the init segment and the
fragments before the first gap as they are, then each run. In the
fragments after a gap, two fields of each `moof` are rewritten:

- the `mfhd` sequence number, renumbered so that the copy counts 1, 2,
  3, ... as ADR-0025 invariant 3 requires;
- an explicit `tfhd` base data offset, which is absolute, moved back by
  the bytes left out before it. The writer never sets one (it uses
  default-base-is-moof), so this matters for files from elsewhere only.

Decode times (`tfdt`) are kept as written. The copy's timeline jumps
where fragments are left out, and its duration includes the jump. Sample
data is never touched.

**The validation.** It walks the recording again (salvaging), derives
from that walk alone the bytes the copy must hold, and compares them
with the copy byte by byte. The only bytes in which a copy may differ
from the recording are the two fields above, holding exactly the values
the renumbering gives. A copy renumbered wrong, missing a fragment, with
fragments reordered or with a changed byte fails, and no discard is
possible on it. A copy of everything salvaged is `complete`; a copy of
the part before the first gap is not.

**What is reported.** Each gap is a `RecoveryProblem::LeftOut`: which
fragments, what was found (damage, blank space), the bytes, how far the
recording jumps there, and, when the first sample after the gap is not
a sync sample, that the picture may show damage until the next keyframe.
`Content` gains `left_out`, the part of its duration made of such
jumps, and `held()`, the duration without them. The report and the
startup recovery summary count the held time as kept, and the jumps as
missing. `SessionScan::stop` is why the walk stopped after the last
fragment it kept. A session with a gap stays `Recoverable`.

**How players treat the gap: not verified.** ISO/IEC 14496-12 gives
each track fragment its own base media decode time, so a reader that
honours `tfdt` places the samples after the gap at their original times.
Whether a given player then holds the last frame, shows nothing, or
shifts the rest of the recording earlier has not been checked: no player
or probe was run in this change. The copy's own scan reports the jump
as a timeline gap. Video after a gap that does not start on a keyframe
references frames that are not in the file; decoders usually show
damaged pictures until the next keyframe, which is why it is reported.

### Progress of repairs and validations

The port gains `repair_reporting` and `validate_reporting`, which take a
`ProgressReport` callback. Their provided versions call `repair` and
`validate` without reports, so fake ports and adapters without progress
keep working. Progress is bytes of work: for a repair, the recording
walked, then the copy written and walked; for a validation, the copy
walked, the recording walked, and the copy compared. Within one call
`done` never goes down, reports come at most once per hundredth of the
total besides the first (`done` 0) and the last, and a step that
completes ends with `done == total`. `RecoveryConfig::progress_steps`
(default 100) sets the hundredth. Reports come on the thread doing the
work. Cancelling the call's `CancellationToken`, from inside a report if
need be, stops the step at its next chunk (1 MiB or one fragment): a
cancelled repair removes its files, a cancelled validation records
nothing. `RecoveryService::repair_reporting` reports each session's
repair and validation with the session's index.

### Subfolders

A scan looks into subfolders down to `RecoveryConfig::max_depth` levels
(default 3; 0 scans the folder alone) and lists at most `max_folders`
folders (default 1 000), folders in name order, depth first, after the
files of the folder itself. Symbolic links and junctions are never
followed: entries whose type is a link are skipped, and each subfolder
is checked again with `symlink_metadata` before it is read. Subfolders
that cannot be read are listed in `RecoveryScan::unreadable_folders`
instead of failing the scan. Recordings in progress given with their
folder are matched in that folder only; a bare file name matches that
name in every folder scanned, which errs towards not reading a file.

### Matroska recordings

`Recording::start` accepts fragmented MP4, Matroska and WebM, and
refuses classic MP4 and MOV before anything is created, with the reason:
such a file is unreadable until it is finished, so a crash would lose
all of it (`Container::survives_a_crash`). Fragmented MP4 stays the
default. ADR-0070 explains why classic files cannot be checkpointed.

The scan recognises a Matroska or WebM file by its EBML header, whatever
its journal says, and walks it without decoding, as it walks MP4
fragments (`crates/recovery/src/matroska.rs`, `ebml.rs`):

- The header: `DocType` `matroska` or `webm`, one `Segment`, and before
  the first `Cluster` an `Info` and a `Tracks` of 1 to 64 entries with
  distinct numbers. A cut there is an incomplete header; anything else
  wrong is a damaged one. A file another application wrote (its
  `MuxingApp` is not Open Record) without a journal is not a recording.
- A complete cluster is the unit, as a fragment is: the journal's
  checkpoints count clusters as fragments and blocks as samples (the
  Matroska writer's checkpoint ends on a closed cluster, ADR-0070). Each
  cluster starts with its `Timestamp` and holds `SimpleBlock`s without
  lacing, of declared tracks; anything else in it is damage. A cluster
  of known size ends where its size says; one of unknown size (the live
  layout, or a crash before the writer filled its size in) ends where
  the next level 1 element starts or the segment ends. One that runs to
  the end of the file is cut, unless the journal's durable record ends
  exactly there: the writer closed and synced it, and nothing else
  vouches for a cluster.
- Times: block time (cluster time plus offset, in `TimestampScale`
  units) minus the track's `CodecDelay`, plus its `DefaultDuration` or,
  without one, the time since the track's previous block. A Matroska
  time has a resolution of one millisecond, so the scan tolerates two
  ticks of difference with the journal's duration before it reports
  one.
- After the clusters, only the `Cues` and other level 1 elements; a
  cluster after them is damage. Salvage past damage and checksums do
  not apply: the walk stops at the first cluster that is not whole, and
  the journal of a Matroska recording carries no checksums (its writer
  does not read the recording back).

The repaired copy keeps every byte of the recording at its offset up to
the end of its last complete cluster, so every position in the file
stays right, and rewrites in place, in the room the writer kept:

- the segment's 8-byte size, to the copy's segment;
- the `SeekHead` and the `Void`s after it, to a `SeekHead` naming the
  `Info`, the `Tracks` and the new `Cues`;
- the `Info`'s `Duration`, or the `Void` kept for it, to the duration of
  the clusters kept (an 8-byte float, or a 4-byte one in less room);
- the 8-byte unknown size of each cluster kept.

It appends `Cues` built as the writer builds them: one cue point per
cluster that starts with a keyframe of the first track. A part without
room is left as it is; an unknown size and a missing `Duration` are
valid Matroska. The copy's content (`Content::bytes`) is the end of its
last cluster in the recording; the copy is longer by its `Cues`. The
validation walks the copy, finds the recording's cluster boundary there,
compares what both hold, then rebuilds the copy's bytes from the
recording and compares them byte for byte, as for a salvaged MP4 copy.

Classic MP4 and MOV files (an `mdat` before any `moov`) are recognised
too: one whose `moov` was never written is reported as not recoverable,
with the reason (`UnrecoverableReason::MovieMissing`): "the file is a
classic MP4 or MOV whose index is written only when it is finished, and
that index was never written". A classic file whose `moov` is whole is
not a recording; with a journal whose final record has its length, it
is clean. The scan lists `.mp4`, `.mkv`, `.webm` and `.mov` files.

Journals name their container with `journal_container`: `fmp4`, `mkv`,
`webm`, and `mp4` and `mov` for files of builds that did not refuse
them. A new name needs no new field, so the journal stays at version 2;
a name recovery does not know is still an unsupported container.

### What changes in ADR-0025

1. "Fragments after a damaged one are never salvaged" no longer holds:
   whole fragments after it are kept as above, and nothing is decoded.
2. A repaired copy is a byte-identical prefix only when nothing was left
   out; otherwise it differs from the recording in the two fields above.
   A Matroska copy differs in the fields listed above and ends with its
   `Cues`.
3. Invariant 3 (sequence numbers 1, 2, 3, ...) still holds for every
   file the writer produces and for every copy; a recording with a gap
   breaks it, and the gap is what the salvage reports.
4. The scan reads subfolders.
5. Recovery reads Matroska and WebM recordings, a complete cluster being
   a fragment, and says why a classic MP4 or MOV file cut before its
   `moov` cannot be recovered.

## Options considered

### Salvage: rewrite the copy, or keep the recording's bytes

Keeping the fragments after a gap byte for byte would leave a copy whose
sequence numbers skip, which the walker, and possibly other readers,
treat as damage; the copy would not be a valid recording of its own.
Rewriting more (decode times, to close the gap) would move audio and
video against the wall clock and hide that something is missing.
Renumbering only, with the validation checking exactly those bytes, is
the smallest change that gives a valid file.

### Checksums: tee the sink, or read back

A sink wrapper that hashes as bytes go by sees the bytes before the
operating system has them, and must forward the sink's sync and rewrite
hooks; the classic writers rewrite earlier bytes. Reading the recording
back after each sync checks what the file holds and leaves the sink
alone, at the cost of reading every byte once more on the journal
thread.

### Checksums: per sample, or per fragment

Per sample would locate damage more finely, but the repair keeps or
drops whole fragments anyway, and per-sample records would grow the
journal by the number of frames.

### Matroska copies: rewrite the file, or patch it in place

A copy that drops the `SeekHead` and `Void`s and writes the header anew
would move every cluster, so every position (cue points, `SeekHead`)
would have to be computed again, and the validation could no longer
compare the clusters byte for byte with the recording. Patching only
the fields the writer keeps room for leaves every cluster at its offset,
and a field without room is simply left as the live layout has it.

### Progress: a channel, or a callback

A callback on the working thread needs no extra thread and lets the
caller forward to a channel if it wants one; a channel in the port
would fix one way of consuming it.

## Consequences

- One bad region in the middle of a recording now loses only the
  fragments it touches, at the price of a timeline jump in the copy.
- Recordings not stopped cleanly are read whole at scan time when their
  journal has checksums: a scan of a long crashed recording reads all of
  it. A clean recording is not. A recording that ends in blank space or
  a cut fragment is also searched to its end for a fragment to keep.
- The journal grows by one checksum entry per fragment, 60 to 80 bytes
  depending on the offsets; a recording of one hour in fragments of
  100 ms adds 2 to 3 MB, below the 64 MiB cap of the reader.
- The journal writer reads the recording back once; on the same disk
  this is extra read bandwidth on the durability thread (ADR-0051), not
  on the encoder or muxer threads. A sink without a sync handle has no
  durability thread: its journal, and these reads, run on the mux
  thread. The recording file of the desktop app has one.
- Discarding a recording after a salvaged copy passed its validation
  also discards the damaged bytes that were left out.
- Scans of a folder with many subfolders take longer; the depth and
  folder caps bound that.
- Matroska recordings can be offered: a crash loses at most the cluster
  being written, as with fragmented MP4. Their journals have no
  checksums, so damage inside a block's data is not found; and a cluster
  of unknown size at the end of a file without a journal counts as cut.
- A classic MP4 or MOV file can no longer be recorded; one left by an
  earlier build is reported with the reason it cannot be recovered.
- The scan reads `.mkv`, `.webm` and `.mov` files that are not
  recordings, and reports them as such.

## Verification

Tests on generated recordings (`crates/recovery/tests/salvage.rs`,
`checksums.rs`, `progress.rs`, `scan.rs`, `repair.rs`) and on
hand-built files (`crates/recovery/src/walk/tests.rs`):

- damage at the start (fragment 1 blank), in the middle, at the end, and
  in two places: the fragments kept, the copy byte for byte against an
  independently built expectation, its validation, and the copy scanned
  on its own;
- an explicit base data offset after a gap, moved in the copy; a stray
  `moof` in sample data skipped; a fragment numbered too far ahead
  refused;
- copies renumbered wrong, missing their last fragment, with fragments
  swapped, or with a changed sample byte: validation fails and discard
  is refused;
- a version 1 journal (bytes captured from the version 1 writer) reads
  as before; the recording-path writer journals one checksum per
  fragment that matches the file; a changed sample byte is found by its
  checksum and not without it;
- progress reports that only go up, end at the total, stay within the
  throttle, and a cancel from inside a report that leaves no file and no
  validation;
- subfolders to the depth limit with a symbolic link and junctions
  pointing back up, created only inside the test's temporary folder.

Matroska and classic files (`crates/recovery/src/matroska/tests.rs`,
`crates/recovery/tests/matroska.rs`, `tests/tests/recovery_matroska.rs`,
`crates/application/src/services/recording.rs`):

- a file from the Matroska writer cut at every byte keeps exactly the
  clusters its checkpoints count; copies of cuts with sizes filled in
  and of the live layout are whole, have every size, `Cues` and the
  recording's content; a copy of every cluster equals the finished file
  but for the 8 bytes of the `Duration`'s value;
- laced blocks, an unknown track, a `BlockGroup`, blank bytes and a
  stray EBML header in a cluster stop the walk there; a foreign
  `MuxingApp` and another `DocType` are told apart;
- through `FileRecovery`, cuts at every cluster and inside blocks, with
  a file sink and a pipe sink, are scanned, repaired and validated; a
  finished recording is clean; classic MP4 and MOV files cut before
  their `moov`, journaled or not, are not recoverable with the reason;
- rav1e AV1 and Media Foundation AAC through the multitrack mux loop
  with an `mkv` journal, cut at every cluster, in a block header and
  half-way through a cluster: each copy read by the in-repo EBML reader
  (sizes, `Duration`, `SeekHead`, `Cues` equal to the writer's) and
  decoded by Media Foundation on Windows to the fragmented control's
  pictures and the 440 Hz tone;
- a recording plan asking for MP4 or MOV is refused with the reason;
  one asking for Matroska or fragmented MP4 starts.

Not verified: players' handling of the gap, Linux and macOS (links and
permissions behave differently there), and subfolders that cannot be
read. For Matroska: other players than Media Foundation, files of other
writers with a journal, WebM copies in a player, and a recording of the
desktop application in Matroska (its plan asks for fragmented MP4).
