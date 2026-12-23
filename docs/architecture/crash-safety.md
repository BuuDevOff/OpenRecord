# Crash safety of recordings

What Open Record guarantees about a recording when writing it fails or
the process or machine stops, what it cannot guarantee, and which tests
show each point. It is the reference for the fault-injection item of
`TASK.md` section 8.

Decisions behind it:
[ADR-0010](../adr/0010-fragmented-mp4-muxer.md) (fragmented MP4),
[ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md)
(checkpoints, syncs and the recovery journal),
[ADR-0025](../adr/0025-startup-recovery-scanner-and-repair.md) (scan and
repair),
[ADR-0051](../adr/0051-one-copy-packets-and-asynchronous-durability.md)
(syncs on the durability thread),
[ADR-0070](../adr/0070-classic-mp4-and-mov-writers.md) (classic MP4 and
MOV, never written directly by a recording),
[ADR-0264](../adr/0264-classic-mp4-and-mov-recordings-finished-in-place.md)
(classic MP4 and MOV recordings, finished in place at the stop),
[ADR-0073](../adr/0073-salvage-progress-and-fragment-checksums.md)
(salvage, fragment checksums, Matroska recovery).

## How a recording is written

A recording is a fragmented MP4, Matroska or WebM file written by the
mux loop (`services::mux_loop::run_mux_loop`), with a journal next to it
(`clip.mp4.orjournal`). The desktop app records with
`SyncPolicy::EveryCheckpoint`: each time the container holds one more
complete unit (the init segment, a fragment, a cluster, the finished
file), the file is synced, then a checkpoint record is appended to the
journal and synced. With the file of a recording
(`create_recording_file`), the syncs and records run on a separate
durability thread, which may coalesce checkpoints reached while a sync is
in flight. A clean stop writes a final record.

At startup `FileRecovery` scans the recordings folder without writing to
it, and can copy the complete fragments of a damaged recording to a new
file (`<stem>.recovered.<ext>`), then validate the copy. The recording and
its journal are only read.

## The fault tests

`crates/recovery/tests/faults.rs` drives the real mux loop, the real
fragmented MP4 and Matroska writers and the real journal into a real
recording file, through a sink that fails as a disk does. The faults use
the raw OS error codes of the platform, so the mux loop returns the error
the system would:

| Fault | Windows | Unix | Kind |
|---|---|---|---|
| Disk full | `ERROR_DISK_FULL` (112) | `ENOSPC` (28) | `StorageFull` |
| Permission lost | `ERROR_ACCESS_DENIED` (5) | `EACCES` (13) | `PermissionDenied` |
| Drive unplugged | `ERROR_DEVICE_NOT_CONNECTED` (1167) | `EIO` (5) | none |

Once the sink has failed it keeps failing, as a full disk or a missing
drive does. Every case runs with syncs on the mux thread (deterministic:
each checkpoint is synced and journaled before the next write) and on the
durability thread, as the app does. Each one then scans the folder,
checks that the scan changed nothing, repairs, checks that the repair
only added its copy, and validates the copy.

| Test | What it shows |
|---|---|
| `a_full_disk_mid_fragment_keeps_every_fragment_before_it` | The disk fills halfway through fragment 12; the half that fit is written. The loop fails with the disk-full error. Fragments 1 to 11 are recovered, and the copy is byte for byte the start of the same recording made without a fault. |
| `a_permission_lost_on_write_keeps_every_fragment_before_it` | Writing is refused at the first byte of fragment 9. Fragments 1 to 8 are recovered. |
| `an_unplugged_drive_keeps_every_fragment_written_before` | The drive disappears inside the `moof` of fragment 16. Fragments 1 to 15 are recovered. |
| `a_permission_lost_on_sync_keeps_the_file_and_journals_only_what_was_synced` | Sync 10 is refused. The journal holds exactly the 9 checkpoints synced before; the file still holds fragment 9, which is recovered but reported as not confirmed. On the durability thread, the first sync covering fragment 9 fails and the journal holds one record per successful sync. |
| `a_power_cut_keeps_what_was_synced` | The drive stops halfway through fragment 20. The power cut is then simulated from what the sink knows was synced: the file cut back to that length, or its unsynced end zeroed, and the journal record being written torn. Everything up to the last fragment boundary before the synced length is recovered; the journal confirms no more than was synced. When the durability thread had synced nothing yet, nothing is recovered and nothing is claimed. |
| `a_failed_last_sync_of_a_fragmented_mp4_keeps_the_whole_recording` | The sync made once everything is written fails: no final record. The whole file is recovered and reported as whole, not cleanly stopped. |
| `a_failed_matroska_finalization_keeps_every_cluster` | The rewrite of the `SeekHead`, `Duration` and segment size at the start of a Matroska file fails at the end of the recording. Every cluster is recovered; the copy is the recording made without a fault but for its `Duration` (see below). |
| `three_hundred_damaged_journals_never_hide_a_whole_recording` | 300 journals damaged deterministically (bit flips, overwritten, inserted, removed or zeroed bytes, cuts, records repeated, swapped or lost, garbage) next to a whole recording. The scan never panics and never writes, and always finds the whole file; some copies are made and validated. |
| `a_killed_recording_process_keeps_its_journaled_fragments` | The test binary runs itself again as a child that records in real time, and kills it once 8 fragments are journaled. The file is exactly the start of the same recording made in one go, every fragment it holds is recovered, and the journal's confirmations match the scan's. |

