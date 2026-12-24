# ADR-0357: Memory is given back, and the player decodes on the card

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.3, 13; ADR-0121 and ADR-0212 (replay buffer and
  packet store), ADR-0193 (video files), ADR-0354 (Library), ADR-0355 (the
  shared device).
- **Code:** `crates/gpu/src/d3d11/device.rs` (`D3d11Device::trim`),
  `apps/desktop/src/recording/windows/prepared.rs`,
  `crates/application/src/services/packet_store/memory.rs`,
  `crates/capture/src/video_file/on_the_card.rs`.
- **Tests:** the unit tests of `prepared.rs` and `packet_store`,
  `tests/tests/video_file_source.rs`; `recording_memory_live.rs` and
  `clip_player_live.rs` measure, by name only.
- **Supersedes / superseded by:** adds to the ADRs named above.

## Context

Three things held memory or work nobody used:

- after a recording, the graphics driver kept what it had taken for it;
- the replay buffer is on by default, 15 seconds in at most 64 MiB, and
  its ring came to fill the 64 MiB whatever it held;
- the Library's player decoded whole pictures on the processor, then made
  them smaller there. A 1080p60 recording did not play at its speed.

## Decision

1. `D3d11Device::trim` clears the context's state, flushes and calls
   `IDXGIDevice3::Trim`. The app calls it on the recording devices two
   seconds after the last pipeline ends, unless one runs again, and on the
   player's device when a file closes.
2. `PacketMedium` gains `release(oldest, newest)`, which does nothing by
   default. The store calls it before each write. The memory medium then
   gives the memory of the segments nothing holds any more to the next
   ones written: it takes the most the store held, not its capacity.
3. `VideoFileReader` gains `open_for(path, room)` and `VideoFileStream`
   `set_room(room)`. On Windows the source reader decodes on the shared
   device and makes the pictures the size asked for. HDR video keeps the
   processor's path, which maps its tones. When the card takes a file and
   then gives no picture, the reader goes on without it at the same place.
4. The queue between a recording's capture and its canvas holds 4 pictures
   instead of 8. Each one is a whole picture of the source on the card.

## Options considered

- **Trim during a recording.** The memory comes back within seconds.
- **A smaller default replay.** It would change what a save holds.

## Consequences

- The first recording after a rest asks the driver for its memory again.
- A canvas held up for more than four captured pictures loses some, where
  it lost some after eight. They are counted, as before.

## Not done

- A stream's delay in a file is not concerned: its size is its capacity.
- Measured on one NVIDIA card only.
