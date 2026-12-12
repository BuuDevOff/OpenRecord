# ADR-0025: Startup recovery scanner, repair to a separate file and validation

- **Status:** proposed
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

The application layer holds the port, the session model and, in step 2,
a `RecoveryService` use case and the report.

### Port

`RecoveryPort` becomes synchronous and blocking, like
`DestinationRepository` and `ResourceMonitor`:

```rust
pub trait RecoveryPort: Send + Sync {
    fn scan(&self, directory: &Path, in_progress: &[PathBuf])
        -> Result<RecoveryScan, RecoveryError>;
    // step 2: repair, validate, discard
}
```

It does file I/O proportional to the number of fragments, so it is
called from a background thread, never from the GPUI thread. The
previous async `scan` stub and `RecoveryEntry` are removed; nothing used
them. `RecoveryJournal` is unchanged.

The model, in `ports/recovery.rs`: `FileFingerprint`, `Fingerprints`,
`TrackKind`, `TrackContent`, `Content`, `JournalFinding`,
`SessionStatus`, `UnrecoverableReason`, `StopReason`, `Defect`,
`LostTail`, `LostBasis`, `RecoveryProblem` (whose `Display` is a plain
English sentence), `SessionScan`, `RecoveryScan` and `RecoveryError`.
Errors and problems name files by their file name only, never by their
full path. `JournalFinding::NotRead` marks the journal of a recording in
progress, which is not read.

The adapter is `openrecord_recovery::FileRecovery`, built from a
`RecoveryConfig` (recent window 15 s, zero disables it; journal cap
64 MiB; walker caps of 16 MiB for `ftyp`/`moov`, `moof` and `mfra`).

### The walker

The walker reads box headers and seeks over `mdat` payloads. It reads
into memory only `ftyp` and `moov` (16 MiB cap each), each `moof` body
(16 MiB cap) and an `mfra` (16 MiB cap). The file length is taken once,
when the file is opened, so a file that is still growing is walked as a
consistent prefix. All arithmetic is checked `u64`; the walker never
panics and never reads or decodes sample data.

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

Init segment checks (codec- and track-count-agnostic): `ftyp` is at
least 16 bytes; per `trak`, `tkhd` version 0 or 1, `mdhd` version 0 or 1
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
  and the media is not even opened. This only works while a newer
  header still parses as today's header record; a future format must
  keep the header record readable by version 1 readers.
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

### Repair, validation and discard (step 2)

- **Repair** writes a byte-identical prefix of the original: `ftyp` and
  `moov` verbatim, then the complete validated fragments up to the
  chosen boundary (`AllComplete`, the default, or `ConfirmedOnly`). No
  `mfra` is written and nothing in `moov` is patched, so the output stays
  valid for any codec and track count. The output is
  `<stem>.recovered.<ext>`, then `-2` up to `-99`. The name is reserved
  with `create_new`; the data goes to `<output>.orpartial` (also
  `create_new`) through a bounded buffer, is synced, walked again, and
  renamed over the empty placeholder; on Unix the directory is synced.
  Every error or cancellation removes the temporary file and the
  placeholder. Hard links were rejected: `CreateHardLinkW` works only on
  NTFS.
- **Free space** is checked first with `fs4` 1.1.1 `available_space`
  (bytes available to the caller): at least the prefix plus a margin
  (256 MiB by default). A failed query refuses the repair.
- **Validation** walks the output to a clean end, checks that its length
  is a boundary of the original with the same fragments, per-track
  samples and durations, and compares it byte for byte with the
  original's prefix. In-place validation (keep a whole file as it is) is
  allowed only for `Whole` sessions.
- **Discard** needs a passing validation made by the same adapter
  instance in this process, with unchanged lengths and modification
  times of the media, the journal and the output, and no recent change.
  It deletes the journal first, then the media (only the journal for an
  in-place validation), and keeps the output. Journal first: a crash in
  between leaves a damaged file with its validated output, which the next
  scan can handle again; the other order would leave a journal that can
  never be discarded. The use case never discards on its own.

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
- Follow-ups: desktop startup wiring with the outputs being recorded; a
  recovery report UI; a "dismiss" for unrecoverable or clean-journal
  sessions; salvage after a damaged middle fragment at keyframes;
  progress reporting; recursive scans; an advisory lock for live
  recordings.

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

Not verified: the generated or cut files in ffprobe or any other reader;
Linux and macOS; the offset rules against the ISO text; FAT32, exFAT and
ReFS; a real power loss; files over 4 GiB (the `largesize` path is
covered by a hand-built header only); H.264, HEVC and audio tracks from
the real writer, which writes AV1 only today (those layouts come from
hand-built boxes).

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
