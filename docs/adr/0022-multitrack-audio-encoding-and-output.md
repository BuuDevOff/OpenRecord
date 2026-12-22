# ADR-0022: Multitrack audio encoding and output

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1k, 6.1l, 6.1m, 6.1n, 6.1r, 6.1s and 6.1w
  (6.1t, editor compatibility, is not done). Port in
  `crates/application/src/ports/encoding.rs` (`AudioEncoder`) and
  `crates/application/src/ports/muxing.rs` (`TrackConfig::Audio`);
  services in `crates/application/src/services/audio_encode_hub.rs`,
  `recording_audio.rs`, `multitrack_mux.rs` and `recording.rs`; encoder
  in `crates/audio-codecs`; writer in
  `crates/muxing/src/fmp4_multitrack.rs` and `audio_entry.rs`. Builds on
  [ADR-0005](0005-encoder-abstraction.md) (encoder port),
  [ADR-0007](0007-media-clock-and-encode-loop.md) (media clock, encode
  loop), [ADR-0010](0010-fragmented-mp4-muxer.md) (fragmented MP4),
  [ADR-0012](0012-constant-rate-canvas-and-truncation-recovery.md)
  (canvas grid, truncation recovery),
  [ADR-0013](0013-durable-checkpoints-and-recovery-journal.md) (journal),
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (engine and
  taps), [ADR-0020](0020-audio-video-sync-and-drift-correction.md)
  (audio on the media clock) and
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (routing
  document, recorded tracks).
- **Supersedes / superseded by:** none. Amends ADR-0010: the muxer also
  writes files with several tracks; a file with exactly one video track
  is still written by the ADR-0010 writer, byte for byte as before.
- **Amended by:** ADR-0053 (H.264 and HEVC next to audio in the track
  table).

## Context

The routing document (ADR-0021) names the tracks a recording keeps
(`Routes::recording`), each with a codec and a bitrate
(`TrackEncoding`, AAC-LC at 160 kbit/s by default), a layout, a name and
a language. The engine delivers each track through a tap: 480-frame
blocks of 32-bit float at 48 kHz, stamped on the media clock with their
capture time (ADR-0020). Until now a recording held one video track.

Forces:

- **One file, every track, in sync to the sample.** Editors (the point
  of separate tracks) line tracks up by their start. Every audio track
  must start with the first video frame and end with the last one, also
  for readers that ignore edit lists.
- **Per-track settings, shared work.** Each track has its own encoder
  settings (6.1l). Outputs that need the same audio with the same
  settings (a recording and a live destination, two destinations) must
  not encode it twice (6.1m).
- **Recovery.** A crash must keep every track up to the last durable
  fragment, with the journal and the scan of ADR-0013 unchanged (6.1r).
- **No downloads, no new native toolchains.** An AAC encoder must come
  with the operating system or as a Cargo crate. AAC is the codec
  editors import from MP4.
- **Real time.** Encoders never run on the mixer thread; a slow encoder
  must not stall the engine, a slow video pipeline must not lose audio.
- **Layers** (ADR-0002): the application sees ports only; the Windows
  encoder lives in an adapter crate.

## Decision

### Audio encoder port

`AudioEncoder` gains `delay_samples()` (default 0): the encoder's
priming. The timing contract, documented on the trait: the packet that
starts with input sample `k × frame` of a stream whose first input
sample is at `t0` is stamped `t0 − delay + k × frame`. The muxer turns
the delay into an edit list (below), so the first input sample is
presented at `t0`.

### Media Foundation AAC-LC (`openrecord-audio-codecs`)

`MfAacEncoder` (backend `windows.mf.aac`) drives the Windows AAC encoder
MFT: 16-bit PCM in at 44.1 or 48 kHz with 1, 2 or 6 channels, raw AAC-LC
out, one 1024-sample frame per output sample, at 12,000, 16,000, 20,000
or 24,000 bytes per second (96 to 192 kbit/s; six times that for 5.1).
`validate_aac` refuses anything else, including 7.1, which the encoder
does not take.

- Input goes through `pcm::PcmTimeline`: frames become one gap-free
  interleaved `i16` stream; a gap before a frame is filled with silence
  (up to 10 s), an overlap is dropped, clipping saturates and is
  counted. Packets are stamped from the sample count, as the contract
  above says.
- The `AudioSpecificConfig` comes from `MF_MT_USER_DATA` of the output
  type (after its 12-byte `HEAACWAVEINFO` tail) and goes into the
  container's `esds`.
