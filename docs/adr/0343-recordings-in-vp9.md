# ADR-0343: Recordings in VP9

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.1c.2; ADR-0324 (VP8 and VP9 behind the Media
  Foundation backend), ADR-0070 (the matrix of codecs and containers),
  ADR-0090 and ADR-0262 (one encoder for Record and Go Live), ADR-0149
  (the Output section of the Recording page), ADR-0263 (the saved encoder
  settings), ADR-0310 (Opus tracks), ADR-0321 (software encoders and the
  size of the picture).
- **Code:** `crates/application/src/ports/recorder/codec.rs`;
  `apps/desktop/src/recording/program_record/chosen_codec.rs` and
  `apps/desktop/src/recording/windows/vp9_recording.rs`;
  `crates/ui/src/views/settings/recording/codec.rs`;
  `crates/storage/src/preferences/recording_codec.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0324 wrote VP8 and VP9 behind the Media Foundation backend and left
them out of the app, whose Record writes H.264 or AV1. It gives no reason
against them but that nothing asked for them. A computer with an H.264
encoder cannot record WebM at all: WebM takes AV1, VP8 or VP9, and the
AV1 encoder is only used where there is no H.264 one.

Record and Go Live share one encoder (ADR-0090). No platform the app
streams to takes VP9 over the protocols it speaks, so VP9 can never be
that encoder's codec.

Measured with `crates/encoding/tests/mf_vp9_speed.rs` on the development
machine (Ryzen 7 7800X3D) with Microsoft's encoder from the VP9 Video
Extensions, in two runs while other builds used every core, so the figures
are worse than on an idle machine. Time for one frame, median and 95th
percentile; "noise" is a picture that fills about 100 Mbit/s:

| Picture and preset | First run | Second run |
|---|---|---|
| VP9 1280×720, no noise, fastest | not measured | 16 ms, 39 ms |
| VP9 1280×720, noise, fastest | 10 ms, 16 ms | 73 ms at the median |
| VP9 1280×720, noise, balanced | 13.7 frames per second | not measured |
| VP9 1920×1080, noise, fastest | 25 ms, 37 ms | 45 to 56 ms at the median |
| VP8, noise | 1280×720 at 28 to 43 frames per second | 77 to 317 ms, 1 to 2.3 s |

Microsoft's H.264 encoder took 41 ms at the median for 1280×720 of noise
in the second run, so the machine and not VP9 alone explains it.

## Decision

### 1. The codec is a choice of recordings alone

`RecordingCodec` is `Usual`, the codec of the encoder Record and Go Live
share, or `Vp9`. It is kept in `preferences.json` (format 31,
`recording_codec`) apart from the recording format, and applies where the
matrix of ADR-0070 says that format takes VP9: Matroska and WebM.
`RecordingCodec::in_container` is the one place that says so, for Settings
and for the launcher. Choosing MP4 and then WebM again finds VP9 again.

### 2. An encoder of its own

A recording in VP9 runs on a pipeline beside the program: the scene or the
canvas composed and read back as ADR-0321 does it, Microsoft's software
encoder, the tracks of the routing in their own codecs, and the same
journal, split, space and recovery as every other recording. Go Live is
not touched: neither its codecs nor its encoder know of VP9. While live,
Record says "Recording in VP9 on an encoder of its own.".

The picture is 1280×720 pixels at 30 frames per second at most, with the
encoder's fastest preset and no B-frames; the rate control of Settings >
Output is kept. A larger canvas is made smaller, a 60 fps one gives every
second picture. The measurements above say why.

### 3. Nothing is probed at launch

The encoders are listed, none opened, when a recording asks for VP9 or
when the Recording page shows a format that takes it, on a thread of its
own; the page is drawn at once and again when the answer is there.

### 4. A computer without the encoder

The page says that VP9 is not offered, and what to install. A choice made
before, or kept in settings brought from another computer, does not lose a
recording: in Matroska it is made in the usual codec with a note under
Record. In WebM, where H.264 does not fit, the start is refused with "No
VP9 encoder works here." and no file is left.

## Options considered

- **VP8 too.** The same MFT encodes it, but it was slower than VP9 here
  and took seconds for some frames. It stays in the backend and the
  muxers.
- **VP9 as a `VideoPath` of the program.** One pipeline less while only
  recording, but Go Live would have to leave it when it starts, in the
  middle of a file.
- **The graphics card's VP9 encoder** (Intel's drivers register one). It
  would lift the size limit, and nothing here can try it. Left for a
  computer that has one.
- **VP9 at the canvas's own size.** At 1920×1080 the fastest preset made
  37 frames per second here in the better run, too few for 60.
- **Refusing Matroska too without an encoder.** A user who presses Record
  wants the recording more than its codec.

## Consequences

- WebM can be recorded on a computer with an H.264 encoder.
- A recording in VP9 while live composes and encodes a second time.
- Such a recording does not fill the replay buffer, which rides on the
  program's encoder (ADR-0121); the page says so.
- Such a file is not converted to classic MP4, which Open Record does not
  write VP9 in; the page says so.

## Not verified

- Any graphics card's VP9 encoder: none was opened.
- A recording of hours in VP9, and one on a slower processor: at 720p30
  the encoder may not keep up there, and frames are then dropped and
  counted as for every encoder.
- The page and a recording from the app's own window: the tests drive the
  same view and the same launcher without one.
