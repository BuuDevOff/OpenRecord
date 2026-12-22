# ADR-0051: One-copy packets, reused fragment buffers and asynchronous durability

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5e, 8.2c, 9.6b and 13.2b (follow-ups of
  7.5c, 8.2b, 9.6a and 13.2a); ADR-0010 (fragmented MP4), ADR-0013
  (checkpoints, sync policy and recovery journal; amended here),
  ADR-0018 (NVENC, H.264 and HEVC in fMP4), ADR-0023 (RTMP fan-out),
  ADR-0050 (encode hot path).
- **Supersedes / superseded by:** none

## Context

The owner asked for the most optimized encoder and media output
possible. ADR-0050 removed the per-frame allocations of the NVENC
readout. Behind it, every H.264 or HEVC packet still went through:

1. **The readout copy** (NVENC's locked bitstream into an arena), in
   Annex B (start codes).
2. **A second copy in the muxer.** `annexb.rs` rewrote each access unit
   into a new `Vec` of 4-byte length-prefixed NAL units (LP4), as MP4
   stores them: one allocation as large as the packet.
3. **A scan and conversion per RTMP destination.** Each RTMP
   connection scanned the Annex B payload for start codes again while
   converting it into its own LP4 message body.
4. **Fragment buffers built anew.** The fMP4 writers took their pending
   samples with `mem::take`, built new vectors of durations and
   offsets and a new `moof`, and wrote the `moof`, the `mdat` header and
   every sample in separate `write` calls.
5. **Durability on the mux thread.** With `SyncPolicy::EveryCheckpoint`
   (the recording default), the mux thread called `sync_data` on the
   file and then wrote and synced the journal record before taking the
   next packet.

The bench extended for this work (`tests/tests/encode_hot_path_bench.rs`:
`b_mux_throughput`, `f_fragment_cadence` and `g_sync_while_writing`,
commit `f44d3ac`; raw figures in `docs/benchmarks.md`, "Mux and write
path") measured before any change, in release on the machine of
ADR-0050, with 1200 real NVENC packets (about 41 Mb/s) per case:

- **Writer.** 3.13 heap allocations per packet, one of them as large as
  the packet (86 KB per packet allocated on average), and 1.02 `write`
  calls per packet.
- **Throughput.** At 1080p: 904 to 1093 MB/s into memory, 789 to
  968 MB/s into a file, 573 to 664 MB/s into a file synced after each
  fragment. At 2160p HEVC: 605 to 688, 451 to 554 and 140 to 150 MB/s.
- **The mux loop** (file and journal synced at every checkpoint, as a
  recording does): 353 to 549 MB/s at 1080p and 131 to 143 MB/s at
  2160p; the longest time the mux thread spent on one packet was 12.6
  to 85.1 ms at 1080p and 85.7 to 102.8 ms at 2160p, the length of a
  sync (4.1 to 11.5 ms mean at 1080p, 52.9 to 55.9 ms at 2160p) plus the
  journal record (1.0 to 3.1 ms mean).
- **Capture to durable** (`f_fragment_cadence`, 10 s at 60 fps, the
  fragment synced and journaled): see section 7.

## Decision

### 1. Packets say how they are framed

`EncodedPacket` gains `framing: PacketFraming` with `Raw` (audio and
anything not split into units), `AnnexB`, `LengthPrefixed4` and `Obu`
(AV1). Producers state what they deliver; consumers accept every framing
their codec allows. Annex B input stays accepted everywhere, so other
encoders and the committed fixtures keep working.

### 2. NVENC writes LP4 in its single copy

The readout converts Annex B to LP4 while copying out of the locked
bitstream (`bitstream::annex_b_to_length_prefixed`): one pass that finds
each start code (the scan looks at every third byte while it is above 1,
as FFmpeg's does), writes a 4-byte big-endian length and the unit, drops
trailing zero bytes, and puts the output back as it was on a malformed
unit. LP4 can be longer than Annex B by at most one byte per 3-byte start
code; the arena reserves `len + len / 4 + 4`. The two 4 MiB arenas of
ADR-0050 become a pool of up to 16 (64 MiB): the current arena is used
while it has room, then the others are tried in turn, each usable again
once all its packets are dropped (`BytesMut::try_reclaim`); a new arena
is added when none is, and past 16 the next one in turn is replaced (its
packets keep their memory until dropped). The avcC and hvcC records
already declare 4-byte lengths (`lengthSizeMinusOne = 3`).

### 3. The muxer stores LP4 samples as they arrive

For LP4 input, `annexb.rs` walks the length prefixes in place: it checks
each length, checks the in-band parameter sets against the record byte
for byte (as before), and finds the units left out of the sample
(parameter sets, which live in the sample entry, access unit delimiters
and filler data). When those all come before or after the units kept,
as encoders write them (a keyframe starts with its parameter sets), the
sample is a `Bytes::slice` of the packet: no copy, no allocation. A unit
left out from the middle still makes a copy, as does Annex B input,
which is converted as before. The bytes written are the same for both
framings (see "Consequences").

### 4. RTMP frames per packet

The RTMP connection reads each packet's framing. An LP4 payload is
checked by its lengths, and the ranges of it left once its access unit
delimiters are dropped (one range when they are all at its ends) go
from the packet's own buffer into the RTMP chunks, after the FLV tag
header: the chunk writer takes a message as several parts
(`ChunkWriter::write_parts`). AAC frames go the same way. So a
destination makes one copy of an LP4 or AAC payload, into its chunk
buffer, with no start-code scan and no conversion. Annex B payloads are
still converted into the message body first, and AV1 payloads copied
there without their temporal delimiters. The FLV body is the same for
both framings (`length_prefixed_frames_go_out_as_annex_b_frames_do`, the
`nal` and `connection` unit tests), and a message in parts gives the
same chunks as the whole message (`parts_give_the_chunks_of_their_concatenation`).

### 5. Fragment buffers are reused and written in few calls

Both fMP4 writers keep their pending samples, durations, offsets, runs
and the buffer the `moof` is built in, and `clear()` them after each
fragment. The `moof` and the `mdat` header are built into that buffer;
samples smaller than 4 KiB are appended to it, and each larger sample is
written from its own `Bytes` after what is buffered so far. So a 1080p
fragment of 120 video samples takes about as many `write` calls as it
has large samples, and an audio fragment's small frames go out in one
call with the headers. Samples under 4 KiB are copied once more into
that buffer: a deliberate trade of a small copy for a system call.

### 6. Durability runs on its own thread

When the sink offers a second handle to sync through
(`SyncWrite::sync_handle`, forwarded by `ContainerWriter::sync_handle`),
the mux loop starts a durability thread (`openrecord-durability`) that
owns that handle and the journal:

- At each checkpoint, the mux thread takes the checkpoint, decides
  whether it must be synced (the policy, unchanged), and hands it over.
  It does not wait for the sync or the record.
- The thread syncs, then journals **that** checkpoint, taken before the
  sync started: a record never claims bytes written during the sync.
- One sync is in flight at most. A checkpoint reached meanwhile waits in
  a one-slot mailbox; a newer one replaces it (`checkpoints_coalesced`)
  and keeps its sync request. The journal then skips the replaced
  checkpoint; ADR-0013's recovery uses the newest durable record, so
  nothing is lost that a record could have claimed.
- `finish` hands over the last checkpoint and the summary and waits for
  the thread: the final record is written after the last sync, as
  before, and `finish` returns only then.
- A failed sync or record stops the thread; the mux loop fails with that
  error (`MuxLoopExit::Failed(MuxError::Io)`) at its next packet or at
  the finish. In builds that unwind (debug, tests), a panic on that
  thread is reported the same way; release builds abort on a panic
  (`panic = "abort"`), as on any other thread.
- Without a second handle, or with `SyncPolicy::Never`, syncs and
  records stay on the mux thread, exactly as before.

`create_recording_file` (recovery crate) creates the file as
`create_durable_file` does and opens it a second time **by path** for
syncs. The desktop records into it.

Why a handle opened again, not `File::try_clone`: on Windows,
`g_sync_while_writing` measured writes made through one handle while
another handle synced the file. Through a duplicate (`try_clone`, which
is `DuplicateHandle`), writes that started during a sync waited for it
(over five runs, a mean of 3.5 to 25.2 ms for those writes against 0.05
to 0.13 ms for the others); through a handle opened again they mostly
did not (a mean of 0.05 to 0.72 ms; the longest such write, 13.4 ms,
came in a run where writes outside any sync reached 3.7 ms).
Microsoft's documentation of `FlushFileBuffers` says it "writes all the
buffered information for a specified file to the device", and requires
a handle with `GENERIC_WRITE`; it acts on the file, so a flush through
any write handle covers what every handle wrote before it started. The
measurement shows how long writes wait; it cannot show durability,
which only a power cut could. On Linux, `fdatasync` also acts on the
file, not the descriptor. The durability thread was run on Windows
only.

### 7. A shorter default fragment: proposed, not changed

A fragment is written when the next keyframe arrives or when it reaches
`Muxer::DEFAULT_MAX_FRAGMENT` (2 s), whichever comes first; it is
recoverable once it is synced and journaled. So the fragment duration
bounds what a power cut loses. `f_fragment_cadence` measured, after the
changes (`bench-after.exe` built from `916402c`, two interleaved rounds;
10 s at 60 fps, every fragment synced and journaled on the durability
thread, no checkpoint coalesced):

| Fragments | 1080p60 H.264 LL 12 Mb/s: capture to durable, mean / p99 | Syncs in 10 s, mean sync | 2160p60 HEVC LL 40 Mb/s: capture to durable, mean / p99 | Syncs in 10 s, mean sync |
|-----------|-----------------------------------------------|--------------------------|----------------------------------------------|--------------------------|
| 2 s (default) | 1005 to 1025 / 1984 to 2003 ms | 6, 6.7 to 12.1 ms | 1132 to 1219 / 2148 to 2218 ms | 8, 4.3 to 7.1 ms |
| 1 s | 519 / 1010 to 1013 ms | 11 to 12, 5.2 to 7.8 ms | 684 to 711 / 1202 to 1236 ms | 12 to 15, 3.2 to 3.3 ms |
| 500 ms | 267 to 268 / 510 to 511 ms | 22, 4.0 to 4.4 ms | 300 to 396 / 558 to 731 ms | 22, 2.6 to 2.7 ms |

The 2160p case is encoder-bound on this machine (125 to 259 frames over
their budget per run), so its figures include encoder backlog. Before
the changes (three runs), the same table read 1018 to 1044 / 1994 to
2020 ms, 516 to 531 / 1008 to 1022 ms and 251 to 276 / 505 to 519 ms at
1080p: the fragment duration, not the sync, sets the window.

Costs of shorter fragments: twice the syncs and journal records per
halving (each record is written and synced too); a `moof`, its track
fragment and an `mdat` header per fragment, about 100 bytes from the
box layout (not measured; the per-sample entries do not depend on the
fragment count); and more fragments that start between keyframes when
the GOP is longer than the fragment, which the writer already produces
at its maximum duration (ADR-0012) and marks in its checkpoints
(`keyframe_aligned`, ADR-0013); with the bench's keyframe every 120
frames (2 s), every other 1 s fragment starts between keyframes. When
syncs are slow (50 to 100 ms were measured in `b_mux_throughput` at
2160p, with much data waiting to be written), shorter fragments make
the durability thread busier; checkpoints that arrive while it syncs
are coalesced, and the mux thread does not wait for them.

This ADR proposes 1 s as the default fragment duration for recordings:
it halves the window of the 2 s default, for one file sync and one
journal record per second instead of one every two seconds. 500 ms
halves it again for twice the syncs. The default is
**not** changed here; the owner decides.

## Options considered

- **Keep converting in the muxer.** Rejected: a payload-sized
  allocation and copy per packet in the muxer, and a start-code scan
  and conversion per RTMP destination.
- **Ask NVENC for LP4.** Not looked into: the conversion is done in the
  copy out of the locked bitstream, which happens anyway.
- **Vectored writes (`write_vectored`) for fragments.** Not tried:
  appending small samples to the header buffer needs nothing from the
  platform's file API, and large samples are one call each either way.
- **Sync on the mux thread, less often** (`AtMostEvery`). Already
  available; it bounds how often the mux thread waits, not how long.
- **Sync through `try_clone`.** Rejected on the measurement above.
- **Queue every checkpoint for the thread.** Rejected: with syncs slower
  than fragments, the queue grows and records fall further behind; the
  newest checkpoint is the only one recovery needs.
- **Overlapped (asynchronous) I/O for writes.** Not tried: a larger
  change, Windows only, and the longest stalls measured on the mux
  thread before this work were the syncs.
- **Extending the file ahead of the writes.** Not tried: it would show
  whether writes that extend the file are what a long sync holds (see
  "Consequences"), but recovery and the finished file would then have
  to deal with the length beyond the last fragment.

## Consequences

- One payload copy for H.264 and HEVC from NVENC to the file (plus the
  small-sample copy into the header buffer for samples under 4 KiB), and
  one more per RTMP destination, into its chunks. Copies into the
  operating system's buffers (`write`, `send`) are not counted.
- The mux thread no longer syncs or journals when the sink offers a
  second handle, though Windows can still hold one of its writes while a
  long sync runs (below). A sync error is reported at the next
  packet or at the finish rather than at the checkpoint that caused it;
  the recording still fails with a typed error.
- Records may skip checkpoints that a newer one replaced while a sync
  was in flight: `journal_records == checkpoints - checkpoints_coalesced
  + 1` with `EveryCheckpoint`, and `syncs <= checkpoints`.
- `DurabilityStats` gains `checkpoints_coalesced` and `asynchronous`.
- One more thread per recording, idle between fragments.
- The NVENC arena pool can hold up to 64 MiB when packets are kept for
  long (a replay buffer, a slow destination), where two arenas used to
  be replaced; a packet kept alive keeps its arena's memory.
- Measured against the build before, in interleaved pairs on a loaded
  machine (`docs/benchmarks.md`, "Mux and write path"): the writer makes
  0 allocations per packet once warm (3.13 before) and 1.01 `write`
  calls per packet; the mux thread spends 118 to 157 kcycles per packet
  at 1080p and 111 to 148 at 2160p (481 to 588 and 399 to 584 before).
  The conversion moved to the NVENC readout adds 27 to 39 kcycles to
  each packet of about 86 KB (`readout`), so the two threads together
  spend 177 to 224 kcycles per packet at 1080p and 163 to 207 at 2160p,
  against 507 to 616 and 424 to 610 before. The whole process makes
  about three fewer allocations per captured frame in `c_e2e` (5.15
  against 8.21 at 1080p60).
- A sync through the second handle can still hold a `write` when the
  sync is long. In a run where single syncs took 200 ms to 1.6 s (why
  they took that long was not determined), five of six mux loop runs had
  a `write` call of 172 to 193 ms overlapping a sync; in three it fell
  in a packet, which took the mux thread up to 191 ms. In the next run,
  with syncs of 18 ms at
  most, the longest packet took 7.0 to 9.5 ms (12.3 to 44.7 ms before,
  in a run between the two). Why Windows held those writes was not
  determined; writes that extend the file are one candidate, not
  tested.
- The 900 MB/s aimed at for the mux loop with a sync at every
  checkpoint, including the wait for the last sync, was reached when
  syncs were quick (1501 to 1924 MB/s) and not when they were slow (58
  to 436 MB/s; 229 to 589 MB/s before, between those two runs). Not
  shown: a lower capture-to-muxer maximum at 2160p, where the encoder
  fell behind in every run.

## Compliance and license notes

No new dependency. `bytes` (MIT) was already used for packets; the
durability thread uses the standard library only.

## References

- Microsoft, `FlushFileBuffers` function (fileapi.h):
  https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers
- ISO/IEC 14496-15, carriage of NAL unit structured video in the ISO
  base media file format: `lengthSizeMinusOne` in the AVC and HEVC
  decoder configuration records.
- ISO/IEC 14496-12, ISO base media file format: `moof`, `trun` data
  offsets relative to the `moof` (`default-base-is-moof`).
- ADR-0013 (journal and sync policy), ADR-0050 (NVENC readout arenas).
