# File formats

Which codecs Open Record writes into which file format (container), and
what to pick. The table below is the same table the program checks before
it writes a file: a combination it does not list as "yes" is refused with
the reason, before a single byte is written (ADR-0070, proposed).

## What Open Record writes

| Codec | Encoder in Open Record | MP4 | fragmented MP4 | QuickTime (MOV) | Matroska (MKV) | WebM |
| --- | --- | :---: | :---: | :---: | :---: | :---: |
| AV1 | NVENC (Windows, GeForce RTX 40 and later), rav1e (software, every platform) | yes | yes | yes | yes | yes |
| H.264 | NVENC (Windows, Linux, NVIDIA), Media Foundation (Windows), VA-API (Linux), VideoToolbox (macOS) | yes | yes | yes | yes | no (format) |
| HEVC | NVENC (Windows, Linux, NVIDIA), Media Foundation (Windows), VA-API (Linux), VideoToolbox (macOS) | yes | yes | yes | yes | no (format) |
| VP8 | Media Foundation (Windows) | not written | not written | not written | yes | yes |
| VP9 | Media Foundation (Windows) | not written | not written | not written | yes | yes |
| AAC | Media Foundation (Windows), AudioToolbox (macOS), the FFmpeg installed on the computer (Linux, mono and stereo) | yes | yes | yes | yes | no (format) |
| Opus | libopus (software, every platform) | yes | yes | not written | yes | yes |
| FLAC | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |
| PCM | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |

- **yes**: Open Record writes this codec into this format.
- **not written**: Open Record does not write it there, whether or not
  the format could hold it. The message says why, and which format to
  use instead when another one takes the codec.
- **no (format)**: the format itself does not hold the codec. WebM holds
  AV1, VP8 and VP9 video and Opus or Vorbis audio only; use Matroska
  (`.mkv`) for H.264, HEVC, AAC, FLAC or PCM.
- **Encoder in Open Record**: which encoder makes the codec today. NVENC's
  AV1 has run in recordings on one RTX 4090; no one has checked that such a
  file plays (ADR-0360). "None
  yet" means Open Record can put such packets in a file but cannot make
  them itself. Opus is encoded by
  libopus, built into the program on every platform (ADR-0310, accepted).
  FLAC and PCM are encoded by Open Record itself on
  every platform (ADR-0080; FLAC with fixed and linear predictors,
  ADR-0226). Open Record ships no AAC encoder:
  it uses that of the system, or on Linux that of an installed FFmpeg. Where
  there is none, tracks set to AAC are recorded in Opus, and RTMP and SRT
  streams, which carry AAC only, are refused with the reason (ADR-0424).

A video codec and an audio codec go together in a format when both have
"yes" in its column: H.264 with AAC in MP4, AV1 with Opus in WebM, HEVC
with AAC in MKV.

H.264, HEVC and AAC are covered by patents in some countries. Open Record ships
no encoder for them and uses those of your computer; what you do with the
files, above all commercially, may carry obligations of its own. AV1, VP9,
Opus and FLAC are published as free to use.

## Which format to choose

- **Fragmented MP4** (`.mp4`) is what recordings use. If the program or
  the computer stops during a recording, everything up to the last
  fragment (about two seconds) stays playable. When it stops cleanly,
  its length is written in its header (ADR-0433).
- **MP4** and **QuickTime** (`.mov`) are single-piece files with the index
  at the end, the form most editors expect. Written directly they are
  **not crash-safe**: a file whose writing stops early cannot be played.
  A recording chosen as **Classic MP4** or **MOV** is therefore written
  as fragmented MP4 and finished in place when it stops, without copying
  a sample (ADR-0264, proposed); interrupted before then, it is recovered
  as the fragmented MP4 it is. They need a video track (audio alone is
  refused) and take up to 32 audio tracks next to it: AAC, and Opus in
  Classic MP4. Some video editors and players do not read Opus in MP4.
- **Matroska** (`.mkv`) keeps every complete cluster (about two seconds)
  if writing stops, takes the widest set of codecs, and up to 32 audio
  tracks. It is the one format that takes lossless audio: FLAC, and PCM
  as 16-bit or 24-bit integers or 32-bit floats (ADR-0098, proposed).
  An interrupted MKV recording is repaired by Open Record's recovery
  (ADR-0073).
- **WebM** (`.webm`) is the Matroska subset that web browsers play: AV1,
  VP8 or VP9 video and Opus audio. Record a WebM file with sound by
  choosing Opus for the recorded tracks in Settings > Audio; the picture
  must be AV1 or VP9: AV1 without a choice where the graphics card encodes it
  (ADR-0360, ADR-0435, proposed), VP9 when chosen in Settings > Recording where Windows
  has an encoder for it (ADR-0343, proposed), at 1280×720 and 30 frames per
  second at most. VP8 is not offered.

A recording is written as fragmented MP4 unless Classic MP4, MOV,
Matroska or WebM is chosen in Settings > Recording (ADR-0123, ADR-0149,
ADR-0264, proposed). Each
recorded track of the audio routing has its codec, chosen in Settings >
Audio: AAC; Opus, which MP4, Classic MP4, MKV and WebM take (ADR-0310,
accepted); or FLAC or PCM, which only MKV takes (ADR-0226). In a format
that does not take a track's codec the recording is refused with the
sentence that names the codec, before anything is written. Settings offers
FLAC and PCM in 24-bit samples; the routing file also holds their 16-bit
forms and 32-bit float PCM. A track recorded in Opus, FLAC or PCM is
streamed through an AAC track of its own.

Opus tracks are 48 kHz in packets of 20 ms, in mono, stereo, 5.1 or 7.1,
from 64 to 160 kbit/s (mono), 96 to 256 (stereo), 256 to 768 (5.1) and 384
to 1024 (7.1). The file says how many samples the decoder has to leave out
at the start (6.5 ms) and at the end, so the sound starts and ends with
the picture.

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
| Click within one AAC frame (21.3 ms) of its flash: Media Foundation AAC, ffmpeg AAC | yes (+0.10 ms) | yes (+0.10 ms) | yes (+0.10 ms) | yes (-0.23 ms) | yes (Opus, sample by sample) | yes (+0.10 ms) |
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
- **Opus** from the program's encoder is decoded by ffmpeg to exactly the
  samples given, in their places and channels (mono, stereo and 5.1), in
  Matroska, WebM and MP4, and in the MP4 made from a fragmented MP4 or a
  Matroska file (`crates/muxing/tests/opus_containers.rs`, ADR-0310). Of a
  fragmented MP4 itself ffmpeg also plays the encoder's padding, up to
  20 ms of silence at the end.
- The application stamps each recording, split part and saved replay
  with the time its file was opened (ADR-0227).
- The Linux CI runner passed the same checks with its own ffmpeg, which
  it requires (GitHub Actions run 51093168010, 2026-12-22).
- **Not verified:** H.264 and HEVC from NVENC (only rav1e AV1 here;
  B-frames are not seeked or synced); files longer than three seconds;
  other players and editors.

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
