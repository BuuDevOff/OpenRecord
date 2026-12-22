# ADR-0025: Startup recovery scanner, repair to a separate file and validation

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 8, "startup recovery scanner, repair/remux
  to separate output, validation before deleting temporary files and
  user-facing recovery report". Builds on
  [ADR-0002](0002-hexagonal-architecture.md),
  [ADR-0010](0010-fragmented-mp4-muxer.md),
  [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md) and
  [ADR-0013](0013-durable-checkpoints-and-recovery-journal.md).
- **Supersedes / superseded by:** none. Revises one sentence of ADR-0013
  (where the journal cross-check lives, see "Placement").
- **Amended by:** ADR-0073 (salvage past damage and the other changes
  listed in its "What changes in ADR-0025").

## Context

ADR-0012 and ADR-0013 leave three things on disk after a crash: a
fragmented MP4 that may be cut or damaged anywhere, its journal
(`clip.mp4.orjournal`), and nothing that looks at them. `TASK.md`
section 8 asks for a startup scanner, repair to a separate output,
validation before anything is deleted, and a report in plain words.

Forces:

- **Never make things worse.** The original recording and its journal
  are evidence. A scan must not create, rename or write a single byte.
  A repair writes a new file and never replaces an existing one. A
  delete happens only on an explicit request, after a validation.
- **Recordings are large.** A recording can be many GB. The existing
  `openrecord_muxing::scan_fragmented_mp4(&[u8])` needs the whole file in
  memory, and the recovery adapter may not depend on the muxing adapter
  (ADR-0002).
- **The journal and the file can disagree.** After a power cut, the file
  can hold fragments that look whole but were never synced; it can also
  hold less than a durable checkpoint claims, if the disk lied about a
  flush. Neither source is trusted blindly.
- **More writers are coming.** The audio track and the GPU encoder track
  will add audio tracks and H.264/HEVC sample entries. Checks that depend
  on one codec or one track would break.
- **No decoding.** Recovery runs at startup on any machine; it cannot
  depend on FFmpeg, and it never decodes sample data.

## Decision

### Placement

All file work lives in the recovery adapter (`crates/recovery`): a
streaming ISO BMFF walker over `Read + Seek`, the cross-check with the
journal, session classification and, in step 2, repair, validation and
discard. `crates/recovery` takes no runtime dependency on
`crates/muxing`; muxing is a dev-dependency only, to generate real files
in tests, which the architecture check exempts.

**This revises ADR-0013**, which said the cross-check "will live in the
application layer or the composition root" because the recovery adapter
cannot use the muxing scanner. With its own walker, the recovery crate
does the check itself and ADR-0002 holds without an adapter-to-adapter
edge.

The application layer holds the port, the session model, the
`RecoveryService` use case and the report.

### Port

`RecoveryPort` becomes synchronous and blocking, like
`DestinationRepository` and `ResourceMonitor`:

```rust
pub trait RecoveryPort: Send + Sync {
    fn scan(&self, directory: &Path, in_progress: &[PathBuf])
        -> Result<RecoveryScan, RecoveryError>;
    fn repair(&self, session: &SessionScan, extent: RepairExtent,
        cancel: &CancellationToken) -> Result<RepairOutput, RecoveryError>;
    fn validate(&self, session: &SessionScan, output: &Path,
        cancel: &CancellationToken) -> Result<Validation, RecoveryError>;
    fn discard(&self, session: &SessionScan, validation: &Validation)
        -> Result<Discarded, RecoveryError>;
}
```

A scan does file I/O proportional to the number of fragments, and a
repair or a validation reads whole recordings, so the port is called
from a background thread, never from the GPUI thread; the long
operations take a `CancellationToken`. The previous async `scan` stub
and `RecoveryEntry` are removed; nothing used them. `RecoveryJournal` is
unchanged. `discard` takes the validation it relies on, so the caller
states which check allows the removal; the adapter still accepts only
its own.

The model, in `ports/recovery.rs`: `FileFingerprint`, `Fingerprints`,
`TrackKind`, `TrackContent`, `Content`, `JournalFinding`,
`SessionStatus`, `UnrecoverableReason`, `StopReason`, `Defect`,
`LostTail`, `LostBasis`, `RecoveryProblem` (whose `Display` is a plain
English sentence), `SessionScan`, `RecoveryScan` and `RecoveryError`.
Errors and problems name files by their file name only, never by their
full path. `JournalFinding::NotRead` marks the journal of a recording in
progress, which is not read. The repair step adds `RepairExtent`,
`RepairOutput`, `Validation`, `ValidationMismatch` and `Discarded`, a
plain `Display` for `SessionStatus` with `is_repairable` (`Whole` and
`Recoverable` only), and the refusals of `RecoveryError`.

