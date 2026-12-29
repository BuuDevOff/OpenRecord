# ADR-0433: A fragmented recording says its length

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0010 (the fragmented writer), ADR-0013 (crash safety),
  ADR-0264 (the finish in place), ADR-0423 (the journal of a whole recording).
- **Code:** `crates/muxing/src/finish.rs` (`write_length`),
  `apps/desktop/src/recording/finish.rs` (`Ending`),
  `apps/desktop/src/recording/replay.rs`.
- **Tests:** `finish_tests.rs` of both crates, `replay.rs`.
- **Supersedes / superseded by:** none.

## Context

The default recording is fragmented MP4. Its header is written before the
first picture, with a length of 0, and nothing wrote the length later.
Windows' media engine then gives the file an endless length, and Media Player
shows a finished recording as a live video. ffprobe adds the fragments up, so
the tests that use it did not see it.

On a copy of a real recording of 45.8 s, that engine gave an endless length;
with the length in `mvhd`, or in a `mehd` box, it gave 45.802 s.

## Decision

At a clean stop, the length is written in the `mvhd` of the file, in place,
once its journal holds its final record. It is the one the classic writer
would write. Every part of a split recording and every saved replay get it.

The file keeps its size and stays fragmented. The checksums of the journal
cover the fragments, not the header. A failure is logged and leaves the file
as it was. Its journal goes all the same (ADR-0423): the recording is whole,
and the recovery would not add the length.

A `mehd` box would need room kept in every header; finishing every recording
as classic MP4 would change what the default choice means.

## Consequences

- The stop reads the header of every fragment once, as for classic MP4.
- Recordings made before this keep a length of 0. A copy made by the library's
  conversion to MP4 has one.
- A copy repaired after a crash has none: it is checked byte for byte against
  the recording.
