# ADR-0394: Files and network videos played off Windows

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0193 (video files), ADR-0301 (Instant Delay), ADR-0303
  (colour of video files), ADR-0333 (sound of videos), ADR-0009 (rav1e),
  ADR-0310 (Opus).
- **Code:** `crates/capture/src/system_files/`;
  `crates/media-core/src/flac.rs`;
  `crates/application/src/ports/audio_engine/sound_problems.rs`.
- **Supersedes / superseded by:** nothing.

## Context

Video files, sound files, network videos and the decoders of Instant Delay
exist through Media Foundation alone. On Linux and macOS the app says they are
not available. Linux has no decoder every computer has, the project takes no
GPL, LGPL or MPL library for this, and a system library that is missing must
not keep the app from starting.

## Decision

1. **The containers are read here, the same way on both systems**: MP4 and MOV
   (whole or in fragments), Matroska and WebM, MPEG-TS, Ogg, ADTS, MP3, FLAC and
   WAV. A seek goes to the last place decoding can start, then forward to the
   picture that shows at the time asked.
2. **AV1 is decoded by the processor with rav1d** (BSD-2-Clause), dav1d in Rust.
   Its last release, 1.1.0, ends the whole process on a damaged picture
   (rav1d issue 1497). The fix is on its main branch only, so the app takes
   `glycin-ng-rav1d` 1.1.1, that branch under another name, pinned; its source
   was compared with rav1d's. It goes back to `rav1d` at its next release. Its
   assembly is off: on Intel and AMD processors it needs nasm to build.
3. **H.264 and HEVC are decoded by the system.** On Linux, by the graphics card
   through VA-API; the parameter sets, slice headers and reference lists are read
   here. libva is loaded when a video first needs it. On macOS, by VideoToolbox.
4. **A VA-API display is opened once for each card and never closed.** Closing it
   unloads the driver, and Mesa's then crashes the app as its threads end.
5. **AVFoundation opens what nothing here reads** (ProRes, ALAC). It comes second,
   so the common formats behave alike on both systems.
6. **Sound is decoded by crates in Rust**: oxideav-aac (MIT) for AAC, nanomp3
   (MIT or Apache-2.0) for MP3, the project's own FLAC decoder, and libopus.
   More than two channels are brought to stereo: centre and surrounds at -3 dB,
   the bass channel left out.
7. **Network videos are read over HTTP and HTTPS** by a thread that reads ahead.
   An MP4 whose header is at its end is read by parts when the server allows it.
8. **What cannot be decoded is refused in one sentence**, as on Windows, that says
   "this computer" in place of "Windows".

## Consequences

- On Linux, H.264 and HEVC need a card, a driver and libva that decode them.
  Distributions that remove those formats from Mesa give no picture, and the
  app says there is no decoder. AV1 plays everywhere.
- Pictures are copied to memory as BGRA, not kept on the card.
- Interlaced H.264 stored as separate fields, H.264 of 10 bits on Linux, HLS and
  DASH are not played.
- The decoders of AV1 and AAC are large programs fed with files from anywhere.
  Release builds abort on a panic, so a fault in one ends the app, a recording
  included. Damaged files are part of the tests; that is no proof.
- `to_method`, a small crate rav1d uses, is CC0-1.0. deny.toml allows that
  licence; it is for the owner to confirm.
- Without its assembly, AV1 took 14 ms for each 1080p picture on a PC of 16
  threads and 16 to 22 ms on GitHub's macOS machine. At 60 pictures a second
  there are 17 ms: a small computer does not follow.
- The AV1 decoder is, until its next release, a package someone other than its
  authors publishes.

## Alternatives considered

- **FFmpeg or GStreamer:** LGPL, and large.
- **symphonia for sound:** MPL-2.0.
- **openh264 for H.264 on the processor:** refused by the owner.
- **rav1d from its repository:** the project takes crates from crates.io only.
- **AVFoundation first on macOS:** two readers for the same files, with their own
  seeks and refusals, and none for Matroska.
- **AudioToolbox for AAC on macOS:** the crate gives the same sound on both
  systems, and one path to test.
