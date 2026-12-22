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
  them itself: there is no VP8, VP9 or Opus encoder yet. FLAC and PCM are
  encoded by Open Record itself on every platform (ADR-0080). AAC is
  encoded by Windows (Media Foundation), so audio is recorded on Windows
  only for now.

A video codec and an audio codec go together in a format when both have
"yes" in its column: H.264 with AAC in MP4, AV1 with Opus in WebM, HEVC
with AAC in MKV.

## Which format to choose

- **Fragmented MP4** (`.mp4`) is what recordings use. If the program or
  the computer stops during a recording, everything up to the last
  fragment (about two seconds) stays playable.
- **MP4** and **QuickTime** (`.mov`) are single-piece files with the index
  at the end, the form most editors expect. They are **not crash-safe**:
  a file whose writing stops early cannot be played, so recordings do not
  use them. They need a video track (audio alone is refused) and take up
  to 32 AAC tracks next to it.
- **Matroska** (`.mkv`) keeps every complete cluster (about two seconds)
  if writing stops, takes the widest set of codecs, and up to 32 audio
  tracks. It is the one format that takes lossless audio: FLAC, and PCM
  as 16-bit or 24-bit integers or 32-bit floats (ADR-0098, proposed).
  Repairing an interrupted MKV recording is not supported yet.
- **WebM** (`.webm`) is the Matroska subset that web browsers play: AV1,
  VP8 or VP9 video and Opus audio.

Recordings are written as fragmented MP4 today; the other formats are
written by the same muxer and are not offered as recording choices yet.

## What has been checked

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
