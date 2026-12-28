# ADR-0358: Less processor time, at rest and while recording

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13, 15; ADR-0017 and ADR-0030 (the context guard,
  the program preview), ADR-0089 and ADR-0121 (packet store, replay
  buffer), ADR-0090 (Record and Go Live share a pipeline), ADR-0136
  (stream mixes).
- **Code:** `crates/gpu/src/d3d11/done.rs`, `preview.rs`, `context.rs`,
  `crates/application/src/services/program_preview.rs`,
  `recording_audio.rs` (`OnDemand`), `program_output.rs`,
  `packet_store/record.rs`, `crates/audio/src/config.rs`.
- **Tests:** the unit tests of those files; `tools/bench/compare`.
- **Supersedes / superseded by:** none.

## Context

Counted in processor cycles for each thread, the application used more of
the processor than OBS Studio for the same recording. Five things did
work that nobody needed:

- each preview asked the graphics driver again and again whether its
  picture was finished, for up to 2 ms, 30 times a second;
- the PC and the Mobile preview drew at moments of their own, and the
  window was drawn again for each;
- a recording also encoded the streaming mix, live or not;
- the packet store's checksum took one byte at a time;
- the sound's taps were read every 5 ms for blocks of 10 ms.

## Decision

1. A preview's commands are sent with `ID3D11DeviceContext3::Flush1`,
   which sets an event when the card has finished them. A read that has to
   wait sleeps on that event. It looks at the device every 50 ms all the
   same, and gives up after 2 s as before. Without that interface, or when
   the event comes before the picture can be mapped, it tries again every
   0.2 ms.
2. Every preview takes its ticks from one clock of the process.
3. In a program that has recorded tracks, those only a stream carries are
   encoded while a stream is attached or a delay holds the packet store. Otherwise their blocks are left out
   before the encoder, which goes over the hole as it does over a
   computer's sleep and keeps its packets at their place in time. It gets
   the first block, then one an hour, because it refuses a hole of more
   than a day. The replay buffer does not count: it saves recorded tracks.
4. The checksum takes sixteen bytes at a time from sixteen tables, made
   when the program is compiled. Its value does not change.
5. The taps are read every 10 ms.

## Options considered

- **Open the streaming mix's encoder when a stream starts.** Its
  configuration is in the headers of the stream, which the pipeline gives
  before the stream is attached.
- **Previews at fewer pictures a second.** It shows.
- **One capture for the previews and the recording.** Both capture the
  display today. It costs about half a percent of a core and changes how a
  recording is paced; left for later. Looked at again on 2026-12-28 and
  still left. A captured frame is a texture of one Direct3D device, and
  the two have a device each on purpose: the previews share theirs
  (ADR-0355) and a recording does not wait for their work. On a computer
  with two graphics cards the devices can be on different cards. One
  capture would need either one device for both, so that a preview holds
  the lock the encoder needs and a lost device stops both, or textures
  shared between devices with a keyed mutex, and a copy between cards. A
  capture is also opened at its reader's frame rate, so a preview would
  have to read the recording's, and hand over when one starts or stops
  before the other.

## Consequences

- A stream that starts during a recording gets its sound from the moment
  it is attached; the hole before it is silence of at most ten seconds, or
  jumped over.
- The tables of the checksum take 16 KiB.

## Not done

- Measured on one computer, with an NVIDIA card and without sound.
