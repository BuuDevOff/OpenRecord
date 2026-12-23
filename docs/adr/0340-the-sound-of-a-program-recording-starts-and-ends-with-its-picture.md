# ADR-0340: The sound of a program recording starts and ends with its picture

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1m, 8.1f, 8.3 and 9.6c. Code in
  `crates/application/src/services/audio_lead.rs` (`AudioLead`),
  `program_output/record_branch.rs` (`RecordBranch`),
  `program_output.rs` (`Branches::ahead`,
  `ProgramPipeline::end_recording`, `RECORDING_SOUND_LIMIT`) and
  `replay_buffer.rs`. Tests in `program_output/audio_edges_tests.rs`,
  `program_output/record_branch/tests.rs` and
  `replay_buffer/store_tests.rs`.
- **Amends:** [ADR-0075](0075-sound-on-the-program-pipeline.md)
  section 2 (from which packet a recording takes its audio) and
  [ADR-0121](0121-replay-buffer-of-encoded-packets.md) decision 5 of its
  revision (audio pushed ahead of the window's keyframe).
- **Supersedes / superseded by:** none

## Context

A recording on the program pipeline starts at a keyframe and, while a
stream goes on, stops at the packet the fan-out had reached. The audio
and the video of one moment do not reach the fan-out together:

- a video encoder may hold frames (a lookahead, pictures in flight). The
  gate lets the audio of a frame go as soon as the frame is fed, so that
  audio comes out first. The fan-out dropped audio until the first
  keyframe had come: each frame held cost a frame of sound at the start
  of every track. A replay lost the same at the start of its window;
- the audio may instead be behind the video, by the mixer's latency and
  the packet being encoded. A stop while live cut it there.

Neither was counted or said.

## Decision

1. The fan-out keeps the recorded tracks' audio that plays after the
   newest video packet, whether or not a recording is attached: a
   keyframe may be in the encoder already when a recording or a replay
   joins, and its sound past the fan-out. A recording's first keyframe
   is followed by the kept audio that plays from it on, an encoder's
   first packet included when only its delay comes before the keyframe:
   the file has players skip that delay (Opus, 312 samples). Video that is
   not a keyframe lets go of the audio it passes, so what is kept is only
   the lead of the audio over the video.
2. At most **two seconds** and **512 packets** are kept per track. The
   deepest hardware lookahead, 32 frames, is 1.3 s at 24 fps; two seconds
   leave room for B-frames and a slow first picture. A track of 32-bit
   float 7.1 PCM then takes 3 MB, one of AAC 40 kB. An AAC, FLAC or PCM
   packet lasts 21 ms or more, so the number only bounds packets with
   broken times. Past the bound the oldest goes, and the report counts it
   (`audio_lost_at_start`).
3. A replay's audio waits the same way before it is stored, so it is
   always stored behind the video it plays with and never before the
   keyframe of its window. A save writes the audio still waiting too.
4. A recording stopped while a stream goes on takes no more pictures; its
   branch stays until each track has given a packet that plays at or
   after the end of its last picture, for at most **one second**
   (`RECORDING_SOUND_LIMIT`). The sound is about 70 ms behind with AAC,
   200 ms with FLAC, 370 ms at the engine's longest latency. Past the
   limit the recording ends with what it has, the log says so and the
   report counts the tracks (`audio_cut_short`); it is not marked failed.
   The stream is offered every packet as before and waits for nothing.

A recording alone needs nothing new at its end: the pipeline drains and
the gate cuts every track at the last picture (ADR-0022).

## Measured

Over the fake encoders, one packet per 10 ms block, 30 fps, samples at
48 kHz missing from a track:

| Frames held | Start, before | Start, now | End while live, before | End, now |
|---|---|---|---|---|
| 0 | 0 | 0 | 4000 | 0 |
| 1 | 1600 | 0 | 2400 | 0 |
| 5 | 8000 | 0 | none missing | 0 |

The start is the same alone and joining a stream. The end is with an
audio encoder that holds 10 blocks (100 ms); a video encoder that holds
frames hides part of that delay. The stop then took 28, 18 and 9 ms
against 9 ms before, with frames fed every 8 ms.

Not measured: the frames real encoders hold, and both losses with them.

## Options considered

- **Hold in the recording's branch only.** Misses the keyframe that was
  in the encoder when the recording joined; the measurement showed it.
- **Start at the keyframe asked for, not at one already on its way.** No
  audio to keep, but the recording starts later by what the encoder
  holds, and a recording that starts the pipeline still loses its sound.
- **Delay the audio of every output to the video.** One rule for all, but
  it holds the stream's audio back.
- **Fail a recording whose last sound did not come.** The picture is
  whole and the file is complete up to a moment of sound; a report and a
  log line say more than "incomplete".

## Consequences

- Each recorded audio packet is referenced once more, for as long as the
  video takes to come: nothing is copied.
- A stop while live returns after the sound has come rather than at once,
  and holds that canvas's outputs meanwhile. Other canvases have their
  own.
- With an encoder that holds frames, the sound of a recording stopped
  while live still runs past its last picture by as much: those packets
  were written before the stop.
- If the engine stops giving sound while live, a stop takes the whole
  second.
