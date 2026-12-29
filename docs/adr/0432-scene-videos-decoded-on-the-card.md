# ADR-0432: The videos of a scene are decoded on the graphics card

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0193 (video file sources), ADR-0303 (HDR video),
  ADR-0355 (the previews' shared device), ADR-0357 (the player decodes on
  the card), ADR-0359 (half a frame between two pictures), ADR-0028 and
  ADR-0127 (images and masks).
- **Code:** `crates/capture/src/video_file.rs`,
  `crates/capture/src/video_file/on_the_card.rs`,
  `crates/capture/src/still_image/shared.rs`,
  `crates/capture/src/windows/duplication/pump.rs`,
  `crates/application/src/ports/program.rs`,
  `crates/application/src/ports/program/video_file.rs`.
- **Tests:** `crates/capture/src/video_file/scene_tests.rs`, the unit
  tests of `shared.rs` and `pump.rs`, `tests/tests/video_file_source.rs`.
- **Supersedes / superseded by:** changes ADR-0193 on one point: on
  Windows a video file of a scene is no longer always decoded by the
  processor.

## Context

Each view of a scene (preview, Program view, canvases, virtual camera) has
its own inputs. Each decoded the scene's video files on the processor: a
report from an i7-7700 with an Intel HD 630 shows about 20 % of the whole
processor for a scene with one video file. Each view also decoded the same
images and masks again and kept its own copy.

## Decision

1. `VideoFileReader` gains `open_for_scene(path)`, which is `open` by
   default. On Windows the card decodes and does nothing else: the NV12
   picture comes back as the decoder wrote it, and the same code converts
   it to BGRA. The next picture is asked for before the present one is
   converted, so that both advance together.
2. Only H.264, HEVC, VP9 and AV1, for which every decoder gives the same
   bytes, and only plain NV12. HDR, other formats, a file the card refuses
   and a system without a card stay with the processor. When the card fails
   on the way, the file is opened again on the processor and goes on after
   the last picture given.
3. The scenes' files share a device of their own, apart from the one the
   previews draw on: the video of a recording does not wait for that
   drawing, nor stop with it (ADR-0355, point 5). The files of every view
   take turns on it, those of a recording too. It is kept five seconds after
   its last file, since making one takes longer than opening the next file
   of a playlist.
4. `StillImageLoader` gains `load_shown(path)`, which is `load` by default.
   The views use it for images and masks. On every system a picture shown
   now is given again to the next view that asks for the same file, by
   path, length and time of writing. A thread forgets the ones nobody
   shows, every two seconds, and ends with the last.
5. Desktop duplication asks for a frame at least half a frame, of the rate
   asked for, after it asked for the one before, as
   Windows.Graphics.Capture is asked to. A copy that takes longer than that
   is not waited for on top.

## Options considered

- **The previews' device.** No other device to make, but a lost or busy
  preview would hold the recording's video.
- **The card converts to BGRA too, or keeps the picture.** Cheaper still,
  but its colours are not those of the processor to the last bit, and the
  canvases draw on other devices.
- **MPEG-2 on the card.** Its pictures differ a little from the
  processor's: the format leaves the rounding to the decoder.
- **Weak references to the images.** One keeps the whole memory of the
  picture it points to.

## Consequences

Measured on an RTX 3090 Ti with H.264 of 1920×1080 at 60 a second, at its
own speed, in a test without the app, while other work ran:

| | Processor | Card |
|---|---|---|
| One view | 113 % of a core, 210 MiB | 51 %, 194 MiB |
| Four views | 533 % of a core, 827 MiB | 222 %, 445 MiB |
| First picture, device to make | 150 ms | 410 ms |
| First picture, device there | 100 ms | 60 ms |

- The first video after a while shows about a quarter of a second later.
- The conversion to BGRA is still the processor's, once per view.
- The card's memory was not measured.

## Not done

- Measured on one NVIDIA card. Intel and AMD cards are to be tried.
- No card was taken away while it ran: the tests make the reader leave it.
- One decode for all the views of a file, and one connection for all the
  views of a network address: each view has its own place in the file and
  its own Reconnect.
