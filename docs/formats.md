# File formats

Which codecs Open Record writes into which file format (container), and
what to pick. The table below is the same table the program checks before
it writes a file: a combination it does not list as "yes" is refused with
the reason, before a single byte is written (ADR-0070, proposed).

## What Open Record writes

| Codec | Encoder in Open Record | MP4 | fragmented MP4 | QuickTime (MOV) | Matroska (MKV) | WebM |
| --- | --- | :---: | :---: | :---: | :---: | :---: |
| AV1 | rav1e (software, every platform) | yes | yes | yes | yes | yes |
| H.264 | NVENC (Windows, NVIDIA) | yes | yes | yes | yes | no (format) |
| HEVC | NVENC (Windows, NVIDIA) | yes | yes | yes | yes | no (format) |
| VP8 | none yet | not written | not written | not written | yes | yes |
| VP9 | none yet | not written | not written | not written | yes | yes |
| AAC | Media Foundation (Windows) | yes | yes | yes | yes | no (format) |
| Opus | none yet | not written | not written | not written | yes | yes |
| FLAC | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |
| PCM | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |

- **yes**: Open Record writes this codec into this format.
- **not written**: Open Record does not write it there, whether or not
  the format could hold it. The message says why, and which format to
  use instead when another one takes the codec.
- **no (format)**: the format itself does not hold the codec. WebM holds
  AV1, VP8 and VP9 video and Opus or Vorbis audio only; use Matroska
  (`.mkv`) for H.264, HEVC, AAC, FLAC or PCM.
- **Encoder in Open Record**: which encoder makes the codec today. "None
  yet" means Open Record can put such packets in a file but cannot make
  them itself: there is no VP8, VP9 or Opus encoder yet. An Opus encoder
  needs libopus (native code) or a new crate, a dependency decision not
  taken yet (ADR-0226). FLAC and PCM are encoded by Open Record itself on
  every platform (ADR-0080; FLAC with fixed and linear predictors,
  ADR-0226). AAC is encoded by Windows (Media Foundation), so AAC audio is
  recorded on Windows only for now.

A video codec and an audio codec go together in a format when both have
"yes" in its column: H.264 with AAC in MP4, AV1 with Opus in WebM, HEVC
with AAC in MKV.

## Which format to choose

- **Fragmented MP4** (`.mp4`) is what recordings use. If the program or
  the computer stops during a recording, everything up to the last
  fragment (about two seconds) stays playable.
- **MP4** and **QuickTime** (`.mov`) are single-piece files with the index
  at the end, the form most editors expect. Written directly they are
  **not crash-safe**: a file whose writing stops early cannot be played.
  A recording chosen as **Classic MP4** or **MOV** is therefore written
  as fragmented MP4 and finished in place when it stops, without copying
  a sample (ADR-0264, proposed); interrupted before then, it is recovered
  as the fragmented MP4 it is. They need a video track (audio alone is
  refused) and take up to 32 AAC tracks next to it.
- **Matroska** (`.mkv`) keeps every complete cluster (about two seconds)
  if writing stops, takes the widest set of codecs, and up to 32 audio
  tracks. It is the one format that takes lossless audio: FLAC, and PCM
  as 16-bit or 24-bit integers or 32-bit floats (ADR-0098, proposed).
  An interrupted MKV recording is repaired by Open Record's recovery
  (ADR-0073).
- **WebM** (`.webm`) is the Matroska subset that web browsers play: AV1,
  VP8 or VP9 video and Opus audio.

A recording is written as fragmented MP4 unless Classic MP4, MOV,
Matroska or WebM is chosen in Settings > Recording (ADR-0123, ADR-0149,
ADR-0264, proposed). Each
recorded track of the audio routing has its codec: AAC-LC, or FLAC (16 or
24-bit) or PCM (16 or 24-bit integers, 32-bit floats), which only a
Matroska recording takes; in another format the recording is refused with
the sentence that names the codec, before anything is written (ADR-0226,
proposed). A track recorded in FLAC or PCM is streamed through an AAC
track of its own. The routing file keeps the choice; Settings does not
offer it yet.