- **Delay measured, not assumed.** When an encoder opens, a noise burst
  is encoded, decoded with the system AAC decoder (`MfAacDecoder`, also
  public for tests) and cross-correlated with the input; the result is
  cached per format. On this machine it is **0 samples** for mono,
  stereo and 5.1: 48,000 input samples give 47 packets and the decoder
  returns 47 × 1024 = 48,128 samples, the first frame fading in (the
  first decoded sample above 0.01 of a full-scale input is number 474)
  instead of being preceded by priming. Encoders that prime (other AAC
  implementations, Opus) are still handled by the edit list.
- The transforms live in the multithreaded apartment: each `MfRuntime`
  holds a `CoIncrementMTAUsage` cookie and a Media Foundation start-up,
  and every call joins the calling thread to the MTA first. Unsafe code
  stays in the Windows module with a `// SAFETY:` comment per block.
- `AudioCodecRegistry` implements `EncodingPort` for audio. Off
  Windows, and on Windows when the AAC encoder MFT cannot be created, it
  reports no backend and opens fail with `UnsupportedConfig`. But
  `mfplat.dll` is a **load-time import** of every executable that links
  this crate (`llvm-readobj --coff-imports` on the round-trip test
  executable lists it next to `ole32.dll` and `combase.dll`, with no
  delay-load imports): on a Windows edition without Media Foundation (N
  editions without the Media Feature Pack) such a process would not
  start at all. Loading Media Foundation lazily is needed before the
  desktop application links this crate; not verified on an N edition.
- **Opus is deferred**: no encoder ships with Windows, the reference
  library is C (a native build), and Opus in MP4 is not what editors
  import (not verified per editor).

### Per-track settings

`AudioRecordingPlan::from_routing` turns a validated routing document
into one `AudioTrackPlan` per entry of `Routes::recording`, in that
order: the engine tap of the track (`TapId::Track`), its name, its
ISO 639-2 language, its channel count (from the track layout), its codec
and bitrate (from `TrackEncoding`), 48 kHz, 1024 samples a packet. The
default playback track is the default track of the file; without one,
the first. A plan holds 1 to 32 tracks and at most one default.

### Shared encoded packets: `AudioEncodeHub`

The hub runs one encoder per `AudioStreamKey` (source, backend, codec,
rate, channels, bitrate): one encode-loop thread and one fan-out thread
per key. Every subscriber receives the same `Bytes` packets, which are
reference-counted, never copied.

- `Delivery::Reliable` (recordings): every packet; while the
  subscriber's queue is full, the stream waits for it.
- `Delivery::Lossy` (live destinations): a packet that does not fit is
  dropped for that subscriber only and counted.
- A late subscriber gets the packets from then on; AAC packets are
  independent, so it can start anywhere. The encoder stops when its
  input closes or when its last subscriber leaves.
- The key's `source` decides what "the same audio" is. A live output
  keys on the engine tap it reads. A recording keys on its own trimmed
  track (`recording-<id>-track-<n>`), because that stream starts and
  ends with the recording's video: it is shared only with outputs that
  have exactly that timeline. No live output feeds from the hub yet
  (streaming audio is not wired), so in practice a recording's tracks
  are not shared today; the sharing itself is tested in the hub.

### Sample-accurate start and end: the audio gate

The video encode session is wrapped in an `OriginProbe`. On the video
encode thread it publishes, in engine samples, the time of the first
frame fed to the encoder (the origin `T0`), the end of the newest frame
fed (progress) and, when the encoder is flushed, the end of the last
frame (`E`, its time plus one frame). It publishes through three atomics
and a one-slot wake channel, so the video thread never waits for the
gate and nothing queues up.

One **gate thread** per recording reads every track's tap and:

1. holds blocks until `T0` is known;
2. drops what precedes `T0` and cuts the block that contains it at the
   exact sample;
3. forwards audio only as far as the video's progress, so that it can
   still be cut at `E`;
4. at `E`, cuts the block that contains it at the exact sample, closes
   the track's encoder input and drops the rest;
5. if the audio has not reached `E` within 2 s of the end
   (`end_grace`), closes the tracks where they are; if the video stops
   without an end (encoder failure, cancellation), closes them where
   they are and reports it.

The canvas puts every video frame on a 30 fps grid (ADR-0012), so `T0`
and `E` are whole multiples of 1600 samples and every track forwards
exactly `E − T0` samples. The hold is bounded (`hold_blocks`, 1000
blocks, 10 s, per track): beyond it, before `T0`, the oldest block is
dropped (`blocks_dropped_waiting`); after `T0`, the oldest block is
forwarded ahead of the video (`blocks_forwarded_early`), giving up the
exact end rather than losing audio. Both are reported per track.

