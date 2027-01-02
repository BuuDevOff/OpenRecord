# ADR-0485: The mix of a stream opens with the stream

- **Status:** Proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff
- **Related:** ADR-0358 (its point 3 is replaced), ADR-0090 (its section 5,
  where a program that records opens the streamed mix too, is amended),
  ADR-0075 (sound on the program pipeline), ADR-0136 (stream mixes),
  ADR-0484 (the rings of a tap).
- **Code:** `crates/application/src/services/recording_audio/on_demand.rs`
  (`LateTracks`), `recording_audio.rs` (`TrackOpener`, `OpenedAudio`, the
  gate), `program_output.rs` (`prepare_stream_sound`, `attach_store`, the
  fan-out), `audio_encode_hub.rs` (`record_of`).
- **Tests:** `a_track_is_open_only_while_something_takes_it`,
  `a_stop_waits_for_no_track_that_is_not_open` and
  `a_mix_that_changed_layout_keeps_the_channels_its_encoder_takes` in
  `recording_audio.rs`; `what_an_encoder_announces_is_asked_of_one_encoder`
  in `audio_encode_hub.rs`;
  `a_stream_that_starts_during_a_recording_has_its_own_mix_from_then_on`
  and `a_refused_stream_leaves_a_recording_without_its_mix` in
  `program_output/shared_audio_tests.rs`;
  `a_stream_started_during_a_recording_has_its_sound_whole_and_in_step` in
  `apps/desktop/src/recording/sound_tests/mid_stream.rs`.
- **Supersedes / superseded by:** point 3 of the decision of ADR-0358.

## Context

A program that records also opened the mixes only a stream carries: for
each a tap of the audio engine with its rings, an encoder and a thread.
Since ADR-0358 the encoder rested while nothing took its packets, but all
of it stayed open and the tap's blocks were still made and thrown away.
ADR-0358 refused to open them later because the stream's layout announces
the encoder's configuration record, which the program gives its outputs
before any stream exists.

## Decision

1. In a program with recorded tracks, the tracks only a stream carries are
   opened (tap, encoder, thread) when something takes them, and closed when
   nothing does any more. What takes them is a stream, or a delay that holds
   the packet store. The replay buffer and the clips read recorded tracks
   and do not count, as before.
2. What their encoders announce (configuration record, delay) is known
   before they are open: the hub of the shared encoders remembers it for
   each backend and settings. When no encoder with these settings was
   opened yet, one is opened, asked and let go of. An encoder that
   announces something else when it opens for good is refused.
3. Go Live opens them before anything else of it: before the encoder's rate
   changes, before the destinations connect and before the keyframe the
   stream starts on. The sound of that first picture is then in the encoder
   already. If they do not open the stream does not start, says so, and the
   recording goes on as it was.
4. A delay that begins to hold the store while a program runs has them
   opened by a thread of its own, asked for by the gate at its next block
   of sound (10 ms): the gate waits for no opening, so a recorded track is
   never held up by one that is not recorded. A program that starts while a
   delay holds the store opens them as it starts.
5. Each opening is a stream of its own in the hub, so that a stream that
   follows another never joins an encoder that is ending.
6. A stop waits for no track that is not open, and one that would join
   after the picture ended is let go of.
7. A mix whose layout changed since the program started is fitted to the
   layout announced: channels both have stay, missing ones are silent, as
   an open tap does.

A program without a recorded track (Go Live alone) opens its tracks when
it starts, as before.

## Consequences

- A recording without a stream has one tap, one audio encoder and one
  thread less for each such mix. The figures are in
  `docs/benchmarks/obs-2027-01-01-mem/report.md`.
- Go Live during a recording takes the time an AAC encoder needs to open
  (2 ms once the process has opened one), on the thread that starts the
  stream.
- The engine's latency, the wait of the gate and the end of a recording are
  unchanged.
- A mix deleted from the routing during the recording can no longer be
  streamed by it: Go Live says that the sound did not open. Before, such a
  stream went out silent.

## Alternatives considered

- **The configuration record computed from the settings.** True of AAC-LC,
  but it would have to be kept true of every encoder of every system.
- **The record of the first recorded track.** The same two bytes today for
  two stereo AAC tracks, and nothing when the recorded tracks are in
  another codec or layout.
- **Opened by the gate itself.** An encoder that is slow to open would hold
  the sound of the recording.
- **Kept open once a stream used them.** Simpler by a few lines, and a
  recording that goes on for hours after a short stream would keep what
  this gives back.
