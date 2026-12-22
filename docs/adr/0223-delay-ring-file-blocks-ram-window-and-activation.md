# ADR-0223: The delay ring file: blocks, the RAM window and activation

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.3a (ring file adapter), 17.3d (hybrid
  storage), 17.3e (folder, size, free space, deletion), 17.3b and 17.3c
  (I/O chosen by benchmark, not done); ADR-0089 §3 and §8 (proposed),
  ADR-0212 (the packet store's medium port), ADR-0063 and ADR-0084 (free
  space and the disk space monitor). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 3.3, § 4.2, § 4.3, § 4.4 and § 8.3.
- **Code:** `crates/storage/src/delay_ring.rs` and
  `crates/storage/src/delay_ring/` (`RingFile`, `RingHealth`,
  `HybridMedium`, `estimate`, `space_decision`, `FsDelayRing`).

## Context

ADR-0212 makes the packet store's port a circular byte medium
(`PacketMedium`): logical positions that only grow, `write_at` and
`read_at` through `&self`, bytes never written reading as zero. The
store owns records, checksums, the keyframe index, cursors and
retention, and it reads the oldest record's header back from the medium
to push it out. ADR-0089 asks for the SSD-first mode: a preallocated
file of sector-aligned blocks of about 1 MiB with inline headers, block
sequence numbers to detect overwritten blocks, bounded read-ahead per
cursor position, a RAM window for the newest packets, and a file that is
deleted at stop and removed at the next start after a crash.

## Decision

### 1. Layout

The file is `blocks × block_size` bytes, preallocated with `fs4`'s
`allocate` (the file system's allocation where it has one, the length
only where it has not). The block size is a multiple of 4096 bytes
(1 MiB by default), so every block starts on a sector boundary for
512-byte and 4K sectors; the sector size is not queried, because that
needs a system call this crate's `forbid(unsafe_code)` rules out. There
is no file header.

Each block begins with a 64-byte header: magic `ORRING01`, the file's
session number, the block's sequence (its logical number), the block
size, the CRC-32 of the payload, and the CRC-32 of the header. Logical
position `p` is byte `p % payload` of block `p / payload`, stored in slot
`(block - first) % blocks`, `first` being the first block the file was
given: 0 for a store that starts on it, and the slot at the file's start for
one that moves there and keeps its positions (ADR-0300). A first write
further on would have NTFS fill everything before it with zeros inside that
write. The capacity the store sees is `blocks × payload`
exactly, so the store's own rule (it writes only past every byte a
reader may still read) means a slot is rewritten only after the store
let go of the whole block it held: records run across block boundaries
and need no padding.

### 2. Writes

The block being filled lives in memory. When a write reaches the next
block, the full block gets its header and goes to its slot in one
positioned write, then into the read cache, and a spare buffer becomes
the new open block: one whole, aligned write per block per lap. A failed
block write changes nothing (the open block stays), so the store's next
write at the same position tries again. A write that goes back to a
block already written (the store retrying a record whose later block
failed) reads that block back, from the cache or the file, and forgets
cached copies of the blocks after it.

### 3. Reads and the block index

The open block is read from memory, which serves the store's reads of
bytes it has just written. A RAM index keeps the sequence last written
to each slot (7,500 entries for 7.5 GB in 1 MiB blocks):

- a block never written in this lap reads as zero, as the port says;
- a block whose slot holds a newer sequence, or is being written, was
  written over: the read fails and is counted, and the store's own check
  reports the cursor overrun;
- otherwise the whole block is read into a slot of a small cache
  (4 blocks by default, least recently used reused), checked once
  (magic, session, sequence, both CRCs) and shared by every reader of
  that block. This is the bounded read-ahead: cursors at the same place
  share one read, and a cursor reads each block from disk once.

A block that fails its check is **corrupt**: the read fails with a fixed
message, never with data, and the block is counted (`RingReport`'s
`corrupt_blocks` and `last_corrupt`) and logged by sequence. The store
then skips it as it skips a damaged record: a cursor seeks the next
keyframe, and the writer pushes the damage out from the next indexed
keyframe. A block failing again in a row is counted once. A check that
fails because the writer rewrote the slot during the read is counted as
overwritten, not corrupt.

The writer holds the open block's lock while it writes a block, but the
open block's number is also published apart from that lock, so a read of
an older block never waits for a block write. Only a read of the open
block itself, of a slot being written again (the writer retrying), or
of a block that fails its check takes that lock; the last is read again
there, where no block is being written, before it is counted as corrupt,
so a read torn by a concurrent rewrite is not reported. No `MediumError`
variant is added: the port stays as ADR-0212 left it, and the report
goes through `RingHealth`, a handle that outlives the medium the store
owns.

### 4. The RAM window (17.3d)