### Multitrack fragmented MP4 (`Fmp4MultitrackWriter`)

`Muxer::open` keeps the ADR-0010 writer for exactly one video track and
uses the multitrack writer for anything else: at most one video track,
first, and up to 32 AAC tracks (`MAX_TRACKS` = 33).

- **Layout.** Track 1 is the video, then the audio tracks in plan
  order. Each fragment is cut on the first track (the *lead*) as
  ADR-0010 cuts it: at a keyframe or at the maximum fragment duration.
  A `moof` holds one `traf` per track that has samples in it, in track
  order, and the `mdat` holds their samples in the same order. An audio
  sample joins a fragment when it starts before the fragment's end and
  its successor is known, so every duration is exact; `finish` writes
  the rest, the last audio packet lasting one frame (1024 samples).
- **Timing.** All tracks share one origin `O`, the decode time of the
  lead's first packet. Video media time is `dts − O`; audio media time
  is `dts − (O − priming)`, and an edit list starts presentation
  `priming` samples into the media (no `edts` when the priming is 0).
  An audio packet stamped `t` is therefore presented at `t − O`. Audio
  that would start before media time 0 is dropped and counted; audio
  that starts late begins with a later `tfdt`. Packets of other tracks
  that arrive before the lead's first one wait for it (at most 65,536).
- **Audio boxes.** `mp4a` sample entry with an `esds` (object type
  0x40, stream type 0x15, buffer size 768 bytes per channel, the
  bitrates, the `AudioSpecificConfig`); `smhd`; `hdlr` `soun` named
  after the track; the track language packed in `mdhd` (an invalid code
  becomes `und`); `trex` defaults of 1024-sample sync samples.
- **Track selection.** Audio tracks share alternate group 1: players
  offer them as alternatives. The default track is enabled (`tkhd`
  flags 0x7), the others are in the movie and preview but not enabled
  (0x6). As far as we know this is the convention of FFmpeg's MP4
  muxer, which tools read as "default" and "not default"; that was not
  checked against FFmpeg's source here, and the behaviour of editors
  with disabled tracks is not verified (6.1t).

### Recording

`Recording::start_with_audio(plan, Some(RecordingAudio { plan, engine,
hub }), …)` opens one engine tap and one hub subscription per track,
checks that each tap's rate and channel count match the track's
encoder, adds one `TrackConfig::Audio` per track (with the encoder's
`AudioSpecificConfig` and delay), and runs the canvas, the probed video
encode loop, the gate and a **multitrack mux loop**. The mux loop
selects over every track's packet queue, writes packets as they arrive,
applies the same durability policy and journal as the ADR-0013 loop and
finishes the file when every stream has closed. `Recording::start` is
unchanged and records video only. Stopping follows the ADR-0007 order;
the gate closes the audio once the video has flushed. `RecordingReport`
gains `audio`: the gate's origin, end and exit, and per track what was
forwarded, trimmed, dropped or forwarded early, the packets produced
and the encode loop's report. The recording is healthy only if every
track reached the video's end (a track closed by the grace period or by
its tap is not), or there was no video at all, and every audio encode
loop closed with its input.

### Recovery

The journal's checkpoints count the samples and bytes of every track
(`MuxSummary`). `scan_fragmented_mp4` already counts the samples of
every `traf` and reads its duration from the first track, the video, so
it needs no change: a file cut anywhere keeps whole fragments, each
with every track that had samples in it.

### Container limits and supported codecs

| Item | Supported | Not supported |
|---|---|---|
| Container | fragmented MP4 (`Container::FMp4`) | MP4 with a single `moov`, MKV, MOV, WebM (6.1k remains open for them) |
| Tracks | 1 video (AV1) + 1 to 32 audio (plan and writer); the engine opens at most `max_taps` taps, 16 by default, so a recording with more than 16 tracks fails to start unless the engine is configured for more | more than 32 audio tracks; audio-only recordings through `Recording` (the writer accepts them) |
| Audio codec | AAC-LC through Media Foundation (Windows) | Opus; any AAC encoder on Linux or macOS |
| Channels | 1, 2, 6 (5.1) | 7.1 and other counts: the encoder refuses them, so a routing track with 8 channels makes the recording fail to start |
| Rates | 48 kHz (the engine rate); the encoder also takes 44.1 kHz | others |
| Bitrates | 96, 128, 160, 192 kbit/s for mono and stereo; 576, 768, 960, 1152 for 5.1 | others are refused when the recording starts (the routing document does not check them) |

