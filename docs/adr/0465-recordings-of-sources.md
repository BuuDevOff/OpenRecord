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
   The layers over all scenes (ADR-0464) are those of recordings, as for the main
   recording of a canvas. As the code stands they show over a canvas and over a
   scene, and a source or a group is recorded with none; whether a scene recorded
   on its own should carry them was not decided.
3. **Captures are shared.** The canvas runs on the program's device and opens its
   displays and windows through the port of the other canvases: one capture for all
   those that ask for the same rate.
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
   One that still finishes the file of the take before starts once that file is
   finished, if the main recording still records.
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
- The animation of an item (ADR-0463) does not play in the picture of a scene, a
  group or a source recorded alone: its items stay at their own places. A canvas is
  recorded as its Program is, transitions and animations included.
- Captures are shared when they are opened at the same rate. A recording faster than
  every canvas, started by itself after its displays and windows were opened, has
  them captured a second time at its rate. One that follows the main recording does
  not: its rate is counted from the start.
- Each recording that runs holds a reserve of space in its folder (ADR-0084), of the
  size chosen for the main one.

## What it costs

- **With no recording of a source kept**, nothing runs for them: no thread, no timer,
  no open tap of the mixer, and the captures open at the rate of the canvases alone.
  The mixer keeps room for the taps of eight more pipelines: empty slots.
- **With some kept and none running**, nothing runs either. The panel waits for a
  change. The only trace is the rate of the captures, raised when one that follows
  the main recording asks for more pictures a second than every canvas.
- **While one runs**, one thread reads the states of all four times a second, and
  the panel reads them each second. Both end with the last recording. Each recording
  that runs has the threads the main one has: one that reads the free space of its
  folder every 2 seconds, and its muxer.
- **No capture is copied to share it.** A capture hands every reader the same
  texture of the card, or the same block of memory for a picture kept in memory.
  Read in the code, not measured with a real capture: no display, window or camera
  of the computer was opened for this work. Whether each composition puts a picture
  kept in memory on the card for itself was not looked into.
- On an encoder of the graphics card the composed picture stays on the card. On the
  processor it has to be read back from the card.
- A recording that shares an encoder adds a muxer and a file, no composition and no
  encoder.

### Measured

On 2026-12-31, four runs of
`what_one_more_recording_costs_on_the_graphics_card`
(`apps/desktop/src/recording/sources_tests.rs`, run by hand): an RTX 3090 Ti with
driver 621.40, 16 logical processors, NVENC H.264 at 1920 x 1080 and 60 pictures a
second, no sound, no window, 8 seconds read for each line. The sources are plain
colours, so the pictures are still: a moving source costs more to draw. The build is
a test build, not optimized, and other programs were compiling on the computer.

| Recordings running | Processor, % of all 16 | Memory of the process | Memory on the card |
|---|---|---|---|
| none | 0.00 | 16 to 19 MiB | 0 MiB |
| one, a source | 0.10 to 0.28 | 187 to 188 MiB | 94 MiB |
| one more, another picture (a scene) | 0.22 to 0.45 | 268 to 272 MiB | 154 MiB |
| one more, the same picture as the first | 0.34 to 0.49 | 268 to 273 MiB | 154 MiB |
| all stopped | 0.00 to 0.04 | 81 to 82 MiB | 9 MiB |

So one more recording of another picture took about 60 MiB on the card and 81 to 85
MiB of memory, and one that shares an encoder took no memory on the card and 1 MiB
of memory at most. The processor figures are too close to the noise of the computer
to give a cost for each. After the last stop 81 to 82 MiB of
memory and 9 MiB on the card stay. In the fourth run the three were started and
stopped a second time: 81 MiB and 9 MiB stayed again, so it does not grow with each
start. What holds them was not looked into.

Not measured: sources that move, a camera or a display, sound, HEVC and AV1, the
encoder on the processor, and the cost beside a main recording that runs.
