# ADR-0330: A graphics card's encoder reads the composed textures, and gives way with words

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1e.2b, 7.1c.2 and 7.2b; ADR-0324 (the Media
  Foundation encoders in the app), ADR-0237 (the backends), ADR-0062
  (selection order and adapters), ADR-0017 (GPU textures), ADR-0002
  (crate layering), ADR-0178 (stream profiles checked against the
  encoders), ADR-0292 (Settings follows the wiring).
- **Code:** `crates/encoding/src/media_foundation/textures.rs`,
  `enumerate.rs` and `backend.rs`; `crates/gpu/src/d3d11/device.rs`
  (`AdapterPreference::Video`);
  `crates/application/src/services/encoder_settings/encoder_choice.rs`;
  `apps/desktop/src/recording/windows/encoder_textures.rs`,
  `encoder_fallback.rs` and `media_foundation.rs`;
  `crates/ui/src/views/settings/encoder_why.rs`.
- **Supersedes / superseded by:** none. It changes section 3 of ADR-0324
  for graphics cards: no read-back, and the card that has the encoder.

## Context

ADR-0324 gave the app the Media Foundation H.264 encoders on a computer
without NVENC. Four things were left:

- each frame was read back to the CPU, then copied into a sample the
  driver uploads again, on a card that already held the texture;
- the program was composed on the default adapter whatever the card with
  the encoder was, and two adapters of one vendor were not told apart;
- an encoder that failed its trial was replaced in the log only, and one
  that passed it and refused a later start (a larger canvas, saved settings
  its driver does not take, too many sessions) made that start fail;
- stream profiles were checked against every codec every registered encoder
  writes, opened by a launcher or not.

## Decision

### 1. The card with the encoder composes the program

The hardware adapters are taken in DXGI's order, the default one first.
The first whose driver registers an H.264 encoder is used:
`MFTEnum2` with `MFT_ENUM_ADAPTER_LUID` lists one adapter's encoders and
activates none. The program is composed on a Direct3D 11 device of that
adapter, made with `D3D11_CREATE_DEVICE_VIDEO_SUPPORT`. Without such a card,
Microsoft's software encoder runs as ADR-0324 decided, on the default
adapter with one read-back per frame.

### 2. Its textures go to the encoder as they are

A session opened with a `TextureDevice` takes that device's NV12 textures.
When the transform says it is Direct3D 11 aware (`MF_SA_D3D11_AWARE`), it
gets the device through an `IMFDXGIDeviceManager` before its media types.
Each texture is wrapped with `MFCreateDXGISurfaceBuffer`. A transform that
is not aware gets the same samples, and Media Foundation copies the
texture when it locks the buffer.

An asynchronous transform reads a texture after `ProcessInput` returned.
Each sample therefore carries an object that keeps the frame, released with
the sample's last reference, so the compositor's pool never draws on a
texture the encoder still reads.

`openrecord-encoding` does not depend on `openrecord-gpu`: the device and
the textures reach it as COM references through the `TextureFrames` trait,
which the composition root implements.

### 3. An encoder that does not open gives way once, with words

The program opens a Media Foundation encoder before it starts anything
else. One that does not open is replaced by the next in the order (the
card's, Microsoft's, the software AV1 encoder) for this start and every
later one; when that one does not open either, the start fails as before.
The trial of the first start replaces an encoder the same way. A new
device, after a GPU reset or a driver update, gives the card's encoder a
trial again.

The path keeps why each encoder before it is not used (`PassedOver`).
Settings > Output lists the encoder in use and those reasons, in English
and French; Record says which encoder did not open while it runs on
another, after a black picture or missing sound, which matter more, and on
a pipeline of its own too. NVENC is not part of this: its failures are
reported as they were.

A start tries the encoder before it plans on it: the codecs a stream may
ask for and the place of a recording are those of the encoder that opened.
A running pipeline keeps its own: the clips and the emergency slate of its
stream (ADR-0300, ADR-0301) are encoded by the encoder it opened, on its
device, whatever later starts use.

### 4. Only what a launcher opens is listed

Stream profiles are checked against the H.264 encoder the launchers open,
NVENC or the Media Foundation ones, and the software AV1 encoder. Each is
listed for the codecs a launcher asks of it: H.264, the HEVC a stream may
have from a graphics card (ADR-0321), AV1. VP8, VP9 and Windows' software
HEVC encoder, which no launcher opens, are not. On a computer with NVENC
the Media Foundation encoders are not looked for.

A stream with an encode of its own (ADR-0321) in HEVC does not fall back:
its encoder's failure says nothing of the program's H.264 one.

## Options considered

- **A read-back for every encoder.** Simpler, but two copies of 1080p60
  or more through the CPU on the computers with the least to spare.
- **A copy into textures of the encoder's own.** It would free the pool
  sooner, but the encoder's textures need the same care.
- **`IMFTrackedSample`.** The documented way to learn that a sample is
  free. Its callback goes through Media Foundation's work queue; a
  reference held by the sample needs no queue.
- **`openrecord-gpu` as a dependency of the encoder crate**, as NVENC has.
  A trait of two methods does without it.

## Consequences

- Positive: on an AMD or Intel card no frame leaves the GPU, as with
  NVENC, and a driver that refuses costs a sentence, not a recording.
- Negative: an encoder left out stays out until the application restarts
  or the device changes, even if the setting it refused is changed.
- The first Settings > Destinations check on a computer without NVENC
  lists the encoders of the adapters, on the background thread that
  already probed NVENC. No device and no encoder is opened for it.

## Evidence

- Desktop, on WARP with Microsoft's software encoder:
  `textures_are_encoded_as_their_copies_and_given_back` (60 frames give
  byte for byte the stream of their CPU copies, and every texture returns
  to its pool), `a_session_reading_textures_passes_the_trial`,
  `frames_of_another_device_or_on_the_cpu_are_refused`,
  `record_and_go_live_go_on_when_the_cards_encoder_does_not_open` (through
  the app's launchers, at the trial and at a later start),
  `the_card_with_an_encoder_is_the_one_composed_on`,
  `only_what_the_launchers_open_is_listed`.
- Encoding: `an_adapter_without_an_encoder_offers_microsofts_only`.
- UI: `the_output_page_tells_the_reasons`.
- Desktop, on WARP with Microsoft's software encoder:
  `a_streams_clips_come_from_the_encoder_it_opened`,
  `a_start_plans_on_the_encoder_that_opens`; over fakes,
  `an_encoder_that_gave_way_is_told_after_missing_sound`.
- Encoding, on the asynchronous transform made in the test:
  `a_changed_output_type_is_taken_and_the_output_read_once_announced_again`.

## Not verified

- Any hardware encoder. No AMD, Intel or NVIDIA transform was opened, so
  the device hand-over (`MFT_MESSAGE_SET_D3D_MANAGER`) and reading a
  texture on the card are untested: Microsoft's encoder is not Direct3D 11
  aware. On a computer with an AMD or Intel card:
  `cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_the_program`.
  Beside an NVIDIA card, `OPENRECORD_TEST_CARD=amd` (or `intel`) names the
  card to try.
- A computer with two graphics cards of one vendor.
- HEVC on a graphics card through Media Foundation, which a stream may ask
  for.
