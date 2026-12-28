# ADR-0407: H.264 and HEVC files decoded by NVIDIA cards on Linux

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0394 (files played off Windows), ADR-0401 (NVENC on
  Linux), ADR-0301 (Instant Delay), ADR-0405 (cuts to the exact frame),
  ADR-0406 (vertical versions).
- **Code:** `crates/capture/src/system_files/nvdec.rs` and `nvdec/`.
- **Tests:** `nvdec/tests.rs`; `apps/desktop/src/recording/clip_edit_live.rs`.
- **Supersedes / superseded by:** nothing.

## Context

On Linux, H.264 and HEVC files are decoded through VA-API (ADR-0394), which
NVIDIA's driver does not provide. A computer with an NVIDIA card records both
through NVENC (ADR-0401) and could not read its own files back: no player, no
video source, no exact cut, no vertical version, no Instant Delay.

## Decision

1. **The driver's own decoder, NVDEC**, through `libnvcuvid.so.1` and
   `libcuda.so.1`. They come with the driver and are loaded when a video first
   needs them. Without them, or when one lacks a function used here, there is
   no decoder and the app says so, as before.
2. **After VA-API.** It is asked when no card decodes the video through VA-API,
   so nothing changes on other computers.
3. **The driver's parser reads the stream.** It keeps the pictures others are
   predicted from and says when each is shown. The parameters of a picture go
   from its callback to the decoder unread, so their large structures, one for
   each codec, are not declared.
4. **Refused when the video is opened.** The first settings of the stream give
   its depth and size, and the driver says whether the card decodes them: 4:2:0
   of 8 or 10 bits.
5. **Pictures stay on the card until they are read.** One passed over by a seek
   is not copied. The parser takes the place of a picture again once it was
   shown; if something still holds it, it is copied to memory first.
6. **Little memory of the card:** the places the stream needs and two more, one
   output picture, and one CUDA context for all the decoders of a card,
   destroyed with the last. The context is current on a thread only during the
   calls.
7. **CUDA is loaded by a second, small piece of code.** `openrecord-nvenc` has
   one already, but an adapter does not depend on another
   (`docs/dev/architecture.md`), and the GPU crate takes no such library. Seven
   functions are declared twice.

## Where the declarations come from

From the documentation of crates on docs.rs, none of them a dependency. No
NVIDIA header was read and nothing was downloaded.

- `nvidia-video-codec-sdk` 0.4.0 (MIT): structures, values and signatures. Its
  `bindgen` assertions give every size and offset, which are checked again when
  the app is built.
- `mini-nvcodec` 0.2.1 (its `LICENSE-MIT` and `LICENSE-APACHE`): the same
  fields and signatures, written separately for a later API. It agrees on all
  that is used.
- `cust_raw` 0.11.3 (MIT OR Apache-2.0): CUDA.

Not cross-checked:

- CUDA's `cuMemcpyDtoH_v2` and `CUdeviceptr`: `cust_raw` alone.
- The numbers of the codecs and formats: `nvidia-video-codec-sdk` alone.
- What no declaration says was found by comparing pictures with FFmpeg's: the
  colour plane follows the rows shown, not those stored; the sequence callback
  answers with the count of places; a parser starts again from the headers
  after the end of a stream.
- That a driver older than the count of places leaves its field at 0, and
  takes the answer of the sequence callback. 17 places, and the two more, are
  then asked for. No such driver was tried.
- That a picture may be read on one thread while its decoder decodes on
  another. Nothing here does it.

## Options considered

- **The project's own reading of the headers, as for VA-API:** the driver's
  structures for each codec would have to be declared and filled in.
- **VA-API over NVDEC (`nvidia-vaapi-driver`):** the user would have to install
  and set it up. Where it is, VA-API finds it first.
- **FFmpeg or GStreamer:** refused by ADR-0394.
- **Every picture copied as it is decoded:** simpler, but a seek would copy
  every picture from the last keyframe.

## Consequences

- H.264 and HEVC files play, and can be cut, with an NVIDIA card on Linux.
- Pictures are copied to memory, like those of VA-API.
- The CUDA context is not NVENC's: while a video is decoded and another is
  encoded, the card holds two.
- The smallest pictures a card decodes are its own to say; smaller ones are
  refused.
- The driver's parser is a program fed with files from anywhere, in the app's
  process. Damaged files are part of the tests; that is no proof.
- What was run, on 2026-12-28, is an RTX 3090 Ti in a Debian 12 container under
  WSL2, with the driver 621.40 of Windows behind it. A native Linux driver
  remains to be tried, and so does a computer with two NVIDIA cards.
  - Fourteen files give the pictures of FFmpeg to the last bit: H.264 with
    B-frames, weights, 16 references and slices; HEVC of 8 and 10 bits; 642 x
    362; one cut on every side by its headers.
  - Seeks in MP4, Matroska and MPEG-TS give the picture shown then. The pictures
    passed over were not copied, and none was copied because its place was taken.
  - The size changed three times inside a stream.
  - A 1080p picture took 4.0 ms in H.264 and 3.9 ms in HEVC, conversion to BGRA
    included, in a release build. The memory used on the card rose by about
    300 MiB meanwhile, the CUDA context included: one reading of the whole
    card, on a desktop in use.
  - A tall version and exact cuts of files encoded by NVENC and rav1e, and cuts
    of two recordings of the app, are whole for FFmpeg and start at the frame
    asked for.
- A file cut short plays up to its last whole picture, or is refused when its
  index is missing, as with the other decoders (ADR-0394).
