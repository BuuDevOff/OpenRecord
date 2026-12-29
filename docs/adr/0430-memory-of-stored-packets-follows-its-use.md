# ADR-0430: The memory of stored packets follows its use

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0050 (packet arenas), ADR-0121 (replay buffer), ADR-0212
  (packet store), ADR-0223 (the ring file), ADR-0300 (Instant Delay), ADR-0324
  (software encoders), ADR-0404 (clips on the disk).
- **Code:** `crates/application/src/services/packet_store/hand_off.rs`,
  `packet_store/memory.rs`, `PacketStore::freeze`; `replay_buffer.rs`
  (`take_last`), `replay_buffer/session.rs` (`Source`, `View::begin`);
  `live/delay.rs` (`pause`); `crates/storage/src/delay_ring/hybrid.rs`,
  `ring_file.rs`; `Arenas` in `crates/nvenc/src/encoder.rs`; `TextureReader` in
  `crates/gpu/src/d3d11/readback.rs`.

## Context

Clips and Instant Delay hold content for as long as Open Record runs. Several
buffers around them were sized for the largest case, or kept memory for a use
that had ended: the hand-off went round its whole pool, a segment let go of was
kept for ever, a save copied the whole window even for its last seconds, and the
delay kept its newest content in memory for readers that were further back.

## Decision

1. **The hand-off uses the chunk that came back last.** What it touches is what
   was queued at once, not its whole pool. Offering still takes no lock and never
   waits.
2. **The memory store keeps few free segments**: the larger of 4 MiB, a quarter
   of what it holds, and a quarter more than what one write lets go of. The rest
   goes back to the system. This changes ADR-0212, where a warm store never
   allocates: it does again when the rate rises.
3. **A clip is read from its own keyframe.** Its first picture is still chosen by
   decoding time from the window's start, and times are still rebased first to the
   window, then to the clip, so that a clip is the same to the byte.
4. **A save from memory freezes the store** (`PacketMedium::freeze`, none by
   default): the segments are shared, and one that is shared is never written
   again. The store goes on in other memory. Nothing is copied, nothing can
   overtake the save, and no cursor holds content in the store that goes on. This
   replaces the copy of ADR-0404, decision 5, for a window in the memory of the
   program's store. A buffer with storage of its own still copies.
5. **The delay's file caches a sealed block only for a reader near it**, within
   half the slots of the cache; further back, the block would be let go before it
   is read. This changes ADR-0223, where every sealed block is cached.
6. **The delay's memory window goes back** once a whole window of content was
   written and nobody read that near to live. The next read that near has it fill
   again from the next write on; the file serves until then.
7. **NVENC's arenas follow the picture**: 1 MiB up to 1080p, 2 MiB up to 1440p,
   4 MiB above, 64 MiB in all at most as before.
8. **The delay scheduler waits for the next packet** when every channel plays at
   its delay, between 5 and 10 ms. In every other state it looks every 5 ms, as
   before.
9. **A consumer on the CPU reads frames through one staging texture**, and waits
   for the GPU without holding the device.

## Alternatives considered

- **A cursor that holds the store during a save**, as for a store on the disk:
  the store would push content out sooner, or overtake a slow save.
- **A smaller window for the delay by its length:** the sizing port would have to
  know every reader, and a change of delay would remake the storage.
- **A longer wait of the scheduler, 20 ms:** a command would show that late.
- **Frames read back into recycled memory:** some consumers know a picture again
  by its address.

## Consequences

- While a save from memory runs, memory grows by what is written meanwhile, at
  most by what the store held.
- A command, a stop or a channel that joins may be seen up to 5 ms later while
  the delay plays.
- After a reader comes back near live, one window of content is read from the
  file.
- Tested with simulated clocks, in memory, on temporary ring files and on WARP.
  Memory and processor time in the app are not measured, and no NVENC card has
  run it.
