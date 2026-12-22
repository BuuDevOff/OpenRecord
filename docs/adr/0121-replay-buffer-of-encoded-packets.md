# ADR-0121: Replay buffer of encoded packets

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.3 (replay buffer), 8.7 (replay save), 17.2c and
  17.2d (the program pipeline hook and the replay buffer as a cursor of
  the shared packet store). Code:
  `crates/application/src/services/replay_buffer.rs` (`ReplayBuffer`,
  `ReplaySettings`, `ReplayClip`, `spawn_save`), the hook in
  `crates/application/src/services/program_output.rs`
  (`ProgramPipeline::attach_replay`, `ProgramOutputs::set_replay`,
  `ProgramOutputs::save_replay`). Builds on ADR-0061 §6 (replay ring),
  ADR-0089 (shared encoded packet store, §4 on copies), ADR-0050 (NVENC
  arenas), ADR-0072 and ADR-0075 (program pipeline and its sound).
- **Supersedes / superseded by:** none. Decisions 1, 3 and 4 were
  revised on 2026-12-22 when the buffer moved onto the packet store of
  ADR-0212 (17.2d): see "Revision: a cursor of the packet store" below.
- **Amended by:** ADR-0340 (if accepted, decision 5 of the revision: audio
  ahead of the video waits, so a window never misses its first sound).

## Context

TASK.md 8.3 asks for a 15-second replay buffer of encoded packets with
an explicit memory cap, without keeping raw frames. ADR-0061 §6
designed a RAM ring that holds the packets' `Bytes` by reference count;
ADR-0089 later decided that the replay buffer is a reader (a cursor) of
a shared packet store, and that the store copies each payload because a
held `Bytes` can pin an NVENC output arena (4 MiB each) for as long as
the packet is kept. That store (17.2a) does not exist yet.

## Decision

1. **An application service of its own, until the store exists.**
   `ReplayBuffer` keeps its own memory, with a push and snapshot surface
   a store cursor can take over later (17.2d). It is not a second ring
   beside the store: when 17.2a lands, the buffer becomes a cursor and
   this memory goes away.
2. **Copies, not references.** Each payload is copied once on push
   (`Bytes::copy_from_slice`), following ADR-0089 §4 rather than the
   reference counts of ADR-0061 §6, so the cap bounds the real memory.
   Only `EncodedPacket` values are taken: no frame, texture or sample
   buffer can enter the buffer.
3. **Whole GOPs.** Packets are held in groups, each from a video
   keyframe; a video packet before the first keyframe is left out
   (counted). Audio goes with the GOP whose keyframe presents at or
   before it, so audio that reaches the fan-out a little late still
   lands where it plays; audio before the oldest keyframe is left out.
4. **Length and cap.** Settings: 1 to 1200 whole seconds (15 by
   default, the content limit of ADR-0089), and a cap of 1 MiB to
   4 GiB (64 MiB by default: 15 s and a GOP up to about 30 Mbit/s). What
   counts against the cap is every payload plus a fixed bookkeeping cost
   per packet. After every push, GOPs leave from the front while the
   rest still span the length (so the buffer holds between the length
   and the length plus one GOP), then while the bytes exceed the cap. A
   GOP larger than the cap alone is dropped and the next keyframe
   awaited, so what the buffer holds never exceeds the cap, at the
   price of an empty buffer until then (counted as oversized). A save in
   progress is not counted: its snapshot keeps the packets it took alive
   until it is written, so each concurrent save can add up to one more
   buffer's worth of memory for its duration.
5. **Sessions.** A video decode time that goes backwards (a new encoder
   session) empties the buffer; attaching to a new pipeline does too, as
   its codec configuration may differ.
6. **Save.** A snapshot is taken under the buffer's lock (reference
   counts on the buffer's own copies, sorted by decode time and rebased
   to zero at the first keyframe outside the lock), then written through
   the existing `MuxingPort`, on the caller's thread or on a thread of
   its own (`openrecord-replay-save`). Pushes go on meanwhile; nothing
   stops. Fragmented MP4 and Matroska are the intended containers; the
   port refuses what a container does not take.
7. **Hook.** The fan-out pushes the video and the recorded audio tracks
   (the tracks a recording's file has) while a buffer is attached; with
   none attached it costs one check per packet and holds nothing. The
   replay rides along a recording or a stream: `set_replay` never starts
   or keeps a pipeline on its own, and the buffer keeps what it holds
   when the outputs stop, so it can still be saved.

## Revision: a cursor of the packet store (17.2d, 2026-12-22)

The buffer keeps the public surface above (`begin`, `push`, `status`,
`snapshot`, `set_settings`, `end`, `ReplayClip`, `spawn_save`) and its
tests unchanged, but holds nothing of its own any more:

1. **One store, read by a cursor.** `begin` makes a packet store
   (`services/packet_store`, ADR-0212) whose RAM medium is the memory
   cap, and opens a cursor that plays at the replay length, so the
   store's retention keeps that length and the GOP before it (no GOP
   margin of its own). `push` is the store's only writer until the
   program pipeline feeds a store (17.2c); the code that reads the
   window (`replay_buffer/session.rs`, `View`) needs nothing but a
   `PacketStore`, an epoch and a floor position, and a test reads it
   while a second, delayed cursor holds more of the same store.