`HybridMedium` puts a RAM window (a `MemoryMedium` of its own size) in
front of any medium. Writes go to the file first, then to the window,
so the file always holds everything. A read wholly inside the newest
`window` bytes is served from memory and checked as the store checks
its own reads (the writer raises a claim before it copies into the
window; a read whose bytes may have been reused meanwhile goes to the
file); any other read goes to the file. Cursors near live and the
replay buffer then never touch the disk.

### 5. Size

`estimate` holds `delay + GOP margin + 2 GOPs` of content at the
profile's maximum video and audio rates, one encoder buffer for a burst,
and 64 bytes of record header per packet (the store's real header, not
the 40 bytes of the specification's estimate), rounded up to whole
blocks. It reports the delay's own bytes (the table of § 4.2), the
margin, the headers, the file size, the bytes written per hour and the
memory (open block, read cache, window).

### 6. Activation, stop and crash

`FsDelayRing::activate` makes the folder (the folder check of
ADR-0027), removes ring files a crash left there, reads free space and
refuses when the file does not fit or when what is left after it falls
under the disk space monitor's critical level for the other outputs on
the volume (`SpaceThresholds` of 8.4b; below the low level it starts and
warns). It then creates the file with `create_new` (owner-only on Unix),
locks it and allocates it; a full disk during allocation is refused and
leaves nothing. Dropping the medium closes and deletes the file (stop).
`clear_stale` removes, at the next start, only regular files named
exactly `.openrecord-delay-<pid>-<number>.tmp` that no running process
holds locked, like the emergency reserve of ADR-0063.

The default folder is `delay` in Open Record's folder of the per-user
cache, never the recordings folder. The leading dot and `.tmp` keep the
file out of the recordings library and the recovery scan, which take
media extensions only. No path appears in a log, an error or a `Debug`
output; logs carry error kinds and block numbers.

## Consequences

- The store runs on the file unchanged: the same records, positions and
  reads as on memory (tested through many laps).
- A disk that refuses a block write loses only the records that needed
  it; the store's next append writes again where it failed.
- Memory is the open block, the read cache and the window, about 5 MiB
  with the defaults and no window, independent of the delay.
- I/O goes through the system cache with the standard library's
  positioned calls. Block writes run on the store writer's thread under
  the store's metadata lock (ADR-0212 §2), so a block write adds to the
  time a cursor waits to seek or open. A read that misses the cache
  reads the file on the cursor's own thread; reads of older blocks never
  wait for a block write, reads of the open block do.
- The file is deleted when the medium is dropped, that is once the
  store, its writer and every cursor are gone; the composition root must
  drop them all at stop, and call `clear_stale` on the delay folder at
  start, not only through `activate`.

## Verification

Unit tests in `crates/storage/src/delay_ring/` on files in temporary
folders: the block header (every field, a flipped byte, another
session); seeded random writes and reads against a `MemoryMedium` over
more than 100 laps, with and without a RAM window; the read cache;
blocks written over; corrupt payloads and headers; a disk that refuses a
write (raw `ERROR_DISK_FULL` / `ENOSPC`) or a read, including a record
across two blocks whose second write fails; 1 MiB blocks on a real file;
through a real `PacketStore`, the same log of appends and reads as on
memory, a corrupt block skipped by a cursor and pushed out by the
writer, refused writes losing only their records, and three reader
threads against the writer on a real file behind a window with no
corrupt block; reads of a cached and of an uncached older block that
finish while a block write is held in the middle (the same test times
out when reads take the open block's lock); preallocation, deletion
when dropped, removal of a file a crash left while a live one stays, a
full disk while allocating, the space decision and activation over
`InMemoryVolumeSpace`; the sizing against the table of § 4.2.
`crates/storage/tests/delay_ring_alloc.rs` counts no allocation once
warm while the store appends to the ring file behind a window and two
cursors read it back, one of them from the file.

The fault injection is the ring's own I/O seam (`BlockIo`), which fails
writes and reads with the raw codes the recovery fault tests use
(`ERROR_DISK_FULL` / `ENOSPC`, `ERROR_DEVICE_NOT_CONNECTED` / `EIO`);
those helpers are private to their test file.

Read from the code, not tested: the settings archive takes its named
files and the scene collections folder only, and the crash log folder
its own file names only, so neither picks up a ring file in the cache
folder; the recordings library and the recovery scan take media
extensions only.

Not verified: unbuffered or direct I/O, a low I/O priority and any
performance figure (17.3b and 17.3c), including the cost of a block
write under the store's lock and more divergent cursors than cache
blocks; the system file cache growth; a real disk filling up; a read
torn by the writer's retry of a block (handled in code, not provoked by
a test); the Unix code paths (positioned I/O, owner-only mode), built
and tested on Windows only; the folder as a preference, the activation
and the start-up sweep wired into the app, and the Instant Delay
controller reading `RingHealth`; encryption of the file (ADR-0089 open
question 4).
