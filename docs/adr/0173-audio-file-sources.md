# ADR-0173: Audio file sources

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5 ("Implement sources: ... audio file ...")
  and 6 (inputs of the routing). Code in
  `crates/application/src/ports/audio_engine/files.rs`
  (`AudioFileSource`, `audio_file_endpoint`),
  `crates/application/src/ports/audio_engine.rs`
  (`AudioEnginePort::set_audio_files`, `restart_audio_file`),
  `crates/application/src/services/audio_plan.rs` (`audio_files`),
  `crates/application/src/services/audio_routing/audio_files.rs`,
  `crates/domain/src/audio_routing/model.rs`
  (`InputKind::MediaFile::looping`, `InputKind::is_played`),
  `crates/storage/src/audio_routing/schema.rs` (format version 7),
  `crates/audio/src/files/` (`wav`, `reader`, `stream`, `backend`) and
  `crates/audio/src/engine.rs`. Tests in those files,
  `crates/audio/tests/audio_file.rs` and
  `crates/audio/tests/audio_file_rt.rs`. Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (engine,
  device port, source rings),
  [ADR-0020](0020-audio-video-sync-and-drift-correction.md) (anchoring
  on the media clock) and
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (the routing
  document's reserved `MediaFile` input).
- **Supersedes / superseded by:** none

## Context

The routing document could already hold an input of kind
`MediaFile { path }`, but the engine kept it silent: only device inputs
had a source. A streamer needs a music bed, a jingle or a sound effect
as an input with its own strip, routed like a microphone.

The constraints: no new dependency (so WAV is read here, and FLAC only
if a decoder already existed, which it does not: the workspace has a
FLAC encoder and a test-only partial decoder); no file I/O, allocation
or lock on the audio threads; any WAV rate converted with the existing
resampler; frozen ports left alone.

## Decision

**A file plays as a stream behind the device port.** The engine wraps
its device backend in an `AudioFileBackend`. A media file input's source
names a pseudo-endpoint, `openrecord-audio-file:<key>:<hash>`, read in
capture mode; the wrapper resolves and opens those endpoints and passes
everything else to the devices. The engine itself does not change: a
file runs through the sink's lock-free ring, the resampler, the channel
map, the trim, the sync offset, the strip and the meters, as a device
does. Files are not listed by `enumerate`, so they never show up in a
device picker, and every file endpoint reports the name "Audio file".

**The endpoint hides the path.** Endpoint identifiers reach logs and
metrics; paths are user data and must not. The identifier carries the
input's key and a 64-bit FNV-1a hash of the path. A new path is a new
endpoint, so the engine reopens the input on the new file through its
usual source switch.

**The engine learns the files through the engine port.** Two provided
methods are added to `AudioEnginePort`: `set_audio_files` (exactly the
files of the coming plans) and `restart_audio_file`. Their defaults do
nothing, so every other implementation is unchanged. The routing service
calls `set_audio_files(audio_files(document))` before every plan it
applies, and offers `restart_audio_file(input)`.

**Three parts, one real-time rule.**

- `wav` reads the RIFF/WAVE header: integer PCM in 8 (unsigned), 16, 24
  and 32 bits and IEEE float in 32 and 64 bits, from plain or extensible
  headers (24 valid bits in a 32-bit container read as 32-bit), 1 to 32
  channels, 8 to 384 kHz. Unknown chunks are skipped with their pad
  byte; a data size of 0, `0xFFFFFFFF` or past the end of the file reads
  the whole frames present. Compressed formats, RF64, RIFX, other depths
  and wrong block sizes are refused by name. Errors never carry a path,
  and no size the file declares decides an allocation.
- The reader thread reads ahead into a bounded ring (half a second, at
  least four 1024-frame chunks) of decoded `f32`, with a second ring of
  chunk headers tagged with a restart epoch. A looping file is read
  across its end without a break, so even a file shorter than a chunk
  loops seamlessly.
- The pacer plays the device thread: 10 ms packets at the file's rate,
  stamped from their position on the media clock, delivered once the
  clock has passed their end. It only reads the rings: no I/O, no lock,
  no allocation (`audio_file_rt` counts zero over 10,000 packets with
  loops and restarts). Frames the reader did not bring in time are
  silence and are counted.

**The end of a file is silence, not the end of the stream.** The engine
reopens a stream that ends, as it would a lost device; a file that does
not loop would then play again after the back-off. So the stream stays
open and silent until a restart. It ends only when reading fails, and
the engine's retries then reopen it.

**A restart drops what was read ahead.** It bumps the epoch; the reader
seeks to the first frame and tags what it reads next with the new
epoch, and the pacer discards older chunks. What the engine had already
buffered (its latency, 30 ms by default) still plays first.

**Pacing.** The running engine paces each file on its own thread. A
manual engine (offline renders, tests) leaves it to
`ManualDriver::pump_audio_files`, which waits for the reader, so an
offline render hears every frame.

**Loop.** A media file input has a loop setting,
`InputKind::MediaFile { path, looping }`, saved in the routing file and
presets from format version 7. Files of earlier versions read with every
media file looping: that is how the engine played them then (they were
silent before it played them at all). A changed setting reaches a file
already playing without reopening it.

## Options considered

1. **A file source inside the mixer** (a new kind of source runtime,
   pulled block by block). It has no clock of its own to correct, but it
   changes the real-time core every other source runs through, its
   anchoring, its sync offset and its tests, for a result the device
   path already gives. Rejected.
2. **The path in the endpoint identifier.** No registry to keep in step,
   but the path would reach logs and metrics. Rejected.
3. **The routing service handing files to the backend directly.** It
   would need the adapter or a new service dependency in the desktop's
   wiring; the engine port already reaches the engine. Rejected.
4. **Ending the stream at the end of a file.** The engine would take it
   for a lost device and reopen it, replaying the file. Rejected.

## Consequences

- A media file input is audible wherever its routing sends it, with its
  trim, sync offset, effects, fader, pan and meter.
- Each playing file costs two threads (reader and pacer) and half a
  second of decoded audio.
- An unreadable file behaves as an unplugged device: silence, and open
  attempts with the engine's back-off (0.25 s to 5 s), each logged
  without the path.

## Not done here

- A "restart when the scene becomes active" setting saved in the routing
  document.
- Calling `restart_audio_file` when a scene becomes active: no audio
  hook on scene activation exists yet, and scenes have no audio file
  source kind to link to a routing input.
- A way to add a media file input from the app, with a file picker.
- FLAC, MP3 and other compressed formats; RF64 files over 4 GiB.
- Listening on a real device. The threaded path is tested on the system
  clock only: a stream for 300 ms, and the engine playing a file into
  its master tap for two seconds.

## Verification

`cargo test -p openrecord-audio --test audio_file --test audio_file_rt`
and `cargo test -p openrecord-audio --lib files`; every file is
generated into a temporary folder and no device is opened. The offline
engine plays a 48 kHz file bit-exact through two loop seams, every
sample format unchanged, 1 kHz tones at 8, 22.05, 44.1 and 96 kHz
within 1 % of their level, mono and 5.1 on the stereo input, silence
after a file that does not loop with no reopen, a restart from frame 0,
the trim and the fader exactly, missing and non-WAV files silent and
retried, a file written later picked up, and a new path reopened.
`cargo test -p openrecord-application audio_files` and
`media_file_input` check the plan and the order of files and plans;
`cargo test -p openrecord-storage audio_routing` round-trips the loop
setting and reads version 6 files with every file looping.
