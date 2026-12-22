# ADR-0274: Media playlists and audio file sources

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5, the "Implement sources" list (media
  playlist, audio file); ADR-0026 (the scene model and its file),
  ADR-0028 (the scene inputs), ADR-0165 (shuffled orders), ADR-0173
  (audio files as routing inputs), ADR-0193 (video files and their
  reader), ADR-0197 (source statuses).
- **Code:** `crates/domain/src/source/media_playlist.rs`,
  `crates/domain/src/source/audio_file.rs`,
  `crates/domain/src/scene/check.rs`,
  `crates/storage/src/scenes/schema.rs` (file version 11),
  `crates/application/src/services/scene_sources/inputs/playlist.rs`,
  `crates/application/src/services/scene/playlists.rs` (the playlist
  board), `crates/application/src/services/audio_routing/scene_files.rs`,
  `crates/application/src/services/source_status.rs`,
  `crates/ui/src/views/production/scenes/media_settings.rs`,
  `apps/desktop/src/scene_audio.rs`; tests beside each.
- **Supersedes / superseded by:** none.

## Context

The owner's list of sources asks for a media playlist (several video
files played in turn, looped or shuffled, with next and previous and a
view of what plays) and an audio file placed in a scene. The video file
source (ADR-0193) already plays one file on the program clock through
the Media Foundation reader, in the preview and on the program canvas,
each with its own inputs. The audio engine already plays WAV files as
inputs of the routing (ADR-0173), and the routing document has reserved
an input kind for the audio of a scene source since ADR-0021. No
dependency may be added.

## Decision

1. **Two kinds of source, as data.** `SourceKind::MediaPlaylist` lists
   video files in the user's order (at most 1000, each path checked like
   an image's), loops or stops after the last file, plays each pass in
   order or in a shuffled order drawn from a saved seed, restarts when
   shown or resumes, and pauses. `SourceKind::AudioFile` names one file,
   loops or not, and restarts when heard again or plays on. Both are
   saved with the scene: file version 11 spells `media_playlist` and
   `audio_file`; version 10 files hold neither, so the step from 10
   changes nothing.
2. **The play order is a pure function.** `MediaPlaylist::item_at`
   gives the file played at a *position* of the play order: positions
   past the last file are the next passes of a looping list. A shuffled
   pass is drawn from the seed and the pass's number with the
   slideshow's shuffle (a pass never starts with the file the previous
   one ended with). The seed is saved, not drawn when an input starts,
   so the preview and the program canvas play the same files in the
   same order.
3. **Next, Previous and a chosen file are cues in the settings.** The
   preview and the program canvas build separate inputs (ADR-0193,
   alternatives). A cue names a position and a serial that grows with
   every press, so asking twice for the same position is still a change.
   An input whose settings differ by the cue alone opens the playlist
   again at that position, keeping its last picture until the new one
   comes; one that differs by the pause switch alone pauses in place;
   any other change starts it again. Each press is one undo step, as the
   video file's pause switch is.
4. **One helper thread per playlist input.** It walks the play order,
   opens each file through the `VideoFileReader` the inputs already hold
   (Media Foundation on Windows), decodes three pictures ahead and waits.
   Pictures carry a playing time continuous across files, so the clock
   the inputs are given chooses the picture, as for a video file. A file
   that cannot be opened is skipped and takes no time, and one that fails
   part-way ends where its last picture does; when a whole pass
   cannot be played, the playlist says why (the reader's one sentence,
   never the path). Every file takes at least 40 ms, so a list of empty
   files cannot spin. A list that does not loop keeps its last picture.
5. **What plays is shown from a board.** The inputs write the position
   and file each playlist shows on a `PlaylistBoard` the scene service
   owns (`SceneService::playlists`); the preview and the program canvas
   give it to their inputs, each writing with a pen of its own, and the
   item's menu reads the oldest pen's entry to say "Playing 2 of 5:
   clip.mp4" and to cue Next and Previous from what plays. Inputs that
   stop playing a playlist remove only their own entry. The board is
   what plays now and is never saved. No port changed and no new field
   reached `UiServices`.
6. **An audio file is heard through the routing.** Each audio file
   source gets, once per session, an input of kind
   `InputKind::SceneSource(source)` named after it and sent post-fader
   to the Master bus, as one routing edit. The routing service learns the
   audio file sources and the scene the program shows through
   `AudioRoutingService::follow_scene_audio`; it hands the engine the
   linked files with the media file inputs' files (ADR-0173) and adds to
   the plan a source for each linked input, reading the file's
   pseudo-endpoint with the input's trim and sync offset. The source is
   muted while no visible item of the active scene places it, and played
   from its start when it becomes heard and restarts when shown. The
   routing document never holds the path: it stays with the scene. In
   the app, a thread of `apps/desktop/src/scene_audio.rs` waits for the
   scenes to change and calls it; at startup it only waits.
