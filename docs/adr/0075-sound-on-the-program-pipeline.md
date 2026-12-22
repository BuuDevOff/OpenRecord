# ADR-0075: Sound on the program pipeline

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.4b (audio in the stream), 9.6c (Record and Go
  Live on one capture and one encoder); ADR-0022 (recording audio: the
  origin probe and the audio gate), ADR-0051 (packet framing), ADR-0072
  (the program pipeline shared by Go Live and a recording), ADR-0074
  (audio in the app).
- **Code:** `crates/application/src/services/program_output.rs`
  (`ProgramAudio`, `ProgramSound`, `ProgramPipeline::start_with_audio`,
  the fan-out), `crates/application/src/services/recording_audio.rs`
  (`OpenedAudio`, `AudioRuntime`, `AudioRecordingPlan::add_stream`),
  `apps/desktop/src/sound.rs` (`AppAudio::program_audio`),
  `apps/desktop/src/recording/windows.rs` (`WindowsProgram`).
- **Supersedes / superseded by:** none.
- **Amended by:** ADR-0090 (if accepted, section 5: Record and Go Live
  share one encoder on the program pipeline); ADR-0340 (if accepted,
  section 2: from which packet a recording takes its audio, and up to
  which when it stops while live).

## Context

The program pipeline of ADR-0072 captured, composed and encoded video
only: Go Live streamed no sound, and a recording on that pipeline would
have had none either, so the app's Record kept its own pipeline, with
the routed audio tracks of ADR-0074. The pieces for sound already
existed: an engine tap per routed mix, the gate that trims a tap to the
video's timeline (ADR-0022), the shared encoder hub, the multitrack
muxer, and an RTMP client that carries AAC (TASK 9.6b).

## Decision

### 1. The pipeline encodes every audio track once

`ProgramPipeline::start_with_audio` takes a `ProgramAudio`: the tracks
to encode with the engine and the hub, how many of the first tracks a
recording holds, and which track the stream carries. The opening and
running of the tracks is shared with `Recording` (`OpenedAudio`,
`AudioRuntime`): one tap per track, a key per track for the hub, the
gate behind the origin probe, which now always wraps the encoder so the
gate learns where the video starts and ends. `ProgramPipeline::start`
keeps its signature and has no sound.

### 2. The fan-out carries audio to each output

The fan-out thread waits on the video packets, every audio track and
the cancel signal at once, and ends when all of them have closed:

- the streamed track goes to the stream as its audio track 0
  (`StreamPacket::audio`); a destination's lane drops audio that comes
  before its first keyframe, as it drops video;
- the recorded tracks go to the recording's muxer from the recording's
  first keyframe on, rebased to its video's origin; earlier packets are
  counted as `audio_before_start`.

A recording opens one container track per recorded audio track and the
multitrack muxer; the stream's layout declares the streamed track. The
pipeline is healthy only when its audio is.

### 3. What the stream carries

`AudioRecordingPlan::add_stream` reads the routing's streaming mix:

- a recorded track: streamed as it is;
- a bus (the default routing streams the Master bus) or a track that is
  not recorded: a track of its own, after the recorded ones, AAC at
  160 kbps, encoded only while the pipeline runs and never written to a
  file;
- no streaming mix, a mix of more than two channels or no room left:
  the default track, when it is mono or stereo; otherwise no sound.

Per-destination mixes (`destination_mixes`) are not streamed yet: every
destination gets the same track.

### 4. In the app

`WindowsProgram` opens the program audio of the application's engine
(`AppAudio::program_audio`, waiting up to five seconds for the engine):
the streamed mix alone, as long as Record has a pipeline of its own
(section 5). The recorded tracks would cost an engine tap and an AAC
encoder each for nothing, and the engine has room for 16 taps in all,
which a recording's tracks and the program's would exceed past eight
tracks. It
and stamps the pipeline on the engine's clock instead of a clock of its
own, so the stream's sound and picture share one timeline. When the
engine is not running or the pipeline refuses the tracks, it starts
again without sound and says why in the log, as Record does.

### 5. Record stays on its own pipeline for now

The owner chose (2026-12-21) that Record and Go Live together use the
stream's encoder, as OBS's "same as stream". Moving Record onto the
program pipeline needs one more piece first: the output that starts the
pipeline picks its rate control (ADR-0072, section 4), so a stream that
joins a recording would get the recording's constant quality with no
bitrate bound. Record moves once a joining stream can switch the
encoder to its bitrate.

## Consequences

- Go Live streams the routed sound with the picture.
- A recording on the program pipeline (application tests) holds every
  recorded track, cut to its video.
- Recording and streaming at the same time still cost two captures and
  two encoders in the app (section 5).
- In the app, Go Live runs one engine tap and one AAC encoder for its
  sound, beside the recording's own when Record runs too.

## Verification

- `crates/application/src/services/program_output/tests.rs`, over fake
  ports with an engine whose taps the test feeds and an encoder that
  makes one packet per block: a recording alone holds two tracks cut to
  its video's two seconds, every sample from zero to the end without a
  gap; a stream carries its track from within its first frame to the
  video's end; a recording joining a stream starts its audio within one
  block of its first keyframe, on its video's timeline. Six runs of the
  pipeline tests at once passed.
- `crates/application/src/services/recording_audio.rs`:
  `the_streamed_mix_is_a_recorded_track_or_one_of_its_own`.
- `apps/desktop/src/recording/sound_tests.rs`
  (`go_live_encodes_the_master_mix_alone_beside_a_recording_with_its_tracks`):
  the app's audio engine on simulated devices, the routing read from a
  saved `audio-routing.json`, Media Foundation AAC: the program opens
  the Master bus alone and, while a recording runs with its six tracks
  on the same engine, encodes 132 AAC packets of it, 134,400 samples
  from media time 24,000 (the engine's clock, not zero) to the
  picture's last frame; the recording keeps every track to its end.
- Not verified: a stream with sound from the app's window to a real
  platform or a local server (it needs the engine's devices, so the
  owner runs it), and the sound's sync heard on a platform.