2. **The window replaces GOP eviction.** A save or a status starts at
   the latest keyframe at or before the end of the newest video frame
   minus the length (the old rule, now a keyframe index lookup), or at
   the oldest keyframe the store still holds after the floor when the
   cap let that one go. The window spans the length to the length plus
   one GOP, as before.
3. **The cap is the medium.** What the buffer holds can never take more
   memory than the cap; `PACKET_OVERHEAD` is the 64-byte record header.
   The medium is a ring, so once it has wrapped it holds the whole cap,
   where the old buffer held only what its GOPs needed; it takes no
   memory before `begin` and gives it back at `end`. Once warm, a push
   allocates nothing (ADR-0212 § 6) instead of one allocation per
   packet.
4. **Oversized GOPs and sessions.** A packet that would push the open
   GOP's keyframe out of the store lets go of everything before it
   (a floor position) and the buffer waits for the next keyframe; a
   backwards decode time begins a new epoch and raises the floor.
   Capture times are the video decode times, moved so they only grow
   across epochs; audio takes the newest video's.
5. **Audio.** Audio belongs to a window when it plays at or after the
   window's keyframe. The reader starts at the keyframe before when the
   store still holds it, so audio pushed just ahead of the window's
   keyframe is kept then; with no GOP margin, retention usually lets
   that GOP go, and the window's audio starts at the first frame pushed
   after its keyframe, up to the audio's lead later, as with the old
   ring. A GOP margin would keep it at the cost of up to a GOP more
   memory within the cap; not chosen.
6. **A save no longer holds the lock.** The window is read out of the
   store under the cursor's own lock, not the buffer's, so pushes go on
   during the copy. When the writer lets the window's keyframe go during
   the read, the read starts again from the window as it is then (at
   most four times, then `ReplayError::Store`).
7. **A new cap** moves the window into a new store of that size under the
   buffer's lock (pushes wait for that copy); a new length only moves
   the cursor.

`ReplayStatus` gains `memory` (bytes the store's medium took) and
`ReplayError` gains `Store`. Tests: `replay_buffer/tests.rs` (unchanged)
and `replay_buffer/store_tests.rs`.

## Options considered

- **The reference-counted ring of ADR-0061 §6:** no copy, but a held
  packet can pin a 4 MiB encoder arena, so a byte cap on payloads would
  not bound memory. Rejected for the reason ADR-0089 §4 gives.
- **Wait for the store of 17.2a:** nothing usable for 8.3 until phase 2
  of section 17 is done. Rejected; the surface is kept small so the
  store can take it over.
- **A pipeline of its own for the replay:** a second capture and encoder
  would double the GPU and CPU cost. Rejected; the replay is fed by the
  program pipeline that already runs.

## Consequences

- One copy of each held payload: at 6 Mbit/s about 750 kB/s of copying
  on the fan-out thread, under the buffer's lock. The lock is otherwise
  held only for a snapshot's reference counts.
- One allocation per held packet; ADR-0089's fixed pools (17.2a) are not
  part of this buffer.
- Holding at least the length means the memory to plan for is the
  length plus one GOP at the stream's peak rate.
- In the app (2026-12-22), the program's outputs hold a buffer from
  startup, so it fills while a recording or a stream runs.
  `Program::replay_saver` (`apps/desktop/src/recording.rs`) gives it the
  replay settings of the preferences and saves `Replay <date> <time>`
  into the recordings folder in the recording container, after a
  free-space check against the critical level, with a recovery journal
  next to it as a recording has (ADR-0025): a save cut short is listed as
  interrupted, never as a finished replay. The composition root does
  not hand that save to the Replay control yet, and there is no hotkey;
  a settings change applies through `ReplaySaver::apply_settings`.

## Open questions

1. Should a replay feed the stream's audio track rather than the
   recorded tracks when they differ?
2. Should the replay keep a pipeline running on its own (an always-on
   replay without recording or streaming)? Today it does not.
3. Default cap: a fixed 64 MiB, or derived from the stream's bitrate?

## Compliance and license notes

No new dependency. Uses `bytes`, `thiserror` and the standard library,
which the application crate already depends on.
