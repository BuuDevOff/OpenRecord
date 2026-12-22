# ADR-0227: The creation time of written files, and picture-exact playback checks

- **Status:** Proposed
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.8b (seeking, A/V sync, metadata and playback
  tests) and the verification side of 7.5j (recordings into MP4, MOV,
  MKV or WebM); ADR-0010 (fragmented MP4), ADR-0070 (classic MP4,
  QuickTime, Matroska and WebM), ADR-0177 (remux of Matroska to MP4),
  ADR-0123 (the recording's container choice).
- **Code:** `Muxer::with_creation_time` in `crates/muxing/src/lib.rs`,
  `with_creation_time` on `Fmp4Writer`, `Fmp4MultitrackWriter`,
  `ClassicMp4Writer` and `MatroskaWriter`, `MatroskaScan::created`,
  `crates/muxing/tests/playback_markers.rs`.

## Context

Players, editors and file managers show when a video was made from the
file itself: `mvhd`, `tkhd` and `mdhd` in the MP4 family, `DateUTC` in a
Matroska segment's `Info`. Every writer of the crate wrote 0 ("unknown")
in the MP4 boxes and no `DateUTC`, so a recording only had the file
system's dates, which a copy or a download changes.

The playback checks of 7.8b (`playback_ffprobe.rs`) compare hashes of
pictures decoded after a seek with those of a decode from the start, and
measure A/V sync at the first picture only. Neither shows that the
picture decoded at a time is the picture that was encoded for it, nor
that sound and pictures stay together in the middle of a file.

## Decision

**Creation time.** `Muxer::with_creation_time(time)` makes a muxer that
stamps every file it opens with `time`; the writers take it through a
`with_creation_time` builder, so their constructors and the muxing port
are unchanged. The crate never reads a clock: the caller passes the time
the recording started.

- MP4, fragmented MP4 and QuickTime: the creation and modification time
  of `mvhd`, of every `tkhd` and of every `mdhd`, in seconds since
  1904-01-01 UTC. The fragmented writers keep version 0 boxes; from
  February 2040, which 32 bits cannot hold, they write 0. The classic
  writer switches to version 1 boxes instead, as it already does for long
  durations.
- Matroska and WebM: the segment's `DateUTC`, nanoseconds since
  2001-01-01 UTC, before the room kept for the `Duration`.
- Without a time, the files are byte-identical to what the writers wrote
  before.
- The remux of a fragmented MP4 copies the movie and track headers, so
  it keeps the time; the remux of a Matroska file reads its `DateUTC`
  (`MatroskaScan::created`) and stamps the classic MP4 with it.

**Playback checks.** `playback_markers.rs` encodes rav1e AV1 whose every
picture shows its own index as seven black or white blocks, three
pictures off the keyframes and off the AAC frame grid flashing white,
and audio tracks with a 1 kHz click from each flash: AAC from Media
Foundation (Windows) and from ffmpeg, FLAC and PCM from the crate's own
encoders. ffmpeg decodes each file to 8-bit luma and the markers are read
back. The checks, the files and the measured values are in
`docs/formats.md`.

## Consequences

- A file says when it was made once the application passes the time.
  The desktop app's recording launcher builds its muxer with
  `Muxer::default()`; it needs
  `Muxer::default().with_creation_time(SystemTime::now())`, which belongs
  to the app-wiring lane, so recordings do not carry the time yet.
- A creation time is personal data of a kind: it says when the user
  recorded. Every recorder writes it, and it is what users expect to see;
  it is the start of the recording, not the time zone or the place.
- Matroska rounds block times to the millisecond, so a picture there can
  be shown up to half a millisecond off its MP4 time; the A/V tolerance
  of the lossless tracks is one millisecond for that reason.

## Not verified

- The Linux CI runner's ffmpeg (6.1 on Ubuntu 24.04): the checks ran with
  ffmpeg 9.1 on Windows 11 only. They use `-fps_mode` and
  `-enc_time_base`, which ffmpeg has had since 5.1.
- NVENC H.264 and HEVC files: the checks use rav1e AV1 only; B-frames
  and their composition offsets are not seeked or synced here.
- WebM's A/V sync: there is no Opus encoder in the workspace.
- Other players and editors reading the creation time.
