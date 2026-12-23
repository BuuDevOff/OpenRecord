# ADR-0310: An Opus encoder, and Opus tracks in recordings

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.4 and 7.4b. Builds on
  [ADR-0022](0022-multitrack-audio-encoding-and-output.md) (audio encoders and
  their timing contract, which deferred Opus),
  [ADR-0070](0070-classic-mp4-and-mov-writers.md) (the container matrix),
  [ADR-0226](0226-flac-lpc-and-lossless-tracks-in-recordings.md) (a codec per
  recorded track), [ADR-0264](0264-classic-mp4-and-mov-recordings-finished-in-place.md) (recordings
  finished in place) and
  [ADR-0325](0325-dependency-audit-test-runner-and-what-a-release-proves.md) (the C
  runtime inside a release). Code in `crates/audio-codecs/src/opus.rs`,
  `crates/muxing/src/opus.rs`, `crates/ui/src/views/settings/audio_codecs.rs`,
  `.cargo/config.toml` and `tools/cmake/msvc-runtime.cmake`.

## Context

Matroska and WebM could be written with Opus tracks, but nothing here made
Opus packets, so a WebM recording could have no sound at all: WebM takes
Opus or Vorbis only. The routing named AAC, FLAC and PCM for a recorded
track, the last two only through its file: Settings had no control for it.

AAC comes from Windows (Media Foundation). Off Windows the program had no
lossy audio encoder.

## Decision

### libopus, through `opus2`

`openrecord-audio-codecs` depends on `opus2` 0.4 with the features
`backend-libopus`, `bundled` and `static`. It is a safe binding, so the
crate keeps denying unsafe code outside its Media Foundation module.
`opus2` depends on `libopus_sys` 0.3, which carries the C sources of
libopus and builds them with CMake through the `cmake` crate.

| What was asked | Answer |
| --- | --- |
| Licence | `opus2` MIT/Apache-2.0, `libopus_sys` MIT, `cmake` MIT OR Apache-2.0; libopus itself BSD-3-Clause. `cargo deny check` passes. See `docs/licensing`. |
| Systems | Built and run here on Windows x64; built by the CI on Linux and macOS. The sources are portable C and nothing is looked up on the system. |
| Tools | A C compiler, which other crates already need, and CMake, which is new. The GitHub runners have it; the workflows name it for Linux all the same. The README and the developer guide say so. |
| Maintained | Four releases of `opus2` since September 2025, 0.4.0 in March 2026; `libopus_sys` 0.3.3, which it asks for, is of January 2026 and 0.4.0 of April. |
| Size | A small program grows by about 360 KB with the encoder in it (release build, Windows x64), decoder functions left out by the linker. |

**The C runtime.** libopus picks its Windows C runtime from an option of
its own and ignores the flags the `cmake` crate gives it. With
`crt-static`, as releases are built (ADR-0325), the program then loaded
`VCRUNTIME140.dll` again, which `xtask check-program` refuses.
`.cargo/config.toml` therefore names a CMake toolchain file for the MSVC
targets that turns that option on when Cargo builds with `crt-static`.
Measured on a program that only encodes: without it the import is there,
with it there is none. `.gitignore` left `.cargo` out; this file is now
the exception.

### The encoder

`OpusEncoder` implements the existing `AudioEncoder` port as backend
`software.libopus`, 48 kHz only (the engine's rate), in mono, stereo, 5.1
and 7.1:

- packets of 960 samples (20 ms), libopus's `audio` mode, constrained
  variable bitrate around the bitrate asked for, 6 to 255 kbit/s per
  channel;
- the record is an `OpusHead` (RFC 7845): mapping family 0 for mono and
  stereo, family 1 for surround, whose channels are put in the Vorbis
  order the family names (FL FC FR RL RR LFE);
- the delay is what libopus reports, 312 samples: the pre-skip.

The frame size is not a setting. A longer packet saves a few bytes of
header and loses more sound when one is lost, which does not happen in a
file; a shorter one costs quality.

### Where the sound ends

An encoder fills its last packet up with silence. Containers can leave
that out, but the port had no way to say how much there is. A stream may
now hold an **end mark** (`EncodedPacket::audio_end`), an additive
contract of the frozen port: a packet without payload, one tick before the
last packet, presented where the sound ends. It travels with the packets
through the encoder hub, the gate and the split, and muxers never store
it. Only the Opus encoder sends one; AAC is written as before.

### Containers

- **Matroska and WebM**: `CodecPrivate` with the record, `CodecDelay` with
  the pre-skip, `SeekPreRoll` of 80 ms, and the last packet in a
  `BlockGroup` with its `DiscardPadding`. The recovery walk reads that
  group; before, it took it for damage.
- **MP4 and fragmented MP4**: an `Opus` sample entry with a `dOps` box,
  the pre-skip in the edit list as for AAC, and a `roll` sample group that
  says a decoder needs the 80 ms before a packet. In a classic MP4 the edit
  also stops where the sound does; the movie's timescale is 48 kHz in a
  file with an Opus track, since milliseconds cannot say it. The last
  sample keeps its whole length: FFmpeg, which writes such files the same
  way, does not cut the sound of a shorter one, and the example file of
  "Encapsulation of Opus in ISO Base Media File Format" does the same
  (4.4 and 4.7). FFmpeg reads that end from version 9 on; 8.0 and 8.1
  play the last packet whole, so up to 20 ms of silence more, from a file
  that is right. A fragmented MP4 writes its
  edit list before the sound is known, so its last sample is shorter
  instead, and FFmpeg 9.1 plays that packet whole: up to 20 ms of silence
  after the picture. The finish in place and the remux (from fragments and
  from Matroska) read that length and write the edit.
- **MOV**: refused. QuickTime has no Opus sound description we know of.

The pre-skip in the record is always the track's priming: the later files
of a split recording start in mid-stream and say 0 in both places.

### In recordings

The routing's codec of a recorded track gains `Opus` (file format 11, name
`"opus"`), with bitrates offered per layout: 64 to 160 kbit/s in mono, 96
to 256 in stereo, 256 to 768 in 5.1, 384 to 1024 in 7.1. As for FLAC and
PCM, a stream never carries it: a streamed mix recorded in Opus gets an
AAC track of its own. A MOV recording with an Opus track is refused by name
before a file is made.

