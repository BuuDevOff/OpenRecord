# ADR-0053: H.264 and HEVC next to audio in fragmented MP4

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5b and 7.5f; ADR-0010 (fragmented MP4),
  ADR-0018 (NVENC, H.264 and HEVC in the single-track writer), ADR-0022
  (multitrack audio and output, whose track table this amends).
- **Supersedes / superseded by:** none

## Context

The multitrack fragmented MP4 writer of ADR-0022 takes one AV1 video
track and AAC tracks. NVENC gives H.264 and HEVC, which only the
single-track writer of ADR-0018 stores. A recording with NVENC video and
audio therefore could not be opened.

With B-frames, the first picture is presented after its decoding time.
Alone, the single-track writer starts the video's edit list at that
picture. Next to audio, a video edit list alone would move the pictures
earlier than the sound by the same amount.

## Decision

- The multitrack writer takes AV1, H.264 or HEVC as its video track,
  through the codec handling of the single-track writer: the same sample
  entries (`av01`, `avc1`/`avcC`, `hvc1`/`hvcC`), the same checks of the
  record and of in-band parameter sets, and the same storage of
  length-prefixed or Annex B packets. The `ftyp` brands are the codec's,
  as in the single-track writer.
- When the first picture is presented `c` ticks after its decoding time,
  the video edit list starts at media time `c`, and every audio edit list
  starts `c` (in audio ticks) later than its priming. The first picture is
  presented at 0 and audio keeps the offset to video that its timestamps
  carry. Without B-frames nothing changes.
- The track table of ADR-0022 becomes: 1 video (AV1, H.264 or HEVC) and
  1 to 32 audio tracks.

## Consequences

- The writer accepts NVENC video next to audio tracks. No recording
  through `Recording::start` with both was run, and the recording
  service has no codec check that refuses them.
- Audio stamped before the first presented picture is kept in the file
  but not presented, in the same way as the priming samples. With two
  B-frames at 30 fps that is 66.7 ms.
- For AV1 nothing changes while its first packet has no composition
  offset; the existing AV1 and AAC tests pass unchanged.
- The other containers of 7.5b (classic MP4, MOV, MKV, WebM) and the
  codec and container matrix are still to do.

## Alternatives considered

- **No video edit list.** Presentation would start with an empty span the
  length of the B-frame delay. With the edit lists, Media Foundation
  places the first picture at 0, as it does for the single-track writer.
- **Moving the origin to the first presentation time.** The first decoding
  times would be negative, which `tfdt` cannot hold.