## Options considered

### AAC from FFmpeg, FDK AAC or a Rust crate

- FFmpeg's encoder or FDK AAC would need native libraries downloaded or
  built (not allowed here) and bring their own licence terms (LGPL or
  GPL; the FDK AAC licence is not an open-source licence by the OSI's
  list).
- No pure-Rust AAC-LC encoder crate was found that looked maintained
  enough to rely on; this was not evaluated in depth.
- Media Foundation ships with Windows, needs no download, and its
  decoder lets the tests check the output. Its limits (bitrate list, no
  7.1, absent on N editions, where it currently stops the process from
  starting) are documented above.

### Trim with edit lists only

Start every audio track when the recording starts and describe the
offset to the video with edit lists. Rejected: readers that ignore edit
lists (several editors, by reputation; not verified) would shift the
audio, and fragmented MP4 cannot describe a sample-accurate end without
rewriting the `moov`. The gate costs a thread and a bounded buffer.

### Forward audio freely and cut at the stop

The end of the video is known only when the video encoder flushes; by
then audio forwarded without waiting may already be past it, by the
video pipeline's latency. Gating on the video's progress is what makes
the end exact.

### A queue of timeline events

The first version sent every probe event through an unbounded channel.
It broke the rule that no unbounded channel joins two pipeline stages
(`docs/architecture/threading.md`); a bounded one would make the video
thread wait for the gate. Atomics plus a one-slot wake carry the same
information and can neither grow nor block.

### Drop audio when the video lags

The first version dropped the oldest held block when the hold filled,
also after `T0`. A test with a debug build (video slower than real time)
lost the first seconds of every track that way. Forwarding early keeps
the audio and only costs the exact end, and is reported.

### One file per track, or interleaving by time

Separate files would not meet 6.1k. Interleaving all tracks by time with
a reorder window, instead of cutting fragments on the video, would make
fragment boundaries independent of keyframes and complicate recovery,
which relies on whole fragments.

## Consequences

- Recordings carry the routing's recorded tracks next to the video,
  each starting with the first frame and ending with the last, in one
  fragmented MP4 that the ADR-0013 recovery reads unchanged.
- The video-only path is untouched (same writer, same bytes, same mux
  loop).
- Per recording: one gate thread, and per audio track one encode thread
  and one fan-out thread (13 threads for six tracks; see
  `docs/architecture/threading.md`). AAC encoding of six stereo tracks
  costs about 3.4 % of one core (`docs/benchmarks.md`).
- Memory: the gate holds up to `hold_blocks` blocks per track while the
  video catches up: about 3.8 MB per stereo track for the full 10 s;
  normally a few blocks.
- **Not wired:** the UI (no control to choose tracks or settings), the
  desktop application (it records video only), streaming audio (no live
  output subscribes to the hub), microphone capture on this machine
  (never opened, by decision D8 of this work), and the Linux and macOS
  device backends and AAC encoders.

## Compliance and license notes

