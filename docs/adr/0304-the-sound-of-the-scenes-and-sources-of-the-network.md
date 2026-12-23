# ADR-0304: The sound of the scenes, and sources of the network

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5, "Implement sources"; ADR-0021 (the
  routing's scene source inputs), ADR-0129 (identifiers are per
  collection), ADR-0165 and ADR-0193 (slideshows and videos on a clock),
  ADR-0173 (audio files in the engine), ADR-0197 (source statuses),
  ADR-0273 (the Program's own copy of the scenes), ADR-0274 (playlists
  and audio file sources), ADR-0333 (how a picture says what it plays).
- **Code:** `crates/application/src/ports/audio_engine/sounds.rs`
  (`AudioFileDecoder`, `SoundTimeline`, `FollowedSound`),
  `crates/audio/src/files/follow.rs` and `reader.rs`,
  `crates/capture/src/audio_file.rs` (`MediaFoundationAudioFiles`),
  `crates/application/src/services/scene/sounds.rs` (`SoundBoard`),
  `crates/application/src/services/audio_routing/scene_files.rs`,
  `apps/desktop/src/scene_audio.rs`;
  `crates/domain/src/source/network.rs`,
  `crates/application/src/ports/network_video.rs`,
  `crates/application/src/services/scene_sources/inputs/network.rs`,
  `crates/capture/src/network_video.rs`,
  `crates/ui/src/views/production/scenes/network_settings.rs`,
  `apps/desktop/src/scene_inputs.rs`; tests beside each.
- **Supersedes / superseded by:** none. It lifts three limits: audio
  files other than WAV (ADR-0173, ADR-0274), the sound of videos and
  playlists (ADR-0193, ADR-0274), and an audio file heard by the
  Preview's scene in studio mode (ADR-0274).

## Context

The owner's list of sources asks for audio files, videos and playlists
with what they hold, and a network source. The engine read WAV files
only, a video was silent, an audio file followed the scene being prepared
in studio mode instead of the one on air, and nothing read the network.
Nothing may be added to the build.

## Decision

1. **One decoder for every other sound.** `AudioFileDecoder` opens the
   first audio track of a file and gives stereo floats at 48 kHz from any
   frame. The engine keeps its own WAV reader and asks the decoder for
   the rest. On Windows it is Media Foundation's source reader, whose
   resampler brings every file to that one format, so a stream never
   changes format.
2. **A followed sound.** A video chooses its picture by the clock, loops
   where its picture ends, pauses, and a playlist goes from file to file.
   Its sound does not run on its own: a `SoundTimeline` names the files a
   source plays and the instant of the media clock each one's start
   stands at. The engine keeps one stream per source, whatever files
   follow each other. Its reader thread reads for each instant the frame
   of the file due then, 200 ms ahead, and each chunk names its instant;
   the pacer plays it there, and silence where there is none. A change of
   what was already read drops it and reads again from the present.
3. **The most important picture is the one heard.** Each view opens a
   video for itself, so the same source may be at several places at once.
   `SoundBoard` keeps what each writer plays and hands the engine the
   highest rank: the canvas recorded or streamed, the virtual camera, the
   Program view, then the preview. A paused video is silent for its
   writer; another view does not take its place.
4. **An input of the mixer, as an audio file has.** A video or a playlist
   with a file gets an input named after it and sent to the Master bus,
   once per session, muted while the scene on air does not show it. It is
   then mixed, routed, metered and monitored as any other.
5. **On air means the Program.** In studio mode the scene heard is the PC
   Program, from the copy of the scenes it is composed from. What is
   prepared in the Preview is heard after the transition.
6. **A network source is a video at an address.** The address is `http`
   or `https`, at most 2048 bytes, and holds no name or password: the
   scenes are exported as plain text. It is never logged, and the menu and
   the source list show its server only. On Windows, Media Foundation's
   own client reads it: MPEG transport streams and fragmented MP4 as they
   are sent, and whole files. The first picture shows as it comes, the
   next ones as much later as their times say; a stream that stalls for
   more than 300 ms goes on live instead of catching up. A stream that
   ends or breaks says why, leaves no old picture on air, and is opened
   again after 1 s, then up to 15 s.
7. **The scene file** gains the kind `network` (`address`) and goes to a
   new version, so an older build says the file is newer instead of setting
   it aside as damaged.

## Not done here

- The sound of a network stream: its audio track is not read.
- HLS and DASH playlists, RTSP, SRT and RTMP: Media Foundation reads none
  of them from an address, and each needs a demuxer or a library, a choice
  for the owner.
- Sound of more than two channels: Media Foundation folds it to stereo.
- Linux and macOS have no decoder and no network reader; the sources say
  so.
- Nothing was heard on a real device or seen in the app's window, and no
  real camera or server of the network was tried.

## Alternatives considered

- **A video's sound played as a file of its own, restarted with the
  scene.** It leaves the picture at the first loop whose sound track is
  shorter, at each pause, and whenever a recording opens the video anew.
- **The sound read by the picture's own helper thread.** The pictures wait
  for the clock in a queue of three, so the sound would arrive in time
  with them only as long as the canvas is never late; the audio thread
  may not wait for it.
- **Edge or an embedded engine for network streams.** It would play HLS
  too; the browser source is where a page belongs.

## Verification

- `cargo test -p openrecord-audio --lib files::follow`: on a manual clock,
  a sound starts, loops, pauses and changes file on the exact frame, a
  loop announced ahead drops nothing, and a clock that jumps goes on with
  the frame due.
- `cargo test -p openrecord-capture --test audio_file_decoder`: MP3, AAC
  and FLAC files that Windows encodes into a temporary folder are read at
  48 kHz in stereo, and from any frame within a millisecond.
- `cargo test -p openrecord-application --lib -- scene_files scene::sounds
  scene_sources`: the inputs and the plan, the ranks, the pace of a
  network stream, its end and its retries, over fakes.
- `cargo test -p openrecord-capture --test network_video`: a live stream
  sent by the test on the loopback address is decoded while it is sent;
  what is no video, a dead port and a local file are refused in words
  without the address.
- `cargo test -p openrecord-storage --lib scenes::schema`,
  `cargo test -p openrecord-ui --lib network_settings`,
  `cargo test -p openrecord-desktop --bin openrecord scene_audio`.
