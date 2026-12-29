# Multitrack audio in editors and players

Status: **checked in DaVinci Resolve and Adobe Premiere Pro, by people, on
2026-12-29.** In Resolve the owner reports six tracks named Audio 1 to Audio 6,
all in sync. In Premiere Pro a friend of the owner reports that the file works;
the version, the track names and the sync were not told. VLC and the others
were not tried. Everything else rests on ffprobe and ffmpeg: no editor or
player was run for this document. `TASK.md` 6.1t asks for
compatibility with DaVinci Resolve, Adobe Premiere Pro, VLC and other
applications; that check needs the applications, so it is the owner's
(section 5). Related records: ADR-0022 (multitrack audio), ADR-0070
(containers and the classic MP4 and QuickTime writer), ADR-0122
(remux), ADR-0138 (track layouts in recordings), all proposed.

Every statement in section 4 about what an application does comes from
general knowledge of how those applications are documented and used, not
from a test or from their documentation read today. Each one is marked
**to be checked by the owner**, and none of them may be quoted as a
result until it is.

## 1. What Open Record writes into each file

What the muxers put in a file for its audio tracks. Each row is covered by
a test of `openrecord-muxing` (unit tests on the bytes, and
`tests/multitrack_layouts.rs` reading the files back with ffprobe and
decoding every channel with ffmpeg when they are installed).

| | MP4 (classic) | Fragmented MP4 | QuickTime (MOV) | Matroska (MKV) | WebM |
|---|---|---|---|---|---|
| Audio codecs | AAC, Opus | AAC, Opus | AAC | AAC, FLAC, PCM, Opus | Opus |
| Audio tracks | 1 to 32, after one video track | 1 to 32, after one video track | 1 to 32, after one video track | 1 to 32 | 1 to 32 |
| Track name | handler name (`hdlr`, C string) and user data `udta/name` | same as MP4 | handler name (`hdlr`, Pascal string, cut at 255 bytes on a character boundary) and `udta/name` | `Name` | `Name` |
| Language | `mdhd` (ISO 639-2/T, `und` when unknown) | `mdhd` | `mdhd` | `Language` | `Language` |
| Default track | only the default track has the `tkhd` enabled flag; every audio track is "in movie" and "in preview" | same as MP4 | same as MP4 | `FlagDefault` 1 on the default track, 0 on the others; `FlagEnabled` left at its default (1) | same as MKV |
| Alternatives | every audio track in alternate group 1, so a player plays one at a time | same as MP4 | same as MP4 | (no such element) | (no such element) |
| Channel layout | the AAC `AudioSpecificConfig` in `esds` (1, 2 or 6 channels) | same as MP4 | version 1 sound description and a `chan` box (mono or stereo tag) for 1 and 2 channels; version 2 sound description for 6 channels, layout from the `AudioSpecificConfig`; both as FFmpeg 9.1 writes AAC | `Channels`; AAC and FLAC carry their own layout; PCM has none (ffmpeg names no layout for it, the channels still decode in order) | `Channels`, Opus mapping family 0 (1 or 2 channels) |
| Encoder delay | edit list | edit list | edit list | `CodecDelay` (Opus also `SeekPreRoll`) | same as MKV |

How ffprobe shows these, as the tests check them: an MP4, fragmented MP4
or MOV track's name is both `tags.handler_name` and `tags.name`; a
Matroska track's name is `tags.title`; the language is `tags.language`;
the default track is `disposition.default = 1`, and only it.

The `udta/name` box and the QuickTime `chan` box and version 2
description were added for this task, so that the files carry what
FFmpeg's own MP4 and MOV muxers write for a titled stream: FFmpeg is what
OBS Studio and many other recorders mux with, and their multitrack files
are the ones editors are most often given. That this makes any editor
show the names is **to be checked by the owner**.

## 2. What a recording gives an editor

- **Recordings** are written as fragmented MP4, Matroska or WebM, never
  directly as classic MP4 or MOV, which are lost whole if the program stops
  before the end (ADR-0070). When Settings > Recording asks for **Classic
  MP4** or **MOV**, the fragmented MP4 is finished in place as one at its
  clean stop (ADR-0264).
- **Remux** (by hand, or automatically after each recording when the
  preferences ask; ADR-0122) copies a finished fragmented MP4 into a
  classic MP4 with the `moov` first. It keeps every track box, so the
  names, languages, default flag and alternate group survive; the test
  reads the remuxed file back like the others.
