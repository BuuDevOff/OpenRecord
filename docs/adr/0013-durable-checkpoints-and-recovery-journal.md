# ADR-0013: Durable checkpoints and the recovery journal

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.2b. Builds on
  [ADR-0010](0010-fragmented-mp4-muxer.md) and
  [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0025 (where the journal cross-check lives);
  ADR-0051 (syncs and journal records run on a thread of their own);
  ADR-0073 (journal format version 2).

## Context

ADR-0012 bounds what a process crash loses: complete fragments reach the
OS as they are written, and `scan_fragmented_mp4` finds them in a cut
file. A power cut is different. The OS may not have written those bytes
to the disk yet, and after one the structural scan cannot vouch for the
tail of the file. A `moof` whose `mdat` payload never reached the disk
can still look whole. Recovery needs a record of how much of the file
is known to be on stable storage. That record must never claim more
than that.

The muxing port could not provide it: its sink was a plain `Write`, and
nothing said where the complete units ended.

## Decision

### Ports

- **Durable sinks.** `MuxSink` is now `Box<dyn SyncWrite>`. `SyncWrite`
  is `Write + Send` plus `sync_data`. For files that is
  `File::sync_data`, which std 1.100.1 implements with `fdatasync` on
  Linux, `fcntl(F_FULLFSYNC)` on macOS and `FlushFileBuffers` on
  Windows. Memory sinks do nothing.
- **Checkpoints.** `ContainerWriter::checkpoint()` returns the last point
  where everything written forms complete units: the init segment, then
  each fragment, then the finished file. It carries the bytes, fragments,
  samples and duration up to that point. It also carries
  `keyframe_aligned`, which says whether what follows starts on a
  keyframe. A fragment cut by the maximum fragment duration starts
  mid-GOP, so not every checkpoint is a place where a new file could
  start. `ContainerWriter::sync()` syncs the sink, and still works after
  `finish`.
- **Journal.** `RecoveryJournal` (application port) records
  `checkpoint(checkpoint, durable)` and `finalize(summary, durable)`.

### Policy, on the mux thread

`RecordingPlan::sync_policy` is one of `Never`, `EveryCheckpoint` or
`AtMostEvery(interval)`; the end of a recording is always synced unless
the policy is `Never`. For every new checkpoint the mux loop:

1. syncs the container if the policy says so;
2. appends the checkpoint to the journal, `durable` only if step 1 ran;
3. syncs the journal record when it is durable.

A clean stop finishes the container, syncs what is left, and appends a
`finalized` record. A cancelled recording is checkpointed but not
finalized. This order is the whole guarantee: **a durable record never
claims more than the recording holds on stable storage.** The mux report
counts checkpoints, syncs and journal records with their total and
longest time.

### Journal file (`openrecord-recovery`)

- The journal sits next to the recording: `clip.mp4` is journaled in
  `clip.mp4.orjournal`. Both files are created with `create_new`, so an
  existing file is never replaced. On Unix the parent directory is synced
  so that the names are durable too. The standard library offers no
  directory sync on Windows, where NTFS journals names with its own
  metadata.
- Each record is one line: compact JSON, a space, the CRC-32 (IEEE) of
  the JSON in 8 hex digits, and a newline. The records are a header
  (version, session, file name, container), then checkpoints, then at
  most one `finalized` record. The header is synced before the recording
  starts. The CRC-32 is a 10-line implementation, so no dependency is
  added for it.
- `read_journal` keeps the longest run of valid records from the start. A
  record is valid when its line is complete, its checksum matches, it
  parses, and it is in order. Whatever follows is reported as trailing
  bytes: a record torn by a crash, zeros from a file extended but not
  written, or damage. The reader reports the last checkpoint, the last
  durable checkpoint and the final record.

Checking a journal against the scanned recording, repairing to a separate
file and reporting to the user are the startup recovery item of
`TASK.md` section 8. The recovery adapter does not depend on the muxing
adapter (ADR-0002), so that check will live in the application layer or
the composition root.

## Options considered

### Option A: rely on the structural scan alone

- Pros: no journal.
- Cons: cannot tell durable bytes from bytes the disk never received.
  After a power cut a fragment can look whole and hold garbage.

### Option B: sync in the muxer adapter, without a journal

- Pros: smaller change.
- Cons: still no record of what is durable; the policy would be hidden
  in an adapter; nothing to tell a finished recording from an interrupted
  one at startup.

### Option C: a binary journal, or a database

- Pros: compact.
- Cons: harder to inspect by hand; a database adds a dependency and its
  own recovery rules. JSON lines with a checksum are readable, append
  only, and detect a torn tail with a few lines of code.

### Option D: checkpoints, a sync policy and a checksummed journal (chosen)

- Pros: a precise, checkable guarantee; the policy stays in the
  application layer; the journal tells finished recordings from
  interrupted ones.
- Cons: a port change for every container writer; a second file per
  recording; sync latency on the mux thread.

## Consequences

- **What is guaranteed.** With `EveryCheckpoint`, after a power cut the
  recording holds at least the last durable checkpoint of its journal,
  and that prefix is made of whole fragments. Bytes past it may be
  missing or unreliable. This is verified against a model of power
  loss, not against real power cuts. It also assumes that the disk
  honours the flush request: `F_FULLFSYNC` on macOS asks the drive to
  empty its cache, while a drive that acknowledges a flush it has not
  done defeats any software policy.
- **Cost.** Measured on Windows 11, NTFS on an NVMe SSD (CT2000T700),
  release, 3 live runs of 5 s at 30 fps with 2 s fragments: a sync took
  1.8 to 2.4 ms on average and at most 4.7 ms. A journal record took
  1.3 to 2.0 ms on average and at most 4.9 ms. That is one sync and one
  record per checkpoint, 4 to 5 per recording, with 0 frames dropped at
  the source. Other disks, file systems and operating systems are not
  measured; a hard disk would be much slower. The mux thread absorbs the
  delay behind its packet queue, and backpressure ends at the capture
  queue (ADR-0007).
- **Port change.** Every `ContainerWriter` must report checkpoints and
  sync. `Recording::start` takes a `RecordingOutput` (sink and optional
  journal) instead of a bare sink.
- **Not covered.** Disk-full handling and an emergency reserve; the
  startup recovery scanner, repair and report; fault injection beyond the
  model (unplugged disk, permission loss); a journal for audio or several
  tracks. These are later items of `TASK.md` section 8.

## Verification

- `openrecord-muxing`: the writer's checkpoints advance at the init
  segment and at each fragment. A 100 ms cut mid-GOP is flagged unaligned;
  a keyframe boundary and the finished file are aligned.
- `openrecord-application`: the mux loop syncs before journaling under
  `EveryCheckpoint`. Under `Never` it marks nothing durable. Under
  `AtMostEvery` it skips syncs between checkpoints but syncs the end. A
  cancelled recording is checkpointed but not finalized.
- `openrecord-recovery`: the CRC-32 check value (`CBF43926`) holds. A
  journal reads back what was written. Cut at every byte, it keeps
  exactly its complete records. One flipped bit in any byte of a record
  ends the valid records before that record. A zero-filled tail is
  reported as trailing bytes. A record after the final one is ignored. An
  existing journal is never replaced.
- `tests/tests/av1_fmp4.rs`,
  `a_modelled_power_loss_never_leaves_the_journal_ahead_of_the_file`
  (rav1e, 60 frames, 500 ms fragments, `EveryCheckpoint`):
  - The recording and the journal are written to a model that logs every
    write and every sync.
  - At each of the 88 points between operations, each file may survive
    as its synced prefix, everything written, a torn middle, everything
    but one byte, or everything with the unsynced part zeroed. The two
    files are combined independently, 772 cases in all.
  - In every case, the last durable checkpoint is at most the durable
    length of the recording. The recording's prefix up to the checkpoint
    scans as exactly its journaled fragments, samples and duration, and
    the whole surviving file scans at least that far.
  - Recoverable sample counts across the cases: 0, 15, 30, 45 and 60.
  - Negative control: journaling before syncing fails the test ("journal
    claims 663 bytes, 0 durable").
- `tests/tests/recording_pipeline.rs`,
  `a_recording_killed_mid_way_keeps_its_journaled_fragments`:
  - The test binary runs itself as a child process. The child records a
    synthetic source with every fragment synced and journaled, then
    calls `std::process::abort()` once 45 samples are journaled as
    durable.
  - On Windows (debug) the child exited with `0xC0000409`. Its journal
    held no final record and a durable checkpoint of 45 samples in 6,012
    bytes. The file scanned as 6,012 readable bytes in 8 whole fragments.
  - The readable prefix is copied to a separate file, leaving the
    original untouched, and decoded with ffprobe where it is installed
    (required on the Linux CI runner).
- Live, `tests/tests/wgc_recording_live.rs` (Windows, release):
  - The recording is created with `create_durable_file`, journaled, and
    synced at every fragment.
  - The final journal record is durable, equals the muxer's summary, and
    is followed by no trailing byte.
  - The costs are those given above.

## Compliance and license notes

`openrecord-recovery` now uses `serde` and `serde_json`, already in the
workspace and audited by `cargo deny`. No new dependency enters the
workspace.

## References

- ISO/IEC 14496-12 (ISO base media file format).
- ISO/IEC 3309 and ITU-T V.42 (CRC-32), as used by zlib and PNG.
- Rust 1.100.1 standard library, `library/std/src/sys/fs/unix.rs` and
  `windows.rs` (`datasync`).
