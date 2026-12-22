# ADR-0193: Video file sources

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5, the "Implement sources" list;
  ADR-0026 (the scene model and its file), ADR-0028 (the program preview
  and its inputs), ADR-0061 section 14 (the program canvas), ADR-0165
  (slideshows, the inputs' clock), ADR-0173 (audio files as routing
  inputs), ADR-0196 (scene file version 7).
- **Code:** `crates/domain/src/source/video_file.rs` (`VideoFile`,
  `VideoFile::playhead`), `crates/domain/src/scene/check.rs`,
  `crates/storage/src/scenes/schema.rs` (file version 8),
  `crates/application/src/ports/program/video_file.rs`
  (`VideoFileReader`, `VideoFileStream`),
  `crates/application/src/services/scene_sources/inputs/video_file.rs`,
  `crates/application/src/services/program_canvas.rs`
  (`with_video_files`), `crates/capture/src/video_file.rs`
  (`MediaFoundationVideoFiles`, Windows only) and `video_file/yuv.rs`,
  `crates/ui/src/views/production/scenes/video_file_settings.rs`; tests
  beside each, and `tests/tests/video_file_source.rs` (real files, real
  Media Foundation).
- **Supersedes / superseded by:** none.

## Context

The owner's list of sources asks for a video file: a clip played on the
canvas, looping or not, starting again when its scene comes back, paused
and played, with its sound offered to the routing. Nothing may be added
to the build, so decoding has to come from the system: on Windows, Media
Foundation's source reader opens MP4, MOV and Matroska and decodes H.264
and HEVC, and AV1 or VP9 when their Windows extensions are installed.
The scene inputs (ADR-0028) already feed both the preview and the
program canvas, and since ADR-0165 they run on the clock the canvas
stamps its frames with.

## Decision

1. **A kind of source, as data.** `SourceKind::VideoFile(VideoFile)`
   holds the file (`None` until chosen, a path checked like an image's:
   not empty, at most 4096 bytes, no control character), `looping`,
   `restart_on_activate` and `paused`. A new video file loops, starts
   again when shown and plays. The path problems now say "file path"
   rather than "image path", since images, slideshows and videos share
   them.
2. **The program clock chooses the picture.** Each picture is stamped
   with its *playing time*: its time in the file plus the length of
   every loop before it. The input shows the last picture whose playing
   time has come by the clock it was given, and keeps it until the next
   one is due, so a recording or a stream shows the picture of its media
   time and a clock that jumps ahead skips the pictures in between.
   `VideoFile::playhead` maps a playing time to a time in the file (it
   wraps a looping video and stops one that does not), as a pure
   function.
3. **Decoding off every drawing thread, bounded.** The reader is opened
   and read on a helper thread of the input, which decodes ahead into a
   queue of three pictures and then waits: a long file costs what four
   pictures do. A video larger than 3840 x 2160 is refused, since every
   picture is a CPU BGRA frame. A looping video's helper seeks back to
   0 at the end; the next loop starts at the longer of the container's
   length and the last picture's end. A helper behind the clock skips to
   the picture due, 250 ms further at most each time
   (`VideoFileStream::skip_to`): the skipped pictures are decoded, not
   converted.
4. **Pause in place, restart by activation.** The pause switch is part
   of the settings, so the preview and the program canvas follow the
   same switch and it is one undo step; an input whose settings change
   by the pause switch alone keeps playing from where it was instead of
   opening the file again. Inputs close when their scene stops showing
   them and open when it shows them again, so a video restarts with its
   scene. One that does not restart leaves its playing time with the
   inputs, which give it back when the same file opens again; another
   file starts from its beginning.
5. **The port.** `VideoFileReader::open(path)` gives a
   `VideoFileStream` read on the thread that opened it (`info`,
   `next_picture`, `seek`). A seek gives the picture showing at that
   time, the last one past the end. Refusals are one sentence for the
   user that never repeats the path.
6. **Media Foundation on Windows.** `MediaFoundationVideoFiles` opens a
   source reader with only the first video track selected, asks for
   NV12 and converts each picture to BGRA itself (BT.601 or BT.709 as
   the file says, BT.709 from 720 rows when it does not, limited or full
   range, integer arithmetic), or asks the reader's own converter for
   RGB32 when no NV12 comes out (10-bit video). The display aperture
   crops the decoder's padding. The length comes from `MF_PD_DURATION`
   (a fragmented MP4 gives none). Media Foundation refused to seek in
   the workspace's own Matroska files (`MF_E_INVALID_POSITION`), so a
   source that cannot seek is opened again and decoded from its start
   up to the picture. Refusals: a missing file, a folder, access denied,
   a file in use, "Windows cannot read this kind of file.", "This file
   has no video." and "Windows has no decoder for this video's format
   (HEVC)." naming H.264, HEVC, AV1, VP9, VP8, MPEG-2, MPEG-4 Part 2 or
   WMV 9 when the format is one of them.
7. **Scene file version 8.** A video file is written as `{ "type":
   "video_file", "file", "looping", "restart_on_activate", "paused" }`.
   Version 7 files hold no video file, so the step from 7 changes
   nothing; the version moves so that an older build reports a newer
   file instead of setting the collection aside as damaged.
8. **The item's menu.** A video file's menu shows its file name, then
   "Choose video…", Play or Pause, At the end (Loop or Stop) and When
   shown (Restart or Resume), each one undo step through the scene
   service. The source list shows the file's name.

## Consequences

- Video files play on the program canvas once the app gives it a
  `MediaFoundationVideoFiles` (`ProgramCanvas::with_video_files`), so
  recordings and streams show them on the program's media time. The
  program preview builds its own inputs and says "Video files are not
  played in this build." until it is given a reader too.
- Decoding and conversion run on the CPU, one helper thread per video
  file shown; the preview and the program canvas each decode their own
  copy. Hardware decoding to Direct3D 11 textures is left for later.
- The sound is not played yet (see below), so a video's sound does not
  reach recordings. (Since ADR-0333, it is.)

## Not done here

- The video's sound as a routing input: the engine plays WAV files
  through its file backend (ADR-0173) and its scene-source inputs are
  reserved and silent. Playing the audio track needs a Media Foundation
  audio reader behind that backend and the routing editor offering the
  source; the reader tells whether a file has sound
  (`VideoFileInfo::has_audio`).
- The app's wiring: `apps/desktop` and the program preview belong to
  other lanes.
- Linux and macOS readers (GStreamer or FFmpeg are not in the build;
  AVFoundation on macOS).
- Seek bar, speed, frame stepping, hotkeys for play and pause, and a
  playlist (the "media playlist" source).
- Pixel aspect ratios other than square and interlaced video are shown
  as decoded.

## Alternatives considered

- **Frames counted in the inputs** instead of the clock's time: the
  preview and the program poll at different rates and would drift.
- **Play and pause as a command outside the settings**: the preview and
  the program canvas build separate inputs; a setting reaches both
  without new wiring, at the cost of an undo step per switch.
- **RGB32 from Media Foundation's converter for every file**: simpler,
  but the colours would depend on the system's converter; NV12 is what
  every decoder gives and the conversion is tested here.
- **Decoding the whole file up front**: a minute of 1080p is 15 GB of
  BGRA.