7. **No picture, no warning.** An audio file's input in the preview and
   on the program canvas holds no frame and reports nothing, and the
   source statuses call it open instead of waiting for a picture.
8. **The item's menus.** A playlist's menu: "Add videos…" (the system
   dialog, several files), Play or Pause, Previous, Next, At the end
   (Loop or Stop), Order (In order or Shuffled, a new seed each time),
   When shown (Restart or Resume), its first 30 files (choosing one plays
   it), and moving or removing the file playing. An audio file's menu:
   its file name, "Choose audio file…", At the end, When shown (Restart
   or Play on). Each change is one undo step through the scene service.

## Consequences

- Both kinds are added from the Add source menu, which lists every kind,
  and are saved with the scene collection.
- A playlist plays in the preview and in Record and Go Live wherever a
  video file does: both builders already give their inputs the reader.
- An audio file is heard in every mix its input reaches, with its strip,
  effects, meters and monitoring, and appears in the mixer by its
  source's name.
- A playlist input costs one helper thread and four pictures, as a
  video file does.

## Not done here

- The sound of a playlist's videos and of video files: the engine has no
  Media Foundation audio reader yet (ADR-0193, "Not done here"). Done
  since by ADR-0333.
- Audio files other than WAV: the engine's file backend reads WAV only
  (ADR-0173). Another file plays as silence and is retried, as a missing
  device is.
- In studio mode (ADR-0273), an audio file follows the scene service's
  active scene, which is the Preview's: it is heard while the Preview
  shows its scene, not while the Program does.
- Removing a source leaves its routing input, silent; an input the user
  removes is added again at the next start, or when another collection
  is opened. Inputs are linked by source identifier: after switching to
  another collection, a source there with the same identifier is linked to
  the same input, which takes its name unless the user named it.
- Simple mode of the routing leaves the linked inputs to Advanced mode,
  as it does media file inputs.
- The menu's "Playing" line is read when the menu is drawn: it moves on
  with the next redraw, not on its own.
- Durations of the files are not shown, and there is no seek bar.
- Nothing was heard on a real device or seen in the app's window for
  this ADR: every test runs with fakes, a manual clock and no device.

## Alternatives considered

- **Next and Previous as runtime commands** (like Reconnect): the
  preview and the program canvas would each move from their own
  position, and nothing would be saved; a cue in the settings reaches
  both and needs no new wiring.
- **Each pass shuffled from a seed drawn when the input starts** (as a
  slideshow does): the preview and the program canvas would play
  different orders.
- **A `MediaFile` input holding the path, added beside the source:** the
  path would live in two documents that can disagree; the reserved
  `SceneSource` kind links the two by identifier.
- **The board in `UiServices`:** every place that builds the services
  would change for one read; the scene service is already shared by the
  preview, the program canvas and the views.

## Verification

Every test runs without a device, a window or the hardware GPU.

- `cargo test -p openrecord-domain playlist audio_file`: the play order
  in order and shuffled, the cues of Next, Previous and a chosen file,
  the changes an input follows in place, the list edits within the
  limit, and the checks of both kinds.
- `cargo test -p openrecord-storage media_tests` and `--test upgrade`:
  both kinds round-trip and are spelled as documented; version 10 files,
  the fixture `scenes/v10.json` included, read unchanged.
- `cargo test -p openrecord-application playlist`: a fake reader's files
  played one after the other on a manual clock, looped or kept at the
  end, a file that cannot be played skipped, a list that cannot be
  played explained, Next and Previous in place, pause and resume, a
  shuffled order, and the board's two writers.
- `cargo test -p openrecord-application scene_files source_status`: the
  linked input sent to Master, the files before the plan, muted in
  another scene or when hidden, restarted or not when shown again, a
  source without a file silent, an input the user removed not added
  back, and the audio file's status.
- `cargo test -p openrecord-audio --test scene_audio_file`: a WAV file
  generated into a temporary folder, placed in a scene and heard through
  the routing and the offline engine from its first frame, silent in
  another scene without its stream reopened, played from its start when
  shown again, or on from where it went on silently.
- `cargo test -p openrecord-tests --test video_file_source playlist`: two
  clips the workspace writes as MP4 and Matroska into a temporary folder,
  played by Media Foundation on the program canvas one after the other
  and looped, the board saying which plays. It needs Windows' AV1
  decoder and says when it skipped.
- `cargo test -p openrecord-ui media_settings`: the menus in GPUI's test
  window with fake file dialogs, each change one undo step.
- `cargo test -p openrecord-desktop --bin openrecord scene_audio`: the
  app's thread links a new audio file source to the routing, with no
  engine.

Not run: either kind seen or heard in the app, on a device.
