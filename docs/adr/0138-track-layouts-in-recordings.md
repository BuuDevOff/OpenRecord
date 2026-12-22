# ADR-0138: Track layouts in recordings

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1f (mono, stereo and multichannel configuration
  per track) and 6.1k (multitrack audio in one file). Code in
  `crates/application/src/services/recording_audio.rs`
  (`AudioRecordingPlan::validate`, `check_encodable`) and
  `crates/application/src/services/recording_audio/track_layouts.rs`
  (`AudioRoutingService::set_track_layout`, `recording_issues`). Tests in
  those files, in `crates/muxing/tests/multitrack_layouts.rs` and in
  `tests/tests/multitrack_layouts_recording.rs`. Builds on
  [ADR-0022](0022-multitrack-audio-encoding-and-output.md) (recorded
  tracks, the gate, the multitrack writers) and
  [ADR-0081](0081-channel-layout-per-output-track.md) (layouts and
  bitrates the AAC encoder takes, `encoding_issues`,
  `set_track_layout_command`).
- **Supersedes / superseded by:** none.

## Context

ADR-0081 put the encoder's limits in the routing domain and made a
layout change one undoable command, but left two questions to the
application:

- **When is a track the encoder refuses refused?** A routing with a 7.1
  recorded track, or a bitrate that does not suit a track's layout, is
  valid and runs. Until now a recording of it got as far as opening the
  encoders before failing.
- **What happens to a recording that is running when a track's layout
  changes?** A track in a file has one channel count from its first
  packet to its last: its encoder is opened for it and its container
  entry declares it. The engine's taps already keep the layout they
  opened with (`AudioTapStream`): when the node's layout changes, extra
  channels are dropped and missing ones are silent.

6.1k also asked whether several tracks of different layouts survive
every container, which no test had read back: the existing playback
checks wrote mono tracks only.

## Decision

### A recorded track's layout is fixed when the recording starts

`AudioRecordingPlan::from_routing` reads each recorded track's layout
once, when Record starts. It sets the track's channel count in the
encoder and in the file for the whole recording, split files included
(they share the encoders). A layout changed while the recording runs is
applied to the engine at once (monitoring, meters and streaming hear
it) and reaches the next recording; the running recording's tap keeps
its layout, so its encoder and its container entry never see another
channel count.

### The plan refuses what the encoder would refuse

`AudioRecordingPlan::validate` checks every AAC track against the
encoder's limits of ADR-0081 (`check_encodable`): a channel count that
is not mono, stereo or 5.1, or a bitrate the encoder does not take for
it, fails with a message that names the track and, for a bitrate, lists
the ones it takes. `Recording::start` and the program pipeline validate
the plan before anything opens, so the capture, the encoders, the taps
and the muxer stay closed. Tracks in other codecs are left to their
encoder.

The check is on the plan, not on the routing document: a plan reaches
the recording without its document, and the desktop drops the recorded
tracks from the plan of a program that only streams (`program_audio`).
A 7.1 recorded track therefore refuses the recorded tracks but not a
stream of the Master mix on its own pipeline. Where Record and Go Live
share one pipeline (ADR-0090) the plan holds both, and both are refused.

The desktop (`apps/desktop/src/sound.rs`) validates each plan on the
tracks its caller keeps: Record and the shared program validate every
track, a program that only streams validates its streamed mix alone.
On this error the desktop records without sound with its note "the
routing is not valid"; it does not yet show the track or the reason.

### The routing service says so before Record

`AudioRoutingService::recording_issues` returns `encoding_issues` of
the applied routing, for the editor to show next to the track. It is
separate from `issues`, which stay the draft's validation issues: a 7.1
track is a valid routing and an edit setting it is `Applied`.
`AudioRoutingService::set_track_layout` applies ADR-0081's command as
one undo step and adds no step when the layout does not change.

These two methods live in `recording_audio/track_layouts.rs` because
what they answer is whether a recording can start; they use the
service's public edit path only.

## Options considered

### Refuse in `from_routing`

The earliest point, with the routing's own issue texts. Rejected: the
desktop's Go Live without Record goes through `from_routing` too and
would lose its sound because of a recorded track it does not use.

### Restart a track's encoder when its layout changes