### In Settings

- **Audio** has a codec choice per recorded track: AAC, Opus, FLAC, PCM,
  the last two in 24-bit samples. The bitrates follow the codec. A 7.1
  track, which the AAC encoder does not take, could not be recorded: it
  now starts in Opus.
- **Recording** names the tracks recorded in Opus and says what it means:
  close to the source at a lower bitrate than AAC, taken by MP4, MKV and
  WebM and not by MOV, and not read in MP4 by some editors and players. A
  refused format says which formats take the codec.

## Options considered

- **`opusic-sys`, `audiopus_sys`**: bindings of the same C library, with
  unsafe calls to write ourselves; not chosen.
- **A Rust Opus encoder** (`opus2`'s `mousiki` backend and others): no C
  and no CMake, but young, and an encoder's quality is judged by
  listening, which was not done.
- **The library alone, compiled by the `cc` crate**: no CMake, but
  hundreds of C files and their options kept in this repository.
- **AAC off Windows**: no encoder with a licence we can ship was looked for
  again; it stays an After V1 matter. Opus is the lossy codec of Linux and
  macOS.
- **The padding as a method of the encoder**: the encoder lives in the
  hub's thread and the muxer in another; the mark needs no channel of its
  own.

## Consequences

- CMake is needed to build Open Record on every system.
- A WebM recording can have sound.
- A Windows without an AAC encoder (without Media Foundation) records with
  sound once its tracks are in Opus, FLAC or PCM. Its streams have none: their
  mixes are planned in AAC, the one a WHIP channel gets in Opus included. With
  a track in AAC the recording still says that the encoder is missing.
- An older build does not read a routing file of format 11; it says it is
  newer, as for each format before.

## Evidence

On Windows 11 x64, on synthetic tones, with ffmpeg 9.1:

- **The encoder** (`crates/audio-codecs/src/opus/tests.rs`, decoded by
  libopus): mono and stereo come back in place, over 25 dB above the error
  and at least 6 dB worse 8 samples off; packet times, the end mark, the
  record, the Vorbis order of 5.1 and 7.1 by a tone per channel, and the
  bitrate made within 15 % of 96, 160 and 256 kbit/s on noise.
- **The containers** (`crates/muxing/tests/opus_containers.rs`): 47 123
  samples given, 47 123 played by ffmpeg, in Matroska, WebM, classic MP4,
  the MP4 remuxed from fragments, the one finished in place and the one
  remuxed from Matroska; mono and 5.1 channel by channel. A fragmented MP4
  plays 47 688, as said above, and so does a classic one before FFmpeg 9:
  the test reads the record, the pre-skip, the mapping and the end of the
  sound from the file's boxes, and takes both counts from FFmpeg. FFmpeg also plays the padding of a Matroska
  file whose sound is one packet.
- **The app** (`apps/desktop/src/recording/sound_tests/opus.rs`): the
  routing's tracks set to Opus as Settings does, on the application's
  engine with fake devices, its encoders and no AAC one, next to rav1e AV1,
  in MP4, Classic MP4, MKV and WebM. Every packet is in the file, each
  track holds its own device's tone, and the sound lasts whole pictures to
  the sample. MOV is refused by name and leaves no file.
- **The recovery** reads an Opus track to its last packet.
- **Settings**: the codec choice from the keyboard, through a real routing
  service, in a headless window.

## Not verified

- On Linux and macOS the CI built libopus and passed `cargo check` and
  clippy (commit `99799f98`); its tests were cancelled by later commits, so
  no Opus was encoded there yet.
- No file was opened in another player than FFmpeg, nor in an editor, and
  nobody listened to the result.
- The stem export does not decode Opus yet: it names the track and skips
  it, as for FLAC.
- The MP4 layout follows its widely published structure; the document that
  defines it was not read.
