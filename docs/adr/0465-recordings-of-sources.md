# ADR-0465: Recordings of sources, several at once

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0072 (one encoder for Record and Go Live), ADR-0084 (free
  space), ADR-0246 (a stalled file), ADR-0276 (a canvas beside the program),
  ADR-0302 (shortcuts kept with a preset), ADR-0458 (instances of a source).
- **Code:** `crates/domain/src/source_recording.rs`,
  `crates/application/src/ports/source_recordings.rs`,
  `crates/application/src/services/source_recordings.rs`,
  `crates/application/src/services/program_canvas/fixed.rs`,
  `crates/application/src/services/program_output/beside.rs`,
  `crates/storage/src/source_recordings.rs`,
  `apps/desktop/src/recording/sources.rs`,
  `apps/desktop/src/recording/system/pictured.rs`,
  `crates/ui/src/views/production/source_recordings/`.
- **Tests:** beside each of them; `apps/desktop/src/recording/sources_tests.rs`
  records several files at once.
- **Supersedes / superseded by:** none.

## Context

Record writes the PC canvas, the Mobile canvas or both, with one set of settings.
Someone who edits afterwards wants the camera alone, the game without the overlay
or a scene that is not on air, each in its own file, at its own size and quality,
while the main recording and the stream go on.

## Decision

1. **A target is something of the scenes.** A canvas, a scene, a group, a source as
   it is, or a source with the filters it has at one place. A display, a window, a
   game or a camera is recorded once it is a source of a scene, on air or not.
   Identifiers are per collection (ADR-0129), so a target keeps the key of its
   collection and is refused while another one is open.
2. **Its picture is a collection of one item.** `FollowedProgram::fixed` gives a
   canvas a scene made for the target, with the sources of the live collection under
   their own identifiers. It is made again when the collection changes, so an edit
   shows in the file. A source is drawn whole, in the middle; a group keeps its place
   on the canvas.
3. **Captures are shared.** The canvas runs on the program's device and opens its
   displays and windows through the port of the other canvases: one capture for all.
   That port opens at the fastest rate asked, those of the recordings that run or
   that follow the main one included.
4. **An encoder is shared when the picture is the same**: same target, size, rate,
   codec, encoder and bitrate. `ProgramOutputs` takes several recordings beside each
   other, each with its own file, muxer and tracks. A muxer that takes no data holds
   the others for 3 seconds at most, then it is cut off alone.
5. **The encoder of the main recording is never shared.** It can pause, and its rate
   changes when a stream joins it: a file beside it would have holes, or another
   quality than the one chosen.
6. **One state machine each.** Every recording has its own `RecorderService`, watch
   of free space with a reserve in its folder, and list of files being written. One
   that fails says why in its own row. Those that follow the main recording start
   after it, on threads of their own: its start neither waits for them nor fails.
7. **No fallback.** When its picture is gone it does not record the display. When its
   encoder does not open it does not take another, and the program's choice of
   encoder is left as it was. The message says to stop another output or to use the
   processor.
8. **Settings in `source-recordings.json`**, version 1, exported, imported and reset
   with the scene collections, whose scenes they name. An archive that holds it is
   version 4, which builds that do not know the file refuse as newer. Eight
   recordings at most: each may take an encoder and the taps of a pipeline in the
   mixer.
9. **The folders are remembered.** The recovery scan reads the folder of each
   recording and the last 16 used, with the recordings folder.
10. **A shortcut each**, kept with the recording as those of the delay presets are. It
    is registered with the system too when its keys can be, to work with a game in
    front.

## Consequences

- Each picture that differs costs one composition and one encoder. How many encoders
  a graphics card opens at once is up to its driver.
- Stopped while another shares its encoder, a recording ends at the last picture that
  came out of it. rav1e holds a few pictures, so its file is short of them; the last
  recording to stop gets them all.
- A route of the sound that holds while recording, and the system kept awake, count
  them as recordings. A rule of Advanced Automation on the recording means the main
  one (ADR-0466).
- A pause of the main recording does not pause the others.
- The free space watch of each counts the growth of its own file; the stop level,
  which is fixed, is what protects a disk several of them write to.
- Files in a folder outside the recordings folder are not listed in the library.
- AV1 on the processor is recorded in 640 x 360 pixels at most and 30 pictures a
  second, as elsewhere (ADR-0321), and the row says so.
- A display, a window, a game or a camera is not picked by itself: it has to be a
  source of a scene first.
- The encoder is the one the program uses, or the processor. Another card's cannot be
  chosen.
- The sound is the recorded tracks of the mixer. To have one source's sound alone,
  give it a track in the audio routing and keep that track.
- Files that share an encoder end together when it fails. The recordings on other
  encoders, the main one and the stream go on.
- When another scene collection is opened, a recording that runs goes on with an empty
  picture until it is stopped.
- One that follows the main recording counts in the rate its sources are captured at
  even while nothing records.
- Splitting into parts, automatic conversion and VP9 stay with the main recording.