The adapter is `openrecord_recovery::FileRecovery`, built from a
`RecoveryConfig` (recent window 15 s, zero disables it; journal cap
64 MiB; walker caps of 16 MiB for `ftyp`/`moov`, `moof` and `mfra`;
free-space margin 256 MiB), with `with_space_probe` to replace the
free-space query in tests.

### The walker

The walker reads box headers and seeks over `mdat` payloads. It reads
into memory only `ftyp` and `moov` (16 MiB cap each), each `moof` body
(16 MiB cap) and an `mfra` (16 MiB cap). Besides those it holds the
running per-track totals and a few boundaries: the end of the init
segment, the last one, and the offsets its caller names (the scanner
names the journal's durable record, a repair its target, a validation
the copy's length). What it holds therefore does not grow with the
number of fragments. An init segment may declare at most 64 tracks (and
64 `trex`); more is header damage. Without these two bounds, a walk kept
every track's totals once per fragment: a 3.3 MB file of 10 000 tracks
and 2 000 fragments of 56 bytes made it hold 320 MB (measured during
review), and a `moov` under its cap can declare tens of thousands of
tracks. The file length is taken once, when the file is opened, so a
file that is still growing is walked as a consistent prefix. All
arithmetic is checked `u64`; the walker never panics and never reads or
decodes sample data. Every loop advances by at least one box header per
iteration or is bounded by a box body already under its cap.

Box headers: size 1 means a 64-bit `largesize` follows. Size 0 ("to the
end of the file") is rejected: the ADR-0010 writer never writes it. A
header of 8 zero bytes is unwritten space. A size smaller than its
header is damage. A box that ends past the end of the file means the
file was cut.

**Writer invariants.** These rules hold for every file the ADR-0010
writer produces. Any change to the writer must keep them, or update this
ADR and the walker in the same change:

1. Top level: `ftyp`, then `moov` immediately, then `moof` + `mdat`
   pairs, then at most one `mfra` that ends exactly at the end of the
   file. Anything else is damage.
2. `moov` declares each track with `tkhd` (track ID), `mdhd` (timescale
   above 0), `hdlr` and a first sample entry; its sample tables are
   empty, track IDs are unique, and `mvex` holds exactly one `trex` per
   track.
3. Each `moof` starts with `mfhd`, whose sequence numbers go 1, 2, 3 and
   so on, and holds at least one `traf`. Each `traf` starts with a
   `tfhd` naming a declared track.
4. Exactly one `mdat` follows each `moof`, and the sample data of all the
   runs of that `moof` fills its payload exactly, with no overlap and no
   gap.
5. `mfhd`, `tfhd`, `tfdt` and `trun` are exactly as long as their
   version and flags say.

Init segment checks (codec-agnostic, and track-count-agnostic up to 64
tracks): `ftyp` is at least 16 bytes; per `trak`, `tkhd` version 0 or 1,
`mdhd` version 0 or 1
with a timescale above 0, the `hdlr` handler (`vide` video, `soun`
audio, anything else other), the first `stsd` entry's 4CC as a codec
label (never parsed); `stts`, `stsz`/`stz2` and `stco`/`co64` counts of
0; the `trex` defaults are kept. A file cut inside `ftyp` or `moov`, or
with zeros where they should be, is `HeaderIncomplete`; a malformed one
is `HeaderDamaged`; one without `mvex`/`trex`, or with samples in
`moov`, is `NotFragmented`.

Fragment checks. A failure rejects the fragment and the walk stops at
the previous boundary:

- the `moof` is within its cap; its children are `mfhd` first, then
  `traf` boxes; `pssh`, `free` and `skip` are skipped; any other type is
  damage;
- `traf` children: `tfhd` first, then `tfdt` (optional, version 0 or 1)
  and `trun` boxes; `sdtp`, `sbgp`, `sgpd`, `subs`, `saiz`, `saio`,
  `senc`, `free` and `skip` are skipped; any other type is damage, so a
  flipped byte in any box type of our writer is caught;
- `tfhd` and `trun` flags outside the defined ones are damage; a `trun`
  with `sample_count` samples must be exactly as long as its header plus
  `sample_count` times its per-sample fields;
- a `traf` flagged `duration-is-empty` holds no samples;
- the resolved byte range of every run lies inside the following `mdat`
  payload, and the runs fill it exactly without overlap.

Offsets, sizes and durations (**unverified against the ISO text**, see
References):

- A sample's size comes from `trun`, else the `tfhd` default, else the
  `trex` default; its duration likewise.
- The base offset is the `tfhd` `base_data_offset` when present; else
  the `moof` start when `default-base-is-moof` is set; else the `moof`
  start for the first `traf` and the end of the previous `traf`'s data
  for later ones.
- A `trun` `data_offset` is signed and added to the base; a negative
  result is damage. A `trun` without one continues right after the
  previous run, or starts at the base for the first run.
- An explicit absolute `base_data_offset` stays valid in a repaired file
  because the repaired file is a byte prefix of the original.

Soft checks, reported and never rejected: a `tfdt` that differs from the
end of the track's previous fragment is a timeline gap or overlap.
Rejecting it would blame the wrong fragment when a duration byte flipped
in the fragment before.

**Limits of the checks.** Bytes inside `mdat` payloads, sample
durations, sample flags, composition offsets, `tfdt` times, the `trun`
version byte (it only changes how composition offsets are signed) and
the `default-base-is-moof` flag of a single `traf` (both rules give the
same base) cannot be checked without decoding. fMP4 carries no
checksum. A flip there passes; tests assert this limit.

Boundaries: the end of the init segment, then the end of each validated
fragment. Each boundary carries cumulative per-track samples and end
ticks. A track's duration is its end ticks times 10^9 over its
timescale, floored in `u128`, as the writer computes it. `Content`
sums samples over all tracks; its duration is the longest track, as in
`MuxSummary`.

Why the walk stops: `EndOfFile` (the file ends exactly at a boundary, or
after a valid `mfra`), `Cut` (a box ends past the end of the file; when
the cut fragment's `moof` is whole, its per-track durations are kept),
`Damaged { fragment, defect }`, or `Unwritten` (zero bytes where a box
header should be: the power-loss model of ADR-0013, and a future
preallocated file). Fragments after a damaged one are never salvaged:
frames depend on earlier frames and nothing is decoded.

### The journal

The journal is read whole (64 MiB cap) with the existing `read_journal`.
The media path is always the journal's own file name without
`.orjournal`; the header's `media` must be a plain file name (no
separator, no `..`, not absolute) equal to it, or the journal is
reported as naming another file and ignored.

- A header version above `JOURNAL_VERSION` is `NewerVersion`: refused,
  and the media is not even opened. When the first line is not today's
  header record, its `version` is still read: any JSON object on a first
  line whose checksum holds names its version, so a later version may
  add, drop or rename every other header field, or retype the record.
  What every version must keep is the line format (JSON, a space, the
  CRC-32 in 8 hexadecimal digits, a newline) and an integer `version` in
  the first line. A journal that breaks even that reads as corrupt.
- No header, or version 0: the journal is corrupt; the file is checked by
  the walk alone, and that is reported.
- A container other than `fmp4`: unrecoverable, unsupported container.
- Trailing bytes that contain a newline mean a damaged record, reported.
  Trailing bytes without a newline are a record torn by the crash, which
  is normal and not reported.

### Classification

Applied in order:

| # | Condition | Status |
|---|-----------|--------|
| 1 | Media listed by the caller as being recorded | `InProgress`, nothing read |
| 2 | Journal version newer than this build | `NewerVersion` |
| 3 | Usable journal whose container is not `fmp4` | `Unrecoverable(UnsupportedContainer)` |
| 4 | Media missing / cannot be opened or read | `Unrecoverable(MediaMissing / Unreadable)` |
| 5 | Media is 0 bytes, journal finalized at 0 bytes, 0 fragments, 0 samples | `Clean` (empty recording stopped cleanly) |
| 5 | Media is 0 bytes otherwise | `Unrecoverable(Empty)` |
| 6 | Cut inside `ftyp` or `moov` (or fewer than 8 bytes) | `Unrecoverable(HeaderIncomplete)` |
| 6 | Not `ftyp`, malformed, or no `mvex`, without a journal | `NotARecording` |
| 6 | Not `ftyp`, malformed, or no `mvex`, with a journal | `Unrecoverable(HeaderDamaged / NotFragmented)` |
| 7 | Init segment but no complete fragment | `Unrecoverable(NoCompleteFragment)` |
| 8 | Fragments and a clean end, finalized record matching bytes, fragments and samples | `Clean` |
| 8 | Fragments and a clean end, finalized record that does not match | `Whole`, problem `FinishedButChanged` |
| 8 | Fragments and a clean end, journal not finalized | `Whole` (crash at a boundary, or a cancelled recording) |
| 8 | Fragments and a clean end, no journal | `Clean` |
| 8 | Fragments and a clean end, journal corrupt, unreadable or naming another file | `Whole`, problem reported |
| 9 | Fragments, then cut, damaged or unwritten | `Recoverable` |

A whole file without a journal cannot be told apart from a file cut
exactly at a fragment boundary; both are `Clean`. A journal file that
exists but is corrupt, unreadable or names another file still counts as
"with a journal" for row 6: the file was meant to be a recording.

Unreadable files (permission denied, locked) get their own reason so
that one file cannot fail the whole scan.

### Cross-check with the journal

With a usable journal, let D be the durable final record, else the last
durable checkpoint:

- D beyond the recovered bytes: `JournalAheadOfFile` ("the disk may have
  lost data"); nothing is confirmed.
- D on a boundary whose fragment and sample counts match: `confirmed` is
  the content up to D. Content recovered beyond D gets `NotConfirmed`:
  written but never synced, it can look whole after a power cut and hold
  stale data.
- D elsewhere, or counts that differ: `JournalDisagrees`; the file is
  trusted.
- No durable record (`SyncPolicy::Never`): `NotConfirmed` over
  everything.

The cross-check never widens what is recovered beyond the walk. It runs
for `Whole` and `Recoverable` sessions; a `Clean` session is confirmed
when its final record is durable, and is not checked further.

**Lost tail**, only ever a lower bound: the bytes after the recovered
prefix, and at least the larger of the cut fragment's own duration
(exact, when its `moof` is whole) and the journal's last checkpoint or
final duration minus the recovered duration. With neither, only the
bytes are reported; nothing is guessed from the bit rate. Frames still in
the encoder or the muxer at the crash are never in the file (bound in
ADR-0012).

### Discovery

A non-recursive `read_dir` of the directory the caller passes; regular
files only (`DirEntry::file_type`, so symbolic links are skipped).
Sessions are every `*.orjournal`, plus every `*.mp4` (any case) without
one. Files named like a session's repair output (`<stem>.recovered.<ext>`
and `<stem>.recovered-2.<ext>` to `-99`) are linked to it; non-empty
ones are outputs, empty ones and `*.orpartial` files are leftovers of an
interrupted repair. Leftovers with no session are listed as orphans and
never deleted by the scan; that includes an empty `*.mp4` named like a
copy of a recording that is gone. A non-empty copy whose recording is
gone is a recording of its own (`solo.recovered.mp4` without
`solo.mp4`). File names that are not valid Unicode are skipped.

Files are opened with `File::open` only. On Windows, std's default share
mode does not block a live writer. Fingerprints (length, modification
time) come from `File::metadata` on the opened file
(`GetFileInformationByHandle`, `fstat`); `DirEntry::metadata` is not
used because on Windows it comes from the directory listing. Results
are sorted by file name.

**Recordings still being written.** The caller passes the paths it is
recording to; they are `InProgress` and not read. A path matches a
recording of the scanned directory when its parent is that directory
(compared as given, then canonicalized) or empty, and its file name is
equal ignoring ASCII case. The match is over-inclusive on purpose: a
recording wrongly taken as in progress is only left alone. For other processes, a
recent-change flag is set when the media or the journal changed within
a window (15 s by default): a live recording closes a fragment at least
every ~2.5 s (2 s fragments, canvas repeats of ADR-0012). Repair is
allowed despite the flag, since copying a prefix of an append-only file
is harmless; discard is refused. The composition root must pass the
outputs it is recording; discard is never offered for a session that is
recording.

### Repair

`repair` accepts `Whole` and `Recoverable` sessions only
(`NotRepairable` otherwise) and copies a byte-identical prefix of the
recording: `ftyp` and `moov` verbatim, then the complete fragments up to
the chosen boundary, every complete one (`AllComplete`, the default) or
only those the journal confirms (`ConfirmedOnly`, refused with
`NothingConfirmed` when the journal confirms none). No `mfra` is written
and nothing in `moov` is patched, so the copy stays valid for any codec
and track count, explicit base offsets stay right, and the validation
is an exact comparison. In order:

1. The recording is opened once, read only. Through that handle it is
   walked again; the chosen boundary must still hold exactly the content
   the scan reported, or the repair is refused with `ChangedSinceScan`.
   The copy later reads from the same handle, and a short read is also
   `ChangedSinceScan`.
2. Unfinished files of an earlier repair of this recording are removed:
   its `<copy>.orpartial` files, and its copies that are empty. The
   directory is listed again for this, rather than trusting the scan's
   list, which may be stale (an empty copy then may hold data now); a
   copy is removed only if it is still empty. A file with a journal of
   its own is a recording, named like a copy or not, and is never
   removed. Leftovers of other recordings and orphan leftovers are never
   touched.
3. Free space: `SpaceProbe::available` (`SystemSpace`, through `fs4`
   `available_space`, the bytes available to the calling user) must be
   at least the copy plus `free_space_margin` (256 MiB by default), or
   the repair is refused with `InsufficientSpace`. A failed query refuses
   it with `FreeSpaceUnknown`.
4. The final name, `<stem>.recovered.<ext>` then `-2` up to `-99`, is
   reserved with an empty file created with `create_new`, which never
   replaces anything. A name whose `.orpartial` already exists is
   released and the next one tried; with all 99 taken, `NoOutputName`.
5. The data goes to `<copy>.orpartial`, also created with `create_new`,
   in 1 MiB chunks, checking the cancellation token before each.
6. `sync_all`, then the copy is walked: its length must be the boundary,
   it must end right after its last fragment, without an index, and hold
   exactly the chosen content (`CopyCheckFailed` otherwise).
7. `std::fs::rename` over the empty reserved file, then on Unix the
   directory is synced (`sync_parent`, now shared with the journal).

Any error or cancellation removes the reserved file and the `.orpartial`
file, each only while it still has the length the repair gave it, so a
file someone else put under one of these names is left alone. Hard links
were rejected for publishing: `CreateHardLinkW` works only on NTFS.

### Validation

`validate(session, output)` accepts `Whole` and `Recoverable` sessions
only and only reads. A separate `output` must be a regular file in the
recording's folder, named as one of its copies (`NotAnOutput`
otherwise). The recording and its journal (or its absence) must still
have the length and modification time the scan of `session` saw, or the
validation is refused with `ChangedSinceScan`, naming the file that
changed, and an earlier passing validation of the recording is
withdrawn. The session's status and the journal version it was read
with come from that state: without this check, a recording that grew
after its scan made an older copy of 6 fragments validate (as partial)
and a discard then removed the recording of 12 fragments (reproduced
during review), and a journal replaced after the scan (by a newer
version's, say) was removed unread. It passes when:

- the copy ends right after a complete fragment, without an index;
- its length is a fragment boundary of the recording (after at least one
  fragment), walked again now;
- it holds the same fragments, the same tracks (identifier, kind,
  codec) and the same samples and duration per track as the recording up
  to that boundary;
- it equals the recording's first bytes, compared in 1 MiB chunks with
  cancellation, which is stronger than a hash of either.

`Validation` carries what was expected and found, every mismatch in
plain words, and `complete`: whether the copy holds every complete
fragment the recording has (false for a confirmed-only copy).

Passing the recording itself as `output` validates in place, to keep a
whole recording as it is: it passes when the recording ends at a clean
end of file and holds what its scan found. A `Recoverable` recording
fails that check (its end is cut, damaged or blank).

A passing validation is recorded by the `FileRecovery` that made it
(clones share the record), keyed by recording, with the length and
modification time of the recording, its journal (or its absence) and
the checked file. Any other validation of the same recording replaces
it; a failed one removes it.

### Discard

`discard(session, validation)` is the only operation that removes a
recording. It is refused with `NotValidated` unless the adapter holds a
record for this recording and the validation given passed, is about
this recording, and names the recorded file and mode; a validation made
by another instance, made before a restart, or built by hand removes
nothing. Then:

- the recording, the journal and the kept file are opened again and
  must have the recorded lengths and modification times
  (`ChangedSinceValidation` otherwise);
- neither the recording nor its journal may have changed within the
  recent window (`RecentlyModified`);
- the kept file is walked again and must still be whole;
- the journal is removed first, then the recording (only the journal
  for an in-place validation), and on Unix the directory is synced. The
  record is dropped, so one validation removes once.

Journal first: if the process dies in between, what is left is a
recording without a journal next to its validated copy, which the next
scan shows again. The other order would leave a journal whose recording
is gone, which no validation could ever clear.

The journal a discard removes is therefore the one the scan read: the
scan classified it (a newer version makes the session `NewerVersion`,
which cannot be validated), the validation required its scanned length
and modification time, and the discard requires the validated ones.
That holds while a newer version keeps the first-line format (see The
journal); a journal this version cannot read even that far is corrupt,
and a discard after a validated copy removes it like any other. Before
this review, a version 2 header without today's `session` and
`container` fields read as corrupt, its recording as `Whole`, and an
in-place validation then a discard would have removed it.

### Use case and report

`openrecord_application::services::recovery::RecoveryService` wraps
the port. `scan` returns a `RecoveryReport`; `repair(sessions, extent,
cancel)` repairs the given sessions one after the other and validates
every copy it wrote, returning a `RepairResult` per session (once the
token is cancelled, the sessions not started report `Cancelled`);
`validate` and `keep_as_is` check a copy or a whole recording;
`discard(session, validation)` refuses a validation that did not pass or
is about another recording, then asks the port. Nothing calls `discard`
on its own.

`SessionReport` says per recording, in plain words: what it is (one
sentence), what a repair keeps, what the journal confirms, what is known
to be lost (a lower bound, with the note that frames still being encoded
never reached the file), the copies made earlier, and every problem. A
recording needs attention when it has a journal and is not `Clean`, or
is `Recoverable`, and never while it is `InProgress`. Every text names
files by their file name only.

`cargo run -p openrecord-recovery --example recover -- <folder>
[--repair] [--confirmed-only]` prints the report, and with `--repair`
repairs and validates every repairable session. It never discards.

### Limits of repair and discard

- The guards against a recording that another process is still writing
  are heuristics: the caller's `in_progress` list, the recent window,
  and the length and modification-time checks. The composition root must
  pass the outputs it is recording, and never offer a discard for them.
- A concurrent repair of the same recording by another process could
  have its `.orpartial` file removed as a leftover; its rename then
  fails and it cleans up. No original is touched either way.
- Between the reservation and the rename, a third party could replace
  the empty reserved file; the rename then replaces it. The rename is
  atomic on NTFS, ext4 and APFS and best effort on FAT and exFAT.
- The byte comparison may read the copy back from the operating
  system's cache, not the disk; `sync_all` runs before it. It proves the
  copy is identical, not that the disk kept it.
- Modification times are coarse on FAT (2 s); the length check and the
  recent window compensate.
- Large recordings are read in full by a validation; there is
  cancellation, but no progress reporting yet.
- A passing validation with `complete` false (a confirmed-only copy, or
  an older copy checked against a fresh scan) still allows a discard,
  which then removes the fragments the copy does not hold. That is the
  point of `ConfirmedOnly`, but a UI must say so before it offers the
  discard.
- The fingerprint checks compare lengths and modification times only: a
  file rewritten with the same length and the same modification time is
  not noticed.

## Options considered

### Option A: reuse `openrecord_muxing::scan_fragmented_mp4`

- Pros: exists and is tested.
- Cons: an adapter-to-adapter dependency, forbidden by ADR-0002; needs the
  whole file in memory; checks one track only and does not verify that
  sample data fills each `mdat`, so most flipped bytes go unnoticed.

### Option B: cross-check in the application layer or the composition root, as ADR-0013 suggested

- Pros: no new parser.
- Cons: the application layer may not parse files (it has no file I/O
  and a closed third-party allow-list), and the composition root would
  still need the muxing adapter's in-memory scanner.

### Option C: an own streaming walker in the recovery adapter (chosen)

- Pros: bounded memory, codec- and track-agnostic checks, much stronger
  damage detection, no new edge in the dependency graph.
- Cons: a second ISO BMFF reader to maintain; its strict rules are writer
  invariants that the writer must keep.

## Consequences

- A scan never modifies a file; the tests prove it with lengths,
  modification times, CRC-32 and full contents before and after.
- False alarms are possible if another writer breaks the invariants
  above; they are safe (nothing is deleted) but confusing. The recovery
  tests generate files with the real writer, so a divergence fails at
  merge time.
- Damage inside sample data, durations or sample flags is not detected
  (no checksum in fMP4). Per-fragment content checksums in a journal v2
  are a follow-up.
- Fragments written but not synced before a power cut can look whole and
  hold stale data; they are reported as not confirmed.
- A repair never writes to, renames or removes the recording or its
  journal; the tests prove it the same way. Only `discard` removes them,
  and only after a passing validation made by the same instance, so a
  restart always needs a new validation before anything is removed.
- A repaired copy is an exact prefix of the recording, so a recording
  without an `mfra` index stays without one, and a player seeks in the
  copy as it would in the recording.
- Follow-ups: desktop startup wiring with the outputs being recorded; a
  recovery report UI; a "dismiss" for unrecoverable or clean-journal
  sessions; salvage after a damaged middle fragment at keyframes;
  progress reporting for repair and validation; recursive scans; an
  advisory lock for live recordings.

## Verification

Step 1 (the scanner), on Windows 11 x86_64 with rustc 1.100.1, from the
`track/recovery` worktree:

- `cargo test -p openrecord-recovery`: 58 unit tests and 10 integration
  tests passed, none failed.
  - `bmff` (5): plain and `largesize` headers; cut, blank, zero-size,
    too small and overflowing headers told apart; child iteration up to
    the first bad child; bounded field reads.
  - `walk` (18): hand-built files with one video and two audio tracks
    (Opus-like and AAC-like defaults), legacy base offsets, an explicit
    base data offset, `tfhd`/`trex` defaults, a `largesize` `mdat`, an
    `mfra` index, malformed and out-of-sequence fragments, bad init
    segments, timeline jumps. Recordings from the real writer: boundaries
    equal the writer's checkpoints; a cut at every byte keeps exactly the
    complete fragments; a flipped byte in a fragment header rejects that
    fragment where the design says it must; a flipped sample-data byte is
    not detected; no flip (masks `0x01`, `0x80`, `0xFF`, every byte)
    panics or finds more than was written.
  - `classify` (21): one test per table row, the cross-check (durable,
    not durable, ahead of the file, disagreeing), damaged versus torn
    journal tails, the lost tail, timeline problems, recent changes and
    interrupted repairs.
  - `naming` (4), `scanner` (4), and the existing `journal` tests (6).
  - `tests/scan.rs` (10): real files written to disk by the real writer
    and journal writer, replaying the mux loop: finished and cancelled
    recordings; cuts inside `ftyp`, `moov`, `moof` headers, `traf`,
    `trun` samples, `mdat` headers and payloads, at every boundary, one
    byte before the end and every 37 bytes across the file, each with
    the journal a crash at that offset leaves; a cut recording without a
    journal; a blank tail; a flipped sample size; a broken header checksum, a damaged checkpoint, a
    version 2 header (the recording is not opened), a version 0 header,
    journals naming another file or `../`; empty, missing, foreign and
    unfragmented files; a recording in progress; the recent flag;
    repaired copies and leftovers; a recording locked by another handle
    without sharing (reported as unreadable, the rest of the directory
    scanned). Every scan compares the directory before and after:
    entries, lengths, modification times, CRC-32 and full contents.
- Mutation checks, reverted afterwards: making the journal reader set the
  journal's modification time made 9 of the 10 integration tests fail
  with "... was modified" (the tenth scans a missing directory);
  disabling the data layout check made 5 walker tests fail.
- `cargo test -p openrecord-application`: 60 passed.
- `cargo clippy -p openrecord-recovery --all-targets -- -D warnings` and
  `cargo clippy -p openrecord-application --all-targets -- -D warnings`:
  no warnings.
- `cargo fmt --all -- --check`: clean.
- `cargo run -p xtask -- check-architecture`: "architecture check
  passed: 20 workspace crates respect ADR-0002 and ADR-0004".
- `cargo check --workspace --all-targets`: no errors, no warnings.
- `cargo deny check`: "advisories ok, bans ok, licenses ok, sources ok",
  with 38 `duplicate` warnings, none caused by this change: `Cargo.lock`
  only gains two edges of `openrecord-recovery`, to `bytes` and
  `openrecord-muxing`, both already in the workspace.

Step 2 (repair, validation, discard, use case), same machine,
toolchain and worktree:

- `cargo test -p openrecord-recovery`: 63 unit tests, 16 repair tests
  and 10 scan tests passed, none failed.
  - Unit: the cleanup guard removes only files that still have the
    length it gave them; leftovers of other recordings and copies that
    hold data are kept; names already taken are skipped; validation
    differences are listed field by field; the system reports free
    space where the tests write.
  - `tests/repair.rs` (16), on files written to disk by the real writer
    and journal writer: a recording cut inside fragment 10 is copied to
    `clip.recovered.mp4`, which holds exactly the complete fragments and
    equals the recording's first bytes; every kind of damage (a cut
    inside an `mdat` payload, an `mdat` header or a `moof` header, a
    blank tail, a flipped sample size) is repaired to the last complete
    fragment; a whole recording not stopped cleanly is copied whole;
    `ConfirmedOnly` copies only what the journal confirms; clean,
    unrecoverable, newer-version, in-progress and foreign recordings are
    refused; a recording changed since its scan is not copied; without
    enough free space (a fake probe) nothing is created; a repair
    cancelled during the copy leaves nothing behind; the files of an
    interrupted repair are removed by the next one; a flipped sample
    byte and a cut copy fail their validation, and a file not named as a
    copy of the recording, or not in its folder, is refused
    (`NotAnOutput`); a discard is refused for another instance, a
    forged or failed validation, a changed recording, journal or copy,
    and a recent change; a discard removes the journal, then the
    recording, and keeps the copy; a whole recording can be kept as it
    is (only its journal is removed). Each call compares the directory
    before and after: entries, lengths, modification times, CRC-32 and
    full contents, allowing only the files expected.
- `cargo test -p openrecord-tests --test recovery_repair`: 1 passed.
  rav1e encodes 60 frames; the mux loop writes them to disk with every
  checkpoint synced and journaled (500 ms fragments); copies are cut
  inside the payload of fragment 3, inside the `moof` of fragment 4 and
  exactly after fragment 2, each with the journal such a crash leaves.
  `RecoveryService` reports them as recoverable (1.0 s and 1.5 s kept)
  and whole (1.0 s), repairs and validates each; the recordings and
  journals keep their length, modification time, CRC-32 and content.
  The ffprobe decode check printed "SKIPPED decode check: ffprobe is not
  installed (program not found)" on this machine; it is required on the
  Linux CI runner (`OPENRECORD_REQUIRE_FFPROBE=1`).
- `cargo test -p openrecord-application`: 67 passed, including 6 tests
  of `RecoveryService` with a port that logs its calls (a repair
  validates and never discards; a cancelled repair starts nothing; a
  failed validation and a validation of another recording allow no
  discard; the report reads as expected and names no folder).
- Mutation checks, reverted afterwards: setting the recording's
  modification time after a repair made 6 of the 9 repair tests of that
  time fail with "... was modified"; skipping the byte comparison made
  the damaged-copy test fail; ignoring the validation record made 5
  tests fail; ignoring the recording's fingerprint at discard made the
  changed-file test fail.
- A real crash: the `recording_pipeline` test that kills a recording
  process mid-way left `crash.mp4` (6108 bytes, 9 fragments, 45
  samples) and its journal in `target/tmp/crash_recovery`.
  `cargo run -p openrecord-recovery --example recover --
  target/tmp/crash_recovery --repair` reported it as complete but not
  stopped cleanly (11 s in 9 fragments), wrote `crash.recovered.mp4` and
  printed that it matches byte for byte. SHA-256 before and after:
  `crash.mp4` `6f345341…985078c7` and `crash.mp4.orjournal`
  `215a21dd…0ee7ea14`, unchanged; the copy has the recording's hash.
- `cargo clippy --workspace --all-targets -- -D warnings`: no warnings.
- `cargo fmt --all -- --check`: clean. `cargo run -p xtask --
  check-architecture`: passed, 20 crates.
- `cargo deny check` after adding `fs4`: "advisories ok, bans ok,
  licenses ok, sources ok", with the same 38 `duplicate` warnings;
  `Cargo.lock` gains the `fs4` package and one edge.

Review fixes, same machine, toolchain and worktree:

- Measured before the fix, with a temporary test not kept: a hand-built
  3.3 MB file (10 000 tracks, 2 000 fragments of 56 bytes) made a walk
  hold 320 MB of per-track totals; a recording scanned and repaired cut
  in fragment 7, then written up to fragment 12, validated its 6-fragment
  copy (`complete` false) and a discard removed the 12-fragment
  recording; a version 2 journal whose header drops `session` and
  `container` scanned as `Whole` (the new scan test failed with
  "left: Whole, right: NewerVersion { version: 2 }").
- `cargo test -p openrecord-recovery`: 68 unit tests, 18 repair tests
  and 11 scan tests passed, none failed. New: more than 64 tracks or
  `trex` is header damage; 2 000 fragments keep 2 boundaries, or exactly
  the ones asked for, equal to a full walk's; the boundary the scanner
  keeps classifies as a full walk does (six journal cases); an empty file
  with a journal of its own survives a repair's leftover removal; a
  recording or journal changed since the scan (grown, journal replaced by
  a version 2 header, journal appeared) is not validated, and that
  refusal withdraws an earlier passing validation so a discard is
  refused; version 2 and 3 journals whose headers add, drop or rename
  fields, or retype the header record, followed by a record of an
  unknown type, are `NewerVersion` and their recordings are not opened;
  only a first line whose checksum holds names another version, and no
  flipped byte of a version 1 header line (masks `0x01`, `0x80`, `0xFF`)
  reads as one.
- Mutation checks, reverted afterwards: not keeping the journal's
  durable boundary made the scanner-boundary test fail; disabling the
  journal guard of the leftover removal made its test fail; disabling the
  scan fingerprint check made both new validation tests fail.
- `cargo test -p openrecord-application`: 67 passed.
  `cargo test -p openrecord-tests --test recovery_repair`: 1 passed, the
  three copies matching byte for byte; the decode check again printed
  "SKIPPED decode check: ffprobe is not installed (program not found)".

Not verified: the generated, cut or repaired files in ffprobe or any
other reader (the decode check is required on the Linux CI runner only,
and no CI run of this track's commits has happened yet); Linux
and macOS, including the directory sync after a rename and `statvfs`;
the offset rules against the ISO text; FAT32, exFAT and ReFS, where the
rename and the modification-time checks are weaker; a real power loss
during a repair; files over 4 GiB (the `largesize` path is covered by a
hand-built header only); H.264, HEVC and audio tracks from the real
writer, which writes AV1 only today (those layouts come from hand-built
boxes).

## Compliance and license notes

Step 1 adds no runtime dependency. `openrecord-muxing` (workspace) and
`bytes` (MIT, already in the workspace) become dev-dependencies of
`openrecord-recovery`. Step 2 adds `fs4` 1.1.1 (MIT OR Apache-2.0,
rust-version 1.75) as a normal dependency of `openrecord-recovery`; its
own dependencies, `rustix` 1 and `windows-sys` 0.101, are already in
`Cargo.lock`.

## References

- ISO/IEC 14496-12 (ISO base media file format). **Not consulted**
  (paywalled). The field layouts come from the in-repo writer
  (`crates/muxing/src/fmp4.rs`, `boxes.rs`, `scan.rs`), and the offset
  rules from the W3C sources below, read during this track's research;
  they are unverified against the standard.
- W3C, ISO BMFF Byte Stream Format:
  <https://www.w3.org/TR/mse-byte-stream-format-isobmff/>.
- W3C bug 24345, base offsets of later `traf` boxes and runs without a
  data offset: <https://www.w3.org/Bugs/Public/show_bug.cgi?id=24345>.
- MP4 Registration Authority, registered boxes:
  <https://mp4ra.org/registered-types/boxes>.
- Rust standard library: `std::fs::rename`
  (<https://doc.rust-lang.org/std/fs/fn.rename.html>), `hard_link`
  (<https://doc.rust-lang.org/std/fs/fn.hard_link.html>), `DirEntry`
  (<https://doc.rust-lang.org/std/fs/struct.DirEntry.html>), `metadata`
  (<https://doc.rust-lang.org/std/fs/fn.metadata.html>).
- `CreateHardLinkW`:
  <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-createhardlinkw>.
- `fs4` 1.1.1: <https://docs.rs/fs4/latest/fs4/>.
