# ADR-0424: AAC on Linux from the installed FFmpeg

- **Status:** Accepted (owner, 2026-12-29)
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0022 (AAC), ADR-0310 (Opus), ADR-0386 (AAC on macOS),
  ADR-0312 (Opus for WHIP), `TASK.md` 2.4c,
  `docs/licensing/codec-patents-and-redistribution.md`.
- **Code:** `crates/audio-codecs/src/ffmpeg_aac.rs`,
  `crates/application/src/services/audio_plan/opus_outputs.rs`
  (`replace_aac`), `apps/desktop/src/sound.rs`.

## Context

Windows and macOS have an AAC encoder; Linux has none. Open Record shipped one
of its own for it. AAC is covered by a patent pool that charges for encoder
products, so the owner decided not to ship one, and to use an encoder already
on the computer when there is one, through FFmpeg for example.

## Decision

- **Open Record ships no AAC encoder.** The one it had is removed.
- **On Linux it runs the `ffmpeg` program installed on the computer**, as a
  program of its own: samples go in through its standard input, AAC frames come
  out of its standard output. Nothing of FFmpeg is linked, copied or shipped,
  so its licence (LGPL or GPL, by how the distribution builds it) stays its own.
- It is looked for once, in the absolute folders of `PATH`, and has to encode a
  moment of silence before it is used: some distributions leave AAC out.
- **Without an AAC encoder, tracks set to AAC are recorded in Opus**, at the
  nearest bitrate Opus takes, rather than without sound. The container is asked
  about what will be written, so MOV, which takes no Opus, is refused before
  anything starts.
- **A stream over RTMP or SRT is refused**, with the reason and what to do. It
  carries AAC only, and going live without sound would be worse. WHIP carries
  Opus and is not concerned.
- The same rule holds on a Windows without Media Foundation (the N editions).

## Consequences

- Streaming to Twitch, YouTube or Kick from Linux needs FFmpeg installed.
- Mono and stereo only, as before, from 48 to 192 kbit/s per channel.
- One small process more for each AAC track or mix on Linux.
- The AAC decoder used on Linux to read back the stream's sound (`oxideav-aac`,
  MIT) stays: Open Record needs it for Instant Delay and for editing clips. The
  patent analysis lists it.
