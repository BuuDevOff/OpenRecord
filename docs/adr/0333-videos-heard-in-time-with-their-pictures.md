# ADR-0333: Videos heard in time with their pictures

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 5.2 and 6.2; ADR-0193 (video files),
  ADR-0274 (media playlists, audio files), ADR-0304 (the engine's file
  decoder, followed sounds and the scenes' sound board), ADR-0273
  (studio mode), ADR-0295 (edited sources stay on air), ADR-0007 (one
  media clock).
- **Code:**
  `crates/application/src/services/scene_sources/inputs/sounds.rs`
  (`Passes`, `Sounds`), `inputs/video_file.rs`, `inputs/playlist.rs`,
  `crates/application/src/services/program_canvas.rs`
  (`with_sound_rank`), `services/program_preview.rs`
  (`with_sound_clock`), `ports/audio_engine/sound_problems.rs`
  (`SoundProblem`), `services/audio_routing/scene_sound.rs`
  (`scene_sound_troubles`), `crates/audio/src/files/problems.rs`,
  `crates/capture/src/audio_file/timing.rs`,
  `crates/capture/src/video_file/edits.rs` (`Shifts`),
  `crates/ui/src/views/production/scenes/sound_notes.rs`; tests beside
  each, `crates/capture/tests/sound_of_videos.rs`,
  `tests/tests/video_sound.rs` and
  `apps/desktop/src/video_sound_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0304 gave the audio engine a decoder for the sound of any file
Windows reads, a stream that plays the file named by a *timeline* at the
instant that timeline says, and a board where the views of a video write
theirs. What was missing is who writes it and when, what keeps a long
file on time, and what the user reads when a file is not heard.

A video is shown by several inputs at once: the preview, the Program view,
the virtual camera's canvas, the canvas recorded or streamed. Each starts
it when it opens, so each is at another moment of the file. A recording
lines its sound and its pictures up by their times on the media clock.

## Decision

1. **The input that chooses the picture says what is heard.** The helper
   thread of a video or a playlist writes a *pass* for each file it plays
   and each loop: the file, the playing time its start stands at and the
   playing time it is heard from. The input adds the clock time its
   playing time was 0 at, or nothing while it is paused. The two make the
   cues of the timeline, written whenever they change. Pause, seek, loop,
   Next, Previous, an edited list and a scene shown again need nothing of
   their own: they already move the passes or the origin.
2. **The next pass is announced early.** A container that says its length
   lets the helper announce the loop or the file after it from the start
   of the one playing. The engine reads 200 ms ahead, so a loop has no
   gap. The announcement is corrected when the pictures end elsewhere, and
   withdrawn when nothing follows.
3. **One clock.** Cues are times of the clock that chooses the pictures,
   so that clock must be the engine's. The program canvas already runs on
   it; the previews now do too (`with_sound_clock`), given by the app from
   the one it makes for the engine. A preview without it is silent.
4. **What is on air is heard.** The board plays the writer of the highest
   rank: a recorded or streamed canvas, then the virtual camera, the
   Program view, the preview. Starting a recording therefore moves the
   sound to the recording's own pictures.
5. **A file keeps its own time.** The decoder's samples are counted from
   the file's timestamps, not only added up: samples more than 15 ms from
   where they are stamped are moved there, with silence or by dropping what
   is past. Below that they follow each other without a cut, as containers
   round timestamps. A gap in the track no longer moves what follows it.
   In MP4 and MOV files the edit list of each track says where it starts:
   two pictures into its media when the pictures are stored out of order,
   after the samples an AAC encoder adds, or later than the file. Media
   Foundation follows only a part of it, so the video and the audio reader
   both add what it leaves out (`Shifts`). A list that is more than a wait
   and one run is left as Media Foundation reads it.
6. **Why a file is not heard is said on the item's menu.** The engine
   keeps, for each source, the problem of the file it last tried: no
   sound, no decoder, missing or unreadable. The routing gives them by
   source of the scenes; the scene rail reads them about once a second off
   the UI thread. The menu says it only while the source still plays that
   file, and names the file in a playlist. It is a statement, not a status:
   a silent video is not a fault, and gets no warning on its row.
7. **A file is let go of once nothing shows it.** The board says whether a
   view shows the source, playing or paused. When none does, the engine
   closes its file: another program can write it again, and one that was
   silent, missing or damaged is tried afresh when it is shown.

## Consequences

- Videos and playlists are heard in recordings, streams and monitoring
  through an input of their own in the mixer.
- With several canvases running at once, the sound is that of the canvas
  started first. The others show the same video from the moment they
  opened it, so their pictures may be at another moment.
- The sound starts when its picture could be opened: a few tens of
  milliseconds of a video that starts from scratch can be missing.
- A video is read twice, once for its pictures and once for its sound.
- With the previews hidden and nothing recorded, no input shows the video:
  it is silent.
- A problem is known once the file was tried, so once its scene was shown.
- The routing takes 64 inputs (ADR-0021) and a collection thousands of
  sources. A source with a file that found no room for its input is
  silent; its item's menu says so and what to do about it
  (`scene_sounds_without_room`), on air or not.

## Alternatives considered

- **The routing service computing the playing time from the scene's
  events**: it would guess what the inputs do (opening times, files
  skipped, a decoder behind) and drift from them.
- **Sound decoded by the video's reader and handed over with its
  pictures**: one source reader delivers both, but a paused or late
  picture then holds the sound back, and the preview and the canvas would
  each decode a sound only one of them plays.
- **An offset between each input's clock and the engine's**: works, but
  the app has no reason to run them on two clocks.
- **Moving samples to their timestamp whatever the distance**: Matroska
  rounds to the millisecond, which would be a click every packet.

## Verification

No device is opened by any of these. Those that need real files have
ffmpeg write them into a temporary folder and skip, saying so, without
ffmpeg.

- `cargo test -p openrecord-application --lib -- inputs::sounds
  scene_sound sound_problems`: the cues of a looping and a non-looping
  video, of a pause, of a scene left and shown again, and of a playlist
  with a file that cannot be opened, one that shows nothing and Next, on a
  manual clock; the troubles told by source.
- `cargo test -p openrecord-audio --lib --test sound_trouble`: the problem
  kept, replaced and forgotten, also of a file that opens and cannot be
  read; a file let go of once hidden and tried again once shown.
- `cargo test -p openrecord-capture --test sound_of_videos`: in MP4, MOV,
  Matroska (H.264 and AAC) and WMV files, read from the start and after a
  seek, each beep is less than a picture from its flash; a gap of three
  seconds in the track moves nothing. In MP4 and MOV files with pictures
  stored out of order, or with a track that starts later, it is less than
  2 ms away. An AAC track in Matroska comes 21 ms late, always the same:
  the 1024 samples its encoder adds, which Media Foundation leaves in.
  The hour-long check is run by hand (`-- --ignored`): on 2026-12-22 the
  beep of the last seconds was as far from its flash as the first one, to
  the hundredth of a millisecond, in an MP4 at 44.1 kHz and a Matroska
  file at 48 kHz.
- `cargo test -p openrecord-tests --test video_sound`: the program canvas
  and the threaded engine on one clock: the frame that shows a flash and
  the block that holds its beep, through a loop, a pause, Next and
  Previous.
- `cargo test -p openrecord-desktop --bin openrecord -- video_sound`: the
  app's own previews, routing thread and engine: a video of the shown
  scene moves its strip in the mixer, and a silent one is said.
- `cargo test -p openrecord-ui --lib -- sound_notes`: the line of the
  item's menu, in English and in French.

Not run: anything heard on a device or seen in the app's window; WMA and
MP3 files written by another program; Linux and macOS, which have no
decoder yet.
