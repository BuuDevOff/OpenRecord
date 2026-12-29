# Checks waiting for hardware nobody here has

The code behind these is written, and the app uses it when it meets the
hardware. It has never run on that hardware. By the owner's decision of
2026-12-28 these checks are kept here, with the tests: they are not tasks of
`TASK.md` and its percentage does not count them. Until a line is ticked,
the [support matrix](support-matrix.md) and the release notes say
"untested".

If you have one of these cards, a run and what it printed is a real help:
open an issue with it.

## An Intel graphics card

The encoder is reached through Windows (ADR-0324, ADR-0330), as AMD's is,
which ran on 2026-12-28.

- [ ] H.264, with a stream that joins and leaves:
  `$env:OPENRECORD_TEST_CARD='intel'; cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_the_program`
- [ ] HEVC, with its bitrate lowered halfway:
  `$env:OPENRECORD_TEST_CARD='intel'; cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_hevc`
- [ ] One recording in the app, on a computer without an NVIDIA card, with
  Settings > Output naming Intel's encoder. The file plays. If it names Microsoft's
  encoder instead, the page says why: note it, eighteen reports of 0.9.0-alpha.4
  were in that case (ADR-0436).

## An NVIDIA GeForce RTX 40 or later

These cards encode AV1 (ADR-0360).

- [ ] The encoder alone:
  `cargo test -p openrecord-nvenc --test nvenc_live av1 -- --nocapture`
- [ ] One recording in the app with AV1 chosen in Settings > Recording,
  played back. Recorded once (2026-12-29, a performance report of
  0.9.0-alpha.4): 295 s at 1080p60 on an RTX 4090, 18,189 pictures, none skipped
  by the encoder. Left: someone plays such a file.
- [ ] The same with nothing chosen: the default is AV1 there (ADR-0435). With the
  clips on, the recording is in H.264.
- [ ] One stream in AV1 to a server that takes it.