`crates/recovery/tests/killed_multitrack.rs` does the same with sound,
through the multitrack mux loop (`run_multitrack_mux_loop`) and the
multitrack fragmented MP4 and Matroska writers: the child records the
video and four AAC tracks of different layouts (mono, stereo, 5.1 and
7.1, the 7.1 track starting about 256 ms after the others), each from its
own packet stream, in real time, and is killed once the journal confirms
8 fragments or clusters.

| Test | What it shows |
|---|---|
| `a_killed_fragmented_mp4_recording_keeps_every_audio_track_in_sync` | The scan lists the video and every audio track, none empty, each ending within 300 ms of the video, and its confirmed part is the journal's last durable checkpoint. A copy of the confirmed part and a copy of every complete fragment both validate. Read back by a reader of the test's own, each copy holds every track in order, each audio track with its channel count and `AudioSpecificConfig`, and exactly the first packets each track was given (the late one from its first), byte for byte, at the time they were stamped with relative to the first picture, to the tick. The whole copy is the start of the file, byte for byte. |
| `a_killed_matroska_recording_keeps_every_audio_track_in_sync` | The same for Matroska, read back with the muxing crate's `scan_matroska`: channels and `CodecPrivate` per track, block payloads byte for byte, and block times minus the `CodecDelay` within half a millisecond (Matroska stores milliseconds). |

Torn records, damaged records and journals cut at every offset, power-cut
journal states, and recordings cut at every byte are covered by the
older tests in `crates/recovery/tests` (`scan.rs`, `repair.rs`,
`salvage.rs`, `checksums.rs`, `matroska.rs`) and
`crates/recovery/src/classify/tests.rs`.

## What is guaranteed

Within what the tests above exercise:

- **The journal never claims more than was synced.** Every case checks
  that the last durable checkpoint is at or below the length the file
  had when its last successful sync started.
- **A failure stops the recording with the OS error.** The mux loop
  returns `MuxError::Io` with the error the system gave (its raw code and
  kind), whether the write, a sync on either thread, or the
  finalization failed.
- **Every complete fragment the file holds is kept.** After a disk-full,
  permission or device error on a write or a sync, a failed
  finalization, or a killed process, the repaired copy holds every
  complete fragment of the file, and is byte for byte the start of the
  recording the same packets give without a fault (fragmented MP4).
- **After a power cut, what was synced is kept**, provided the drive
  honoured the sync (see below).
- **Recovery only reads.** A scan changes nothing in the folder: no file
  added or removed, every file with the same length, time and content. A
  repair only adds its copy. A damaged journal never makes the scan fail
  or panic, and never hides fragments the file holds: the file speaks
  for itself.

## What cannot be guaranteed

- **No real power cut was tested.** The power-cut test simulates the loss
  from what the sink knows was synced. Whether data is on stable storage
  after a sync returns depends on the drive and its driver: a drive with
  a volatile write cache that ignores flush requests can lose synced
  data. Open Record cannot detect that.
- **The durability thread can lag behind.** Syncs run beside the writes;
  a power cut loses everything written since the last sync that
  completed, possibly the whole recording when it came early. A process
  crash or kill loses nothing the OS already took.
- **Real disks, file systems and devices were not tested.** The faults
  are injected errors with the platform's codes, on the file system the
  tests ran on. Real failures can differ: a write that succeeds and a
  later sync or close that fails (delayed write errors), a sync that
  reports success after the system dropped the failed pages, removable
  drives, FAT32 and exFAT, network shares, and file systems without
  journaling were not tested. After the first failure the recording
  stops, and nothing written after it is relied on.
- **Names on Windows.** On Unix the folder is synced after a recording or
  journal is created; Windows offers no directory sync through the
  standard library, and the name relies on the NTFS metadata journal.
  Not tested.
- **Classic MP4 and MOV are never written directly** (`Recording::start`
  refuses them, ADR-0070): a file stopped before its `moov` cannot be
  recovered, and a scan says so. A recording set to **Classic MP4** or
  **MOV** in Settings > Recording is written as a fragmented MP4, under a
  journal, and finished in place at its clean stop (ADR-0264). Cut short
  before that, it is recovered as the fragmented MP4 it still is
  (`crates/recovery/tests/finished_in_place.rs`).
- **Damage inside sample data is not always detected.** The scan checks
  structure without decoding. A fragmented MP4 fragment whose journal
  record carries its CRC-32 (journal version 2) is checked whole; one
  without (version 1 journals, a torn or damaged record, no journal, a
  recording that could not be read back) is not, and a flipped byte in
  its `mdat` goes unnoticed. Matroska journals carry no checksums: damage
  inside a block's payload is never detected.
- **A journal is not authenticated.** Its CRC-32 catches accidental
  damage, not a journal rewritten on purpose with valid checksums; the
  fuzz test covers random damage only.
- **The repaired Matroska `Duration` is rebuilt** from block times in
  milliseconds, where the writer used nanoseconds: it can differ from the
  original by less than a millisecond.
- **Not covered by these tests:** disk faults and power cuts in the
  multitrack mux loop (`services::multitrack_mux`, which shares the same
  durability code; only a killed process is tested with sound), audio
  that decodes (the audio packets are synthetic bytes), the app's
  reaction to a failure (what the user is told, the disk-space
  monitor and emergency reserve of ADR-0084), and the capture and encoder
  threads of a real recording when the process is killed.