Close the track's encoder, open one for the new layout, and carry on in
the same file. Rejected: a container track cannot change its channel
count mid-file in a way editors read (MP4 sample entries and Matroska
track entries declare one), so it would need a new track or a new file;
and the gate would have to cut the change to the sample on every track
to keep them in step. A recording is a take; the next take gets the new
layout.

### Fold a changed node into the tap's layout

When a node's layout no longer matches its tap's, convert it with the
default matrices of ADR-0021 instead of dropping or zero-filling
channels. Not done here: it changes the mixer thread, which must stay
free of allocations (the matrices would be built off the thread and
handed in). It matters for one case, see Consequences.

## Consequences

- A recording never fails or corrupts a track because a layout changed
  while it ran, and a track the encoder cannot take is refused before
  anything opens, by name. In the desktop, that refusal currently means
  a recording without sound and a generic note (above).
- **Known limitation**: while a recording runs, the tap takes the first
  channels of the node's new layout. Where the new layout puts the
  signal elsewhere, that track records silence until the next recording.
  For example, a stereo track fed by a mono source, changed to 5.1, gets
  the source on its centre channel, and the stereo tap records front
  left and front right, which are silent. Folding in the tap (above)
  would fix it.
- The editor can show `recording_issues` and offer only the layouts and
  bitrates the codec takes (ADR-0081). There is still no layout picker
  in the UI, and nothing tells the user that a change made while
  recording applies to the next take.
- WebM recordings cannot have sound: WebM takes Opus and Vorbis only,
  and no Opus encoder ships with this build. `check_container` refuses
  AAC in WebM before anything opens (ADR-0070).

## Verification

Windows 11 Pro 10.0.26300, rustc 1.100.1, ffmpeg and ffprobe 9.1 on
`PATH`.

- `crates/application`, unit tests: a plan follows each track's layout
  (2, 1 and 6 channels at 160, 160 and 768 kbit/s); a 7.1 track and a
  100 kbit/s mono track are refused by name, and a plan reduced to the
  streamed mix still starts; the service sets a layout as one undo step
  that reaches the engine and the store and the next plan, adds no step
  for the current layout, reports a 7.1 track in `recording_issues` and
  not in `issues`, and refuses an unknown track without storing.
- `crates/muxing/tests/multitrack_layouts.rs`: rav1e AV1 with Media
  Foundation AAC mono (96 kbit/s), stereo (160) and 5.1 (768) in
  fragmented MP4, MP4, QuickTime and Matroska; in Matroska also FLAC 5.1,
  PCM stereo and Opus stereo (six audio tracks, four codecs); in WebM two
  synthetic Opus tracks, mono and stereo. ffprobe reads each track's
  codec, channels, rate, name, language and default flag; layouts are
  `mono`, `stereo` and `5.1` (`5.1(side)` for FLAC, none for PCM in
  Matroska, whose entry has no channel mask); ffmpeg decodes every audio
  stream without an error; every decoded channel holds its own tone at
  least 30 dB above the other tones of its track. AAC, FLAC or PCM next
  to Opus in WebM is refused before a byte is written.
- `tests/tests/multitrack_layouts_recording.rs`: the engine on the fake
  device backend, the routing service, Media Foundation AAC and the
  Matroska writer. Three tracks (stereo, mono, 5.1) span 1.5 s of video
  exactly (72,000 samples each); the 5.1 track is set to stereo after
  0.7 s; the file keeps 2, 1 and 6 channels (crate reader and ffprobe),
  the 5.1 track's front pair carries the 700 Hz tone at 0.25 before and
  after the change and its other four channels are silent (0.0000 at
  700 Hz). The next recording has 2, 1 and 2 channels, the third at
  160 kbit/s. A 7.1 track stops Record with "track Track 3 is 7.1, which
  AAC-LC cannot encode" before the capture, an encoder, a tap or the
  muxer opens.

### Not verified

- Linux and macOS: the non-Windows path of the muxing test (AAC from
  ffmpeg's encoder) was not compiled or run here.
- Editors and players other than ffmpeg (6.1t).
- The desktop's whole Record and Go Live flow with a 7.1 track: a unit
  test (`a_recorded_track_the_encoder_refuses_leaves_go_live_alone_its_sound`)
  checks the plans it builds (Record and the shared program refused, Go
  Live alone keeps the Master mix), not a recording or a stream.
- The program pipeline's refusal (`ProgramAudio::validate`) is read from
  the code, not tested with a 7.1 track.
