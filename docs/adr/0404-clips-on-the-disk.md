# ADR-0404: Long clips wait on the disk

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.2c, 17.2d, 17.3; ADR-0121 (replay buffer), ADR-0212
  (packet store), ADR-0223 (the ring file), ADR-0302 (storage of a delay),
  ADR-0364 (clips), ADR-0392 (clips of the Mobile canvas).
- **Code:** `crates/application/src/services/clip_storage.rs`;
  `replay_buffer/clip.rs`, `replay_buffer/session.rs` (`Stored`, `Shared::grow`);
  `RingStorage::open_clips` in `apps/desktop/src/instant_delay.rs`;
  `crates/ui/src/views/settings/recording/clip_disk.rs`.

## Context

The replay buffer is in memory, under a cap the user chooses. Twenty minutes at
25 Mbit/s are 3.8 GB, more than most people can give. The program's store can
already wait in a ring file, for Instant Delay. A save copied the whole window
into memory first.

## Decision

1. **A switch, off by default**, keeps the content of clips on the disk. The
   disk is written all the while clips are on, so the user chooses it.
2. **The file is the ring of Instant Delay**, in the folder chosen for it, made
   whole before it is used, with the same free-space levels. The storage mode
   and the budgets of the delay do not apply to it. While a delay runs, its own
   storage holds both, as before.
3. **Its size comes from the encoder's rate**: the target bit rate, or, for an
   encoder that keeps a quality, a guess from the picture (a fifth of a bit per
   pixel in H.264, an eighth in the later codecs). When the store reports that
   it let go of content the length still wanted, the file is made again a quarter
   larger than the rate measured. No file is made for more than 150 Mbit/s, 22 GB
   for twenty minutes.
4. **When the disk refuses, the clips stay in memory** under the cap, and the
   page says why, in words about clips and without the folder. A larger file
   refused leaves the one there is.
5. **A save reads the window as it writes it**, whenever the store can hold more
   than the memory cap, through a cursor of its own that keeps the content and
   the file until the save ends. Packets are put back in decoding order over two
   seconds. A window within the cap is still copied, as the ring could overtake
   it.
6. **The Mobile canvas has a store of its own**, so a file of its own.
7. **The file goes** with its last reader: when the switch is turned off, and
   when Open Record quits. One a crash left is removed at the next start, by
   what removes those of a delay.

## Alternatives considered

- **A file format of its own for clips:** a second ring to prove against
  crashes, for nothing the first one lacks.
- **Always the disk past some length:** it writes to the disk without a choice.

## Consequences

- The content of clips lies unencrypted in the delay's folder while clips are
  on, and after they are turned off until Open Record quits: what was kept can
  still be saved.
- The first minutes of a very busy scene may be kept shorter than asked, until
  the file is made larger.
- Tested over memory and over real ring files of a few megabytes on Windows.
  Not run for twenty minutes, nor with a real encoder.
