# ADR-0484: A tap keeps its two seconds in a ring it rarely writes

- **Status:** Proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff
- **Related:** ADR-0019 (the audio engine, its threads and the 2 s ring of
  a tap), ADR-0022 (tracks), ADR-0358 (the stream's mixes rest while
  nothing takes them), ADR-0199 (the monitor output reads its ring
  itself).
- **Code:** `tap_rings`, `TapWriter::write` and `TapHeader::spilled` in
  `crates/audio/src/rt/tap.rs`; `TapReader::pump` in
  `crates/audio/src/taps.rs`; `open_tap` and `TAP_RING_NEAR_BLOCKS` in
  `crates/audio/src/control.rs`.
- **Tests:** `a_reader_in_time_leaves_the_long_ring_alone` and
  `a_stalled_reader_loses_no_block_of_the_two_rings_and_reads_them_in_order`
  in `crates/audio/src/taps.rs`; the many recordings of
  `apps/desktop/src/recording/sound_tests/stops.rs`, which say how many
  blocks waited in the long ring and fail if one was lost.

## Context

The mixer writes each block of a tap to a ring of 200 blocks, 2 s, that
the thread of the taps empties (ADR-0019). The 2 s are there for the
moments that thread is late or the track's channel is full; the rest of
the time the ring holds one block.

A ring is written round and round. After 2 s every page of it has been
written, so all of it is in memory for as long as the tap is open:
768 000 bytes for a stereo tap. A recording with the routing a profile
starts with opens two taps (its track, and the mix a stream would
carry, ADR-0358), one with six tracks opens seven.

## Decision

A tap the pump reads has two rings of samples, 200 blocks together as
before:

1. a short one, 16 blocks (160 ms), that takes every block while it has
   room;
2. a long one, 184 blocks, that takes a block only when the short one is
   full.

The header of a block says which ring holds it. Headers are in one ring,
in the order the blocks were written, and each ring of samples gives its
blocks back in the order it took them: the reader follows the headers
and finds every block, also when new blocks are already back in the short
ring while older ones are still in the long one.

The mixer still never waits, never allocates, and loses a block only
when both rings are full: after the same 2 s.

The blocks that went to the long ring are counted (`spilled_blocks`, in
the tap's metrics).

The ring of a tap that is read as one stream of samples (the monitor
output, ADR-0199) stays one ring.

## Consequences

- The long ring is asked for when the tap opens, as before, and counted
  in the private bytes of the process; its pages are in memory only once
  a block was written to them. A tap whose reader is never more than
  160 ms late keeps 61 440 bytes of its 768 000 in memory.
- Each time the reader is more than 160 ms late, the blocks that wait go
  through a further part of the long ring, which then stays in memory.
  A machine that is often that late ends where it was before.
- One comparison and one counter more a block on the mixer thread.
- The first block written to a part of the long ring touches memory
  that was never used: a page fault on the mixer thread, at a moment the
  machine is already late. The fault is one of a fresh page, with no
  disk behind it; a block is 3 840 bytes, one page.
- Measured without a window (`docs/benchmarks/obs-2027-01-01-mem/`).

## Alternatives considered

- **A shorter ring (50 blocks), the rest of the wait in the pump's own
  queue.** It gives the memory back to the private bytes too, and keeps
  the 2 s for a track that does not take its blocks. But when it is the
  thread of the taps that does not run (a processor taken by a game), the
  mixer would lose blocks after 0.5 s instead of 2 s. Refused: a
  recording next to a game is what this is for, and with every core
  kept busy the thread was seen 730 ms late.
- **The long ring made when it is needed.** The mixer cannot allocate,
  and the thread that could is not running at that moment either.
- **One block of memory cut in slots, handed over by number.** The same
  memory in use, with `unsafe` in a crate that forbids it.
