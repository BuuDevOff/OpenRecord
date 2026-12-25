# ADR-0354: The Library tab, what it lists, and its player

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** the owner's request of 2026-12-24 for a Library tab;
  ADR-0193 (video files read through Media Foundation), ADR-0025
  (recovery journal).
- **Code:** `crates/ui/src/views/library/`;
  `crates/application/src/services/clip_player.rs`,
  `library_pictures.rs`; `crates/audio/src/clip_sound.rs`;
  `crates/recovery/src/origin.rs`, `classic.rs`;
  `crates/storage/src/screenshot_library.rs`.
- **Tests:** `crates/ui/src/views/library/tests.rs`,
  `clip_player_tests.rs`, `crates/audio/tests/clip_sound.rs`,
  `crates/recovery/tests/library_origin.rs`, and
  `the_library_plays_a_recording_open_record_wrote` in
  `tests/tests/video_file_source.rs`.
- **Supersedes / superseded by:** none.

## Context

The recordings list of the Production tab shows every video of the
recordings folder, and a file has to be opened in another program to be
watched. The owner asked for a tab between Production and Settings with
recordings, replays and screenshots, only those Open Record made, and a
player for both videos and pictures.

## Decision

1. **Only what Open Record made.** A video is listed when it has a recovery
   journal or the mark Open Record's muxers write in the file (the video
   handler's name in MP4 and MOV, the muxing application in Matroska and
   WebM). A screenshot says so in a text chunk of the PNG. The mark follows
   a file that is renamed or moved inside the folder.
2. **Three lists.** A video named as a replay is a replay, any other is a
   recording. Screenshots come from their own reader.
3. **The player** decodes on a thread of its own and draws in the tab. The
   picture follows the sound that is heard, or the clock without one. It
   opens a file only when the user chose it.
4. **Its sound** goes to the default listening device through a stream of
   its own, never through the audio engine: it enters no mix, no track and
   no stream.
5. **A file is let go** when the tab is left or the panel closed, and before
   it is deleted.
6. **A grid** (owner's request of 2026-12-25): one card a file, as many side
   by side as fit. A search by name, the order, the state and the date are
   above it. The panel with the player or the viewer is there only while a
   file is chosen; Close and Escape give its room back.
7. **A video plays on its card** while the pointer rests there, after 350 ms
   and for 30 seconds at most, small and without sound. A second player
   does it, so the file open in the panel is left as it is. It stops as soon
   as the pointer is elsewhere or the window is not the active one, and it
   lets its file go under the rule of point 5. This is the one case where a
   file is opened to be played before it is chosen. A file being recorded
   and the file open in the panel do not play there.
8. **Thumbnails** are read for the cards in view, one at a time. At most
   24 MiB of them stay in memory beyond those in view, and none once the tab
   is left.

## Options considered

- **The player of the system** (`MediaPlayer`, or another program). It
  draws in a window or a surface of its own, which GPUI cannot clip or
  cover.
- **Playing through the audio engine.** A recording watched while live
  could then reach the stream.
- **Telling files by their name.** Any file can be given such a name, and
  a recording can be renamed.

- **A strip of pictures instead of a video under the pointer.** Each would
  need a seek and a decode, for less than the video shows.
- **One player for the card and the panel.** Passing over a card would close
  the file being watched.

## Consequences

- If what plays on the listening device is itself captured, as desktop
  audio is, the player's sound is recorded or streamed like that of any
  program.
- Videos Open Record made before this are listed: the muxers already wrote
  their names.

## Not done

- A replay that was renamed is listed with the recordings.
- Older screenshots are known by their name only: a renamed one is not
  listed.
- A listening device unplugged while a video plays stays silent until the
  video is paused and played again.
- AV1 and VP9 need the decoder Windows offers as an extension: without it
  the player says so.
- Outside Windows there is no video reader: the lists and the pictures
  work, the player says it does not.
- Not watched or heard on a real screen and device by whoever wrote this.