- **Not done**: a remux from Matroska to MP4 or MOV. A Matroska recording
  that an editor does not open has to be remuxed elsewhere, for example
  `ffmpeg -i in.mkv -map 0 -c copy out.mov` (AAC only; FLAC and PCM
  tracks do not go into MP4 or MOV through Open Record's writers).

## 3. Test files for the owner's checks

```
OPENRECORD_KEEP_MEDIA=1 cargo test -q -p openrecord-muxing --test multitrack_layouts -- --nocapture
```

The files stay in the `multitrack-layouts` folder of Cargo's
`CARGO_TARGET_TMPDIR` (`target/tmp/multitrack-layouts` with the default
target directory). On Windows the AAC comes from Media Foundation, the
encoder a recording uses. Each file holds two seconds of AV1 video
(160×90, a moving gradient) and these audio tracks:

| Track | Channels | Language | Tones (Hz), per channel |
|---|---|---|---|
| Voice | mono | eng | 440 |
| Game | stereo | und | L 520, R 660 |
| Bed | 5.1 | fra | L 780, R 940, C 1180, LFE 70, Ls 1420, Rs 1660 |

| File | What it is |
|---|---|
| `aac-FMp4.mp4` | fragmented MP4, Voice is the default |
| `aac-FMp4-remuxed.mp4` | the same file through Open Record's remux |
| `aac-Mp4.mp4` | classic MP4, Voice is the default |
| `aac-Mov.mov` | QuickTime, Voice is the default |
| `aac-Mkv.mkv` | Matroska, Voice is the default |
| `default-FMp4.mp4`, `default-Mp4.mp4`, `default-Mov.mov`, `default-Mkv.mkv` | the same tracks with Game the default |
| `mixed-Mkv.mkv` | Matroska with six tracks: the three above, then FLAC 5.1 "Bed lossless", PCM stereo "Game PCM" and Opus stereo "Silence" (Opus is silent) |
| `opus-WebM.webm` | WebM with two silent Opus tracks, "Voice" (default) and "Game" |

An editor that does not decode AV1 refuses these files whatever their
audio. For those, use a real recording with H.264 from NVENC instead
(section 5.1).

## 4. What each application is documented to do

Every line of this section is **to be checked by the owner**. It records
what is commonly documented or reported, to say what to look at, not
what happens.

### 4.1 DaVinci Resolve

- MP4 and MOV with several AAC tracks import as one clip; the clip's
  audio tracks are listed in Clip Attributes, Audio, where each embedded
  track can be given a format (mono, stereo, 5.1) and placed on its own
  timeline track. *To be checked by the owner.*
- Fragmented MP4 is read like MP4 by recent versions. *To be checked by
  the owner.*
- Matroska import exists in recent versions; older ones refuse `.mkv`.
  *To be checked by the owner.*
- AAC decoding is missing from some editions on Linux, so AAC tracks are
  silent or the clip is refused there. *To be checked by the owner.*
- AV1 decoding depends on the version and on hardware decode support.
  *To be checked by the owner.*
- Track names from the file are not known to be shown; Resolve numbers
  embedded tracks. *To be checked by the owner.*

### 4.2 Adobe Premiere Pro

- MP4 and MOV with several audio streams import as one clip whose audio
  channels follow the "Default Audio Tracks" preference ("Use File" keeps
  one clip track per stream), changed later with Modify, Audio Channels.
  *To be checked by the owner.*
- Matroska is not imported. *To be checked by the owner.*
- Fragmented MP4 has been reported to import badly (wrong duration,
  missing audio or slow seeking); a remuxed classic MP4 is the safe form.
  *To be checked by the owner.*
- Whether tracks not flagged enabled in `tkhd` are imported, and whether
  stream names are shown, is not known. *To be checked by the owner.*
- 5.1 AAC imports as a 5.1 clip track or as six mono channels depending
  on the preference. *To be checked by the owner.*
- AV1 import depends on the version and the platform. *To be checked by
  the owner.*

### 4.3 VLC

- MP4, fragmented MP4, MOV, MKV and WebM play; one audio track at a time,
  the default one first (MP4 and MOV: the enabled track; Matroska:
  `FlagDefault`). *To be checked by the owner.*
- Audio, Audio Track lists every track, with its name and language when
  the file gives them; the menu switches tracks during playback.
  *To be checked by the owner.*
- Tools, Codec Information shows each stream's codec, channels and rate.
  *To be checked by the owner.*
- Which of the MP4 handler name or `udta/name` VLC shows is not known.
  *To be checked by the owner.*

### 4.4 Other applications

- **mpv** and **ffplay**, FFmpeg-based: every track listed with the names
  and languages ffprobe reports (section 1); `--aid` or `#` switches.
  *To be checked by the owner.*
- **Shotcut** and **Kdenlive**, FFmpeg-based editors: one audio stream per
  clip, picked in the clip's properties; several streams need several
  clips. *To be checked by the owner.*
- **Audacity** with its FFmpeg import: offers to import each stream as
  its own track. *To be checked by the owner.*
- **QuickTime Player** and **Final Cut Pro** (macOS): MP4 and MOV only, no
  Matroska; QuickTime Player plays the enabled track of the alternate
  group. Final Cut Pro's handling of several audio tracks is not known.
  *To be checked by the owner.*
- **Windows Media Player** and **Films & TV** (Media Foundation): MP4 and
  MOV play with the enabled track; Matroska depends on the version.
  *To be checked by the owner.*

## 5. The owner's manual checks

For every application and file: note the application's version, the
operating system and whether it is a free or paid edition, then record
the result in the table of section 6.

### 5.1 Files

1. Make the test files of section 3.
2. Make one real recording with six recorded tracks: on Settings, Audio,
   route a different source to at least three of them (a microphone,
   desktop sound, a music player) and give the tracks distinct names
   where the page allows it; record with H.264 (NVENC) if the machine has
   it, about 30 seconds with a clap at the start, and stop. Set
   "Convert finished recordings" to "Classic MP4" first, so the
   recording is also remuxed to a classic MP4 beside it.
3. Run `ffprobe -v error -show_entries stream=index,codec_name,channels,channel_layout:stream_tags:stream_disposition=default -of compact <file>`
   on each file: it must list every audio stream with the right name,
   language and exactly one default, as the tests check.

### 5.2 DaVinci Resolve

1. Media page: import each file of section 5.1. Note any file refused.
2. Right-click the clip, Clip Attributes, Audio: count the tracks (three
   for the test files, six for the recording) and note the format each
   is given (mono, stereo, 5.1).
3. Make a timeline from the clip: note how many audio tracks are made,
   their order, and whether the track names Voice, Game, Bed appear
   anywhere.
4. Play each track solo: Voice is a 440 Hz tone, Game 520 Hz left and
   660 Hz right, Bed as in section 3 (check that the 70 Hz tone is on the
   LFE channel and 1180 Hz on the centre). For the recording, check that
   the clap lines up on every track and with the video.
5. Repeat on Linux if the owner uses it there, noting whether AAC plays.

### 5.3 Adobe Premiere Pro

1. Note the setting of Preferences, Timeline (or Audio), Default Audio
   Tracks.
2. Import `aac-FMp4.mp4`, `aac-FMp4-remuxed.mp4`, `aac-Mp4.mp4`,
   `aac-Mov.mov`, the `default-*` files and the recording; try
   `aac-Mkv.mkv` and note whether it is refused.
3. For each clip: Modify, Audio Channels: note how many clip channels or
   tracks it shows and their format.
4. Drop each clip in a new sequence: count the audio tracks made, play
   each one solo and check the tones as in 5.2 step 4; check the clip's
   duration (2.000 s for the test files).
5. For `default-*`: note whether the second track (Game) is imported
   like the others or treated differently (it is the only enabled one).
6. Note whether any track name from the file is shown.

### 5.4 VLC

1. Open each file of section 5.1, including `mixed-Mkv.mkv` and
   `opus-WebM.webm`.
2. Note which track plays first: Voice for `aac-*`, Game for `default-*`.
3. Audio, Audio Track: note the labels (name, language) of every entry;
   switch to each and listen.
4. Tools, Codec Information: note each stream's codec, channels and rate.
5. Seek to the middle and to the end of each file and note any error.

### 5.5 Other applications

For each application of section 4.4 the owner uses: open the files,
count the audio tracks offered, note the names shown and which track
plays by default, and play each track once.

## 6. Results

Empty until the owner runs section 5. One row per application, version
and system; one cell per file family: "ok" or what went wrong.

| Application, version, system | fMP4 | remuxed MP4 | MP4 | MOV | MKV | WebM | Names shown | Default followed | Recording |
|---|---|---|---|---|---|---|---|---|---|
| DaVinci Resolve | | | | | | | | | |
| Adobe Premiere Pro | | | | | | | | | |
| VLC | | | | | | | | | |

## 7. Not done

- No application of section 4 was run; nothing in it is a result.
- No `chan` box for 5.1 in MOV, and no `chnl` box in MP4: FFmpeg 9.1
  writes neither for AAC, and the `AudioSpecificConfig` names the
  layout. Whether an editor wants one is to be checked by the owner.
- No timecode track: files start at 00:00:00:00 in editors that read
  timecode.
- No `kind` or `tagc` boxes, no Matroska `LanguageBCP47`, no
  `FlagCommentary` or `FlagOriginal`.
- FLAC and PCM are written to Matroska only, so lossless
  multitrack audio cannot reach an editor that reads only MP4 and MOV.
- No remux from Matroska to MP4 or MOV (section 2).
- The checks of section 1 ran on Windows with ffprobe and ffmpeg 9.1;
  Linux and macOS were not run here (the Linux CI runner sets
  `OPENRECORD_REQUIRE_FFPROBE=1`).
