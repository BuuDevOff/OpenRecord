# ADR-0386: Apple's encoders through VideoToolbox and AudioToolbox

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0005 (encoder abstraction), ADR-0018 (hardware encoding and
  H.264/HEVC in MP4), ADR-0022 (audio encoding), ADR-0090 (one encoder for a
  recording and a stream), ADR-0243 (AAC decoder of the kept-live mix).
- **Code:** `crates/encoding/src/video_toolbox.rs` and `video_toolbox/`;
  `crates/audio-codecs/src/audio_toolbox.rs`, `audio_toolbox/`,
  `aac_decoding.rs`, `asc.rs`.

## Context

On macOS the app has only the software AV1 encoder and Opus, FLAC and PCM. No
platform takes AV1 over RTMP from it at a useful speed, and every one asks for
AAC. macOS ships H.264, HEVC and AAC encoders, whose use needs no library of
ours and no licence.

## Decision

1. **Two backends, as Media Foundation is one on Windows.**
   `hardware.video-toolbox` runs the Mac's own H.264 and HEVC encoders and is
   preferred; `software.video-toolbox` runs Apple's software H.264 encoder.
   Apple's software HEVC encoder is not offered: on the machines measured it
   was far too slow to follow a recording.
2. **CPU NV12 frames are copied into the session's IOSurface-backed pixel
   buffers.** Nothing of a frame is kept after `feed`.
3. **Packets have the shape of the Media Foundation ones:** Annex B, the
   parameter sets before every keyframe, the frame's own timestamp, no
   B-frames, and the `avcC` or `hvcC` record known at open. VideoToolbox writes
   no parameter set before its first picture, so a throwaway session encodes one
   grey frame at open.
4. **Rate controls are those the encoder reports.** Constant bitrate is
   `ConstantBitRate` where there is one (macOS 13, Apple silicon) and an average
   that is also its ceiling elsewhere; variable is an average and a ceiling.
   Constant quality is one QP held for every picture, where the encoder can hold
   one, rather than `Quality`: with `Quality`, HEVC streams have other picture
   parameter sets than with a bitrate, and a recording could not lend its
   encoder to a stream. The software encoder has bitrates only.
5. **The level does not follow the bitrate.** H.264 sessions are opened at a level
   computed from the picture. VideoToolbox names no HEVC level, so the level in
   the VPS and SPS is raised to the computed one; it is never lowered.
6. **A bitrate changes on the running session. Another kind of rate control**
   opens a second session, refused when its record is not the one files already
   hold.
7. **AAC-LC is AudioToolbox's converter,** in mono, stereo and 5.1, with the delay
   the converter itself reports. It has no 5.1 bitrate above 768 kbit/s: the 960
   and 1152 that Media Foundation offers become 768, and `config()` says so.
   Its decoder takes the place Media Foundation's has on Windows, for stems and
   for the kept-live mix. The names `MfAac*` stay; `AacEncoder`, `AacDecoder` and
   `SYSTEM_AAC_BACKEND` name the codec of the system.
8. **What is newer than macOS 11 is looked up at run time,** so the app starts
   on every macOS it is built for.

## Consequences

- Six crates of the objc2 family are used directly; five were not in the lock
  file. All are Zlib, Apache-2.0 or MIT.
- A Mac without a hardware HEVC encoder is offered no HEVC.
- HEVC above about 20 Mbit/s at 1080p can still make the encoder choose a higher
  level by itself: such a switch from a recording's quality is refused, and the
  stream needs its own encoder.
- On a macOS older than 13, HEVC constant quality uses `Quality`: a stream cannot
  join such a recording's encoder.

## Alternatives considered

- **FFmpeg's VideoToolbox encoder:** FFmpeg is not linked.
- **The AV1 encoder alone:** too slow, and refused by the platforms.
- **`Quality` for H.264, a held QP for HEVC only:** the same number would mean two
  things.
- **`fdk-aac`:** its licence is not among those accepted.

## Verification

On GitHub's `macos-latest` (macOS 26.7, arm64, whose hardware encoders are
paravirtualized): streams of both backends were decoded by ffmpeg and compared
with their pictures, at sizes from 16 x 16 to 4096 x 2304 for the encode alone;
keyframes on request, bitrate and kind switches, colours and timestamps were
checked. Constant bitrates of 400 and 1600 kbit/s came out at 408 to 427 and 1618
to 1643. AAC was decoded by ffmpeg and by AudioToolbox: each 5.1 channel in its
place, and a delay of 2112 samples found where the encoder says.

On `macos-15-intel` there is no hardware encoder and no ffmpeg: the software
H.264 encoder and AAC ran, without a decode of the video.

Not verified: a real Mac's encoder, and its speed; the runners encode 1080p at
10 to 20 frames a second.