Classic MP4 and QuickTime recordings are finished in place at their stop
(ADR-0264, proposed); a finished fragmented MP4, Matroska or WebM
recording can be remuxed to classic MP4 without re-encoding (ADR-0177,
proposed).

## What has been checked

### Playback, seeking, A/V sync and metadata

The tests write files with the program's own encoders and muxers in a
temporary folder and decode them with ffprobe and ffmpeg
(`crates/muxing/tests/playback_markers.rs` and `playback_ffprobe.rs`,
ADR-0227, proposed). Every picture of the rav1e AV1 video (90 pictures at
30 fps, a keyframe every second) shows its own index as a row of black
and white blocks, three pictures flash white, and every audio track
clicks on each flash. Measured with ffmpeg 9.1 on Windows 11:

| Check | Fragmented MP4 | MP4 | QuickTime | Matroska | WebM | Remuxed to MP4 (from fMP4, MKV) |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| Every picture decodes to its own marker, at its time | yes | yes | yes | yes | yes | yes |
| Duration within one frame of the video's (3 s at 30 fps) | yes (3.029 s with AAC: ffprobe counts the priming and padding, 29 ms, which is more than one frame above 34 fps) | yes (3.008 s) | yes (3.008 s) | yes (3.008 s; 3 s with FLAC and PCM) | yes (3 s) | yes (3.008 s) |
| A fast seek shows the keyframe at or before the target | yes | yes | yes | yes | yes | yes |
| An accurate seek shows the picture on screen at the target, or the next one | yes | yes | yes | yes | yes | yes |
| Click within one AAC frame (21.3 ms) of its flash: Media Foundation AAC, ffmpeg AAC | yes (+0.10 ms) | yes (+0.10 ms) | yes (+0.10 ms) | yes (-0.23 ms) | not verified (no Opus encoder) | yes (+0.10 ms) |
| Click within 1 ms of its flash: FLAC, PCM | not written | not written | not written | yes (-0.25 ms) | not written | not written |
| Audio starts with the first picture, the priming not played | yes | yes | yes | yes | yes (synthetic Opus silence) | not verified |
| Track name, language and default flag read back | yes | yes | yes | yes | yes | yes |
| Creation time read back (`Muxer::with_creation_time`) | yes | yes | yes | yes | yes | yes |
| Several audio tracks of different layouts (mono, stereo, 5.1) | yes | yes | yes | yes (AAC, FLAC, PCM, Opus) | yes (Opus mono and stereo) | yes (from fMP4) |
| Decodes to the end without an error | yes | yes | yes | yes | yes | yes |

- Matroska rounds every time to the millisecond, so its pictures sit up
  to half a millisecond from their MP4 times: hence the -0.23 ms.
- An accurate seek in ffmpeg starts at the picture on screen at the
  target or at the next one, depending on how the target rounds to the
  file's time base; the pictures then follow in order to the end.
- The application does not pass a creation time yet: recordings say
  "unknown" until the app builds its muxers with
  `Muxer::default().with_clock(SystemTime::now)` (ADR-0227).
- **Not verified:** the Linux CI runner (its ffmpeg is required there,
  but these checks have run on Windows with ffmpeg 9.1 only so far);
  H.264 and HEVC from NVENC (only rav1e AV1 here; B-frames are not
  seeked or synced); the A/V sync of WebM, which needs an Opus encoder;
  files longer than three seconds; other players and editors.

### Decoding by other players

On Windows 11 with Media Foundation: AV1, H.264 and HEVC next to AAC in
MP4, MOV and MKV, and AV1 in WebM, were decoded back. Other players
(QuickTime Player, VLC, browsers, editors) and other systems have not been
checked. See ADR-0070 for the details and the open questions, such as
Media Foundation showing H.264 and HEVC with B-frames 66.7 ms late in MP4
and MOV.

How several audio tracks are named, flagged and laid out in each format,
and the owner's checks in DaVinci Resolve, Premiere Pro, VLC and other
applications, are in
[`architecture/multitrack-compatibility.md`](architecture/multitrack-compatibility.md).