One dependency added to `openrecord-audio-codecs`: the `windows` crate
0.101 (already used by `openrecord-audio-devices` and
`openrecord-capture`; MIT or Apache-2.0), on Windows only,
with the features `Win32_Foundation`, `Win32_Media_MediaFoundation` and
`Win32_System_Com`; plus `async-trait`, `bytes` and `tracing`, already
workspace dependencies. `cargo deny check` passed ("advisories ok, bans
ok, licenses ok, sources ok"). The AAC encoder is the operating
system's; nothing is redistributed and nothing was downloaded. The
committed fixture (13,156 bytes) is synthetic: tones and a generated
pattern, no screen content and no capture.

## Verification

Windows 11 Pro 10.0.26300, rustc 1.100.1, AMD Ryzen 7 7800X3D. Exact
command outputs are in the work report; the main results:

- `cargo test -p openrecord-muxing`: the multitrack writer against
  hand-built boxes (traf order and data offsets, durations, init
  segment, cuts on the lead, audio-only files, dropped and late audio,
  invalid layouts), and a single-video file identical to the ADR-0010
  writer's.
- `cargo test -p openrecord-audio-codecs`: `AudioSpecificConfig` and
  PCM timeline units; on Windows, encode → decode round trips for mono
  at 96, stereo at 160 and 5.1 at 768 kbit/s (contiguous timestamps,
  decoded length = packets × 1024, each channel's tone at least 30 dB
  above the others, a burst found within one sample of its place),
  bitrate scaling (96 kbit/s gave 12,310 bytes/s and 192 kbit/s 24,295
  on a test signal), clipping, gaps and use from another thread.
- `cargo test -p openrecord-application`: the hub (packets shared by
  pointer, lossy drops, stop when the last subscriber leaves), the
  multitrack mux loop (journal records, write error, cancellation), the
  gate (cut to the sample at both ends, never ahead of the video,
  hold-limit drops and early forwarding, video without frames or without
  an end, cancellation while blocked), the probe and the routing plan.
- `tests/tests/av_multitrack_pipeline.rs`, every platform (run here on
  Windows): the real engine with its threads on the fake device backend
  (six synthetic endpoints, a tone each and a click every 100 ms of
  device time), the default routing document plus five loopback inputs,
  45 frames of paced video, a PCM test encoder framed like AAC with
  1024 samples of priming. Every track spans the video exactly (72,000
  samples), carries its own tone 61.5 to 61.6 dB above the others, and
  every click is within 1.6 samples of its capture time on the video's
  timeline (eleven runs, ten of them while another recording test ran
  alongside; the test holds the ADR-0020 tolerance of 1 ms, 48 samples,
  and judges clicks only when the engine reports no overrun, underrun,
  gap or resync, printing a SKIPPED line otherwise). The pipeline drains
  in about 10.5 s after stop in a debug build, which converts video
  slower than real time. The journal's final record equals the summary, the scan
  reads the whole file, and a cut at two thirds keeps whole fragments
  with all seven tracks. The same through Media Foundation AAC, decoded
  back: 57.5 to 60.3 dB isolation.
- The same file in a live run (ignored test, release build, at commit
  5f470a2): the primary display through Windows.Graphics.Capture,
  Desktop Audio through WASAPI loopback of the default render endpoint,
  five tone tracks, 5 s: 147 video frames (6 captured, 141 repeats of a
  still screen), six tracks of 232 packets spanning the video exactly,
  tone tracks 59.3 to 61.3 dB isolated, 11 fragments of which a cut at
  two thirds keeps 7, the pipeline drained 0.42 s after stop. Nothing was
  playing, so Desktop Audio recorded silence. No capture endpoint was
  opened and no audio setting changed. That run left the file in
  `target/`; the test now deletes the file and its journal when it ends,
  also after a failed check, so a live run keeps nothing it captured.
- `tests/tests/six_track_mf_local.rs` writes the committed fixture
  `tests/fixtures/audio/six_track_av1_aac.mp4` (AV1 64×36, three frames,
  six mono AAC tracks at 96 kbit/s, 0.1 s, 13,156 bytes; the smallest
  bitrate the encoder takes sets the size) and checks each decoded track
  (tone, isolation, timing). `tests/tests/multitrack_fixture.rs` reads it
  everywhere and, where ffprobe exists, expects seven streams (AV1 and
  six AAC at 48 kHz, one channel, frames decoded) and an error-free
  `ffmpeg -map 0:a -f null` decode; `OPENRECORD_REQUIRE_FFPROBE=1`, set
  on the Linux CI runner, makes that mandatory.
- AAC encode cost: `docs/benchmarks.md`.

### Not verified

- **ffprobe and ffmpeg on the fixture**: not installed on this machine;
  the check runs on the Ubuntu CI runner, whose result was not observed
  (nothing was pushed).
- **Editors and players** (DaVinci Resolve, Adobe Premiere Pro, VLC):
  6.1t is open, including how they treat the non-default tracks.
- **Linux and macOS**: the portable pipeline test was run on Windows
  only; there is no AAC encoder there.
- Windows N editions, other CPUs, a live run with audio playing, and
  microphones (never opened).

## References

- Microsoft, AAC Encoder:
  <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder>
- Microsoft, AAC Decoder:
  <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-decoder>
- Microsoft, Basic MFT Processing Model:
  <https://learn.microsoft.com/en-us/windows/win32/medfound/basic-mft-processing-model>
- ISO/IEC 14496-12 (ISO base media file format: `tkhd`, `elst`, `mdhd`,
  `smhd`, `trex`, `traf`), ISO/IEC 14496-14 (MP4 file format: `esds`),
  ISO/IEC 14496-1 (descriptors) and ISO/IEC 14496-3
  (`AudioSpecificConfig`): the box and descriptor layouts follow their
  published structure; the standards themselves were not read during
  this work.
