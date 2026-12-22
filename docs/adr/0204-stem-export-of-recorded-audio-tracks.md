# ADR-0204: Stem export of recorded audio tracks

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 6, "Implement separate mixes per
  destination, VOD track where supported, track labels and multitrack
  export"; ADR-0022 (multitrack audio), ADR-0063 (free space levels),
  ADR-0070 (containers and edit lists), ADR-0098 (FLAC and PCM in
  Matroska), ADR-0122 (the recordings library and its remux).
- **Code:** `crates/application/src/ports/remux/stems.rs`
  (`StemExporter`, `StemDecoders`, `StemDecoder`, `StemPlan`),
  `crates/application/src/services/remux/stems.rs`
  (`StemExportService`), `crates/audio-codecs/src/stems.rs`
  (`StemCodecs`), `crates/muxing/src/stems.rs` and `stems/` (`mp4.rs`,
  `mkv.rs`, `wav.rs`; `FileStemExporter`), the library's Export stems in
  `crates/ui/src/views/production/library/`, the wiring in
  `apps/desktop/src/media.rs`; tests in `crates/muxing/tests/stems.rs`,
  the unit tests of each module, the headless library tests and
  `apps/desktop/src/media_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A recording keeps every audio track the routing sent to it, each with
its label (ADR-0022, ADR-0182). An editor or a mixing session wants
those tracks as separate files, the "stems". Until now the only file
made from a recording was the classic MP4 of the remux (ADR-0122), which
copies packets and never decodes.

Constraints:

- No new dependency. The workspace decodes AAC only through the Media
  Foundation decoder on Windows (written to check the encoder), has no
  FLAC or Opus decoder, and reads PCM as bytes.
- The recording may be hours long: it must not be loaded whole, and the
  free space must be known before anything is written (ADR-0063).
- The library already runs one step at a time with a Cancel; the export
  should behave the same.
- Port items `crates/ui` uses are frozen, so the new port is added beside
  the remux one rather than in it.

## Decision

1. **A port of its own beside the remux.** `StemExporter` (plan, then
   export with progress and a cancellation token) and `StemDecoders`
   live in `ports::remux::stems`; `StemExportService` in
   `services::remux::stems` checks the free space of the recording's
   folder between the plan and the export, with the same headroom as the
   remux (the critical level). The submodules sit under `remux` because
   both make new files next to a recording and only read it.

2. **WAV, one file per audio track, named after the label.** The label
   is made safe for a file name (characters no file system takes become
   `_`, ends trimmed, Windows device names prefixed, 120 characters at
   most), `Track <n>` without one, `(2)`, `(3)`… after a name already
   given (case ignored). The files go into a new folder next to the
   recording, `<name> stems`, then `<name> stems (2)`…; nothing is ever
   replaced. Integer PCM of 8 or 16 bits in one or two channels takes
   the plain `WAVE_FORMAT_PCM` header; anything else
   `WAVE_FORMAT_EXTENSIBLE` with the usual speaker mask for the channel
   count; float data has a `fact` chunk; a file past 4 GiB is RF64.

3. **Every file starts at the recording's time zero.** A track that
   starts later begins with silence; what comes before time zero (the
   encoder priming the edit list or `CodecDelay` hides) is left out. In
   MP4 the start is the leading empty edits plus the first sample's
   decoding time less the first edit's media time; in Matroska the first
   block's time less `CodecDelay`, to the millisecond. A file ends with
   its track: the length the container declares, padded with silence
   when a decoder gives less, cut when it gives more, so the plan's
   length is exact and the free-space check holds.

4. **Decoders by codec, refusals by name.** `StemCodecs` copies PCM bit
   for bit (big-endian swapped) and decodes AAC-LC through Media
   Foundation on Windows, as 32-bit floats. AAC elsewhere is refused
   with "AAC tracks can be exported on Windows only."; FLAC, Opus and any
   other codec with "Open Record cannot decode … tracks yet.". The
   tracks that can be decoded are exported and the others are listed as
   skipped with the reason; when none can, the plan is refused with the
   first reason.

5. **Read without loading.** The MP4 reader seeks over the top-level
   boxes and reads the `moov` and each `moof` whole (64 and 16 MiB at
   most), never the `mdat`; Matroska goes through the crate's
   `scan_matroska_reader`, which gives block payloads as file ranges.
   Packets are read through a 256 KiB buffer and the files written
   through 1 MiB ones.

6. **Nothing left behind.** The export reads the recording again and
   refuses with "The recording changed" when its length or a track's
   length moved since the plan. A cancellation, checked per packet, or
   an error removes the files written and the folder.

7. **The library's Export stems.** Offered on a finished fragmented MP4,
   MP4, QuickTime or Matroska recording with an audio track; WebM holds
   Opus only and is not offered. It runs alone like Convert and Delete,
   with "Exporting stems… n %" under the row and a Cancel in place of
   the button; the export writes its percent into an atomic that the
   view reads every 100 ms. The message names the folder and every track
   skipped.

## Consequences

- An editor gets one WAV per recorded track, lined up on the recording's
  timeline, without leaving Open Record.
- Off Windows, recordings with AAC tracks (the default codec) cannot be
  exported until an AAC decoder ships there; FLAC and Opus tracks cannot
  be exported anywhere yet. Both are said by name.
- Matroska track starts are known to the millisecond only (up to 24
  samples at 48 kHz).
- AAC stems are 32-bit float (what the decoder gives); PCM stems keep
  their recorded format.

## Not verified

- The WAV files were read back by the test's own reader, not by ffprobe,
  an editor or a DAW, and no RF64 file was written in a test (only its
  header was checked).
- The speaker mask of AAC 5.1 and 7.1 stems assumes the decoder gives
  WAV channel order; no multichannel AAC stem was checked by ear or
  against another decoder.
- The Export stems button and its progress were driven in a headless
  window only, never looked at in the app's window.
