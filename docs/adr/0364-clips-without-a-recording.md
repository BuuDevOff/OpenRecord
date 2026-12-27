# ADR-0364: Clips without a recording or a stream

- **Status:** Proposed
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.1, 18.2a and 18.2b; ADR-0072 and ADR-0090 (one
  pipeline for the recording and the stream), ADR-0121 (the replay buffer),
  ADR-0248 (shortcuts in the background), ADR-0276 (one pipeline per canvas).
- **Code:** `crates/application/src/services/program_output/clipping.rs`,
  `crates/application/src/services/clip_keeper.rs`, `game_picture.rs`,
  `program_canvas/game.rs`, `replay_buffer.rs` (`ReplayClip::keeping`, `last`),
  `crates/platform/src/clip_notice.rs`.
- **Supersedes / superseded by:** decision 7 of ADR-0121, "`set_replay` never
  starts or keeps a pipeline on its own", for the mode below only. The rest
  of ADR-0121 stands.

## Context

The replay buffer fills only while a recording or a stream runs, and only a
button saves it. The owner asked for clips as players know them: play, press
one key, keep what just happened. That needs a key that works while a game
is in front, and a buffer that fills with no recording and no stream.

## Decision

1. **Save clip is a shortcut, F8 by default.** It does what Replay does.
   Like the other shortcuts it works in the background once its switch is
   on (ADR-0248). F8 stays with whatever the user had given it to.
2. **Clips is a third holder of the program pipeline.** While it is on, the
   pipeline runs without a recording or a stream, at the recording's rate,
   and feeds the replay buffer. It has no file and no thread of its own in
   the pipeline.
3. **Record and Go Live keep the seconds already held when they can.** When
   Clips alone holds the pipeline, the start compares what the pipeline was
   opened with (canvas, encoder, video processing, audio tracks) with what a
   new one would be opened with now. If nothing differs, the recording or the
   stream joins it and the buffer goes on. If something differs, a new
   pipeline opens with the settings of that moment, and the buffer starts
   again from empty: packets of two encoder sessions do not go in one file.
   When they stop, the pipeline goes on for Clips and the buffer keeps what
   it holds. A recording begins at a keyframe encoded after the start, and a
   stream shows nothing captured before Go Live, an Instant Delay replay
   included.
4. **A keeper watches it.** Once a second it opens the pipeline again if it
   ended on its own (a display unplugged, the computer waking up), and when
   the canvas, encoder or audio track settings changed while Clips alone held
   it. After a
   failure it tries again every 5 seconds, and says why meanwhile.
5. **Only where the encoder switches its rate** (`rate_control`): H.264 on a
   graphics card. The software encoder would take the processor away from
   the game, and Record does not run on the program there.
6. **A pause of the recording also pauses the clips.** They share the
   encoder. What was cut out of the recording is not in the clip. A
   recording stopped while paused lets the clips go on.
7. **Never on by itself.** Clips captures the scene and its sound, a camera
   and a microphone included, without a press on Record. It is off until
   the user turns it on, and shown while it is on. The switch is kept with
   the preferences (format 33), so clips are ready at the next start too.

8. **Clips show the full-screen game in front, not the scene.** A game does
   not have to be a source of the scene. While Clips alone holds the pipeline
   and a window fills a display in front, the canvas draws that window whole,
   over black. The scene's own sources stay open. It is a switch in Settings,
   on by default (format 34).
9. **A recording or a stream never holds a picture of that game.** Its start
   asks for the scene and waits, one second at most, until the encoder took a
   picture of it. Past that it opens a pipeline of its own. The canvas marks
   every frame that shows the game, repeats included. The fan-out keeps their
   packets from the recording and the stream, and the first picture of the
   scene is a keyframe.
10. **The tracks are chosen when a clip is saved.** The buffer holds every
    recorded track until then, and Settings says so. The choice names routing
    tracks, not places in the file, and is kept with what the buffer holds, so
    it applies after the pipeline ended too.
11. **Shorter clips come from the same buffer.** Three more shortcuts save the
    last 15, 30 and 60 seconds, or other lengths up to 20 minutes. A clip
    begins at the keyframe at or before its length.
12. **The notice and the sound stay silent during a recording or a stream.**
    Windows can hide a window from captures, but no code here may ask for that
    (ADR-0132). The notice is a small window that takes neither the focus nor
    the mouse. A game captured as a window does not contain it. It shows for
    2.5 seconds with its slide in and out, is drawn on the processor only while
    it moves, and does not slide when Windows has animations off.

## Consequences

- While the game is shown, two captures run: the scene's and the game's.
- A clip can contain the sound that said the previous one was saved.

- One capture and one encoder run for as long as Clips is on. On the
  owner's computer (Windows 11, RTX 3090 Ti, a still scene at 1920x1080 and
  60 fps, one run each), the app went from 2.0 % to 7.2 % of one processor
  core and from 204 to 451 MiB of private memory with its window shown, and
  NVENC was reported 29 % busy. The cost to a game's frame rate was not measured.
- Clips keeps the first enabled canvas only, as the replay buffer does.
- The length kept is still bounded by the memory cap of the buffer.

- A program that fills the screen and is not a game, such as a video player,
  is shown as well.
- A game in exclusive full screen may not be captured, and can hide the
  notice. Neither was tried with a real game.

## Alternatives considered

- **Hide the notice from captures** (`SetWindowDisplayAffinity`): it would work
  during a recording too, but ADR-0132 keeps that call out of the code base
  altogether.
- **Encode only the chosen tracks:** less memory, but a change of the choice
  would empty the buffer.

- **A pipeline of its own for clips:** two captures and two encoders as soon
  as the user records, for the same picture.
- **Always open a new pipeline at Record:** simpler, and what the first
  version did, but it empties the buffer at each start for settings that
  rarely change.
- **Always join the running one:** the recording would keep the settings Clips
  was turned on with, without saying so.
- **Off again at each start:** safer against a forgotten switch, but the
  user would find out at the moment they press the key. The sign on the
  transport bar covers the forgotten switch.
