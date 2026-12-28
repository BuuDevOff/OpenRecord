# ADR-0405: Cut a video to the exact frame

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.4b; ADR-0390 (the cut that encodes nothing),
  ADR-0122 (the remuxes), ADR-0261 (free space while a file is written),
  ADR-0301 (a second session of the program's encoder), ADR-0330 (encoders
  that read textures), ADR-0354 (the Library tab).
- **Code:** `crates/muxing/src/remux_edit.rs`, `remux_edit_file.rs`;
  `VideoEditor` in `crates/application/src/ports/remux/edit.rs`;
  `RemuxService::cut_exact` in `crates/application/src/services/remux/edit.rs`;
  `apps/desktop/src/recording/clip_edit.rs`;
  `crates/ui/src/views/library/trim.rs`.

## Context

ADR-0390 copies the pictures of a part, so the part starts at the keyframe
before the place chosen, up to a few seconds early. A picture between two
keyframes can only be the first of a file if it is encoded again. The pictures
after the next keyframe need nothing.

## Decision

1. **Only what the cut needs is encoded.** The pictures from the start to the
   next keyframe are decoded and encoded; the rest is copied. A part that
   starts at a keyframe encodes nothing. Sound is always copied, as in
   ADR-0390.
2. **The end is exact too.** It needs no encoding, except when the last
   pictures were decoded with the help of pictures shown after the end
   (B-frames): the last group is then encoded as well.
3. **A keyframe is used only if it stands alone:** every picture before it in
   the file is shown before it, every one after it after it. The run encoded
   holds at least two pictures, else it goes on to the keyframe after, because
   two keyframes in a row from two encoders could not be told apart in H.264.
4. **The new pictures must have the file's own codec configuration**, byte for
   byte (`avcC`, `av1C`), because the file has one for all of its pictures.
   The encoder of the program is opened with the settings kept, then with its
   own, at the rate of a recording, then of a stream. The first one that
   writes this configuration is used. The check is made on the encoder's
   first packet, before anything is written.
5. **No other way is tried.** A second description, or parameter sets among
   the pictures, would play in some players only.
6. **Otherwise the cut is refused, in words, and the cut of ADR-0390 is
   offered** by a button beside the reason. It is never made unasked: the
   person asked for an exact start. This is so for other settings, another
   codec, an HDR video (its pictures are read in SDR), an encoder that does
   not open, and a video whose pictures are not read at the times its samples
   have.
7. **Two buttons.** Save this part encodes nothing and works on every system.
   Save the exact part says what it encodes.
8. **The file is only read.** The packets wait in `<new name>.pictures`; the
   new file is written to a partial file and renamed. Both are removed when
   the cut fails, is cancelled, or the app exits.

## Alternatives considered

- **Encode the whole part:** always possible, but loses quality everywhere and
  takes time in proportion to the part.
- **Hide the pictures before the start with the edit list:** refused in
  ADR-0390: they stay in the file.

## Consequences

- A file recorded before the encoder, its driver or its B-frames were changed
  may be refused.
- There is no reader of video files outside Windows yet: on Linux and macOS
  the button is disabled and says so. Save this part works there.
- The encoder of a graphics card reached through Media Foundation (AMD,
  Intel) is given pictures in CPU memory, not textures.
- A crash in the middle of a cut leaves its unfinished files beside the video.

## Compliance and license notes

No dependency.
