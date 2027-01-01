# ADR-0475: One device and one capture for what is shown and recorded

- **Status:** Proposed
- **Date:** 2027-01-01
- **Authors:** BuuDevOff
- **Related:** ADR-0355 (previews share one graphics device; this replaces
  its point 5), ADR-0194 (a capture shared by its readers), ADR-0439 (frames
  of a capture are lent), ADR-0441 (what the driver keeps of gone textures),
  ADR-0002 (layers).
- **Code:** `held`, `card_of` and `same_card` in
  `crates/gpu/src/d3d11/device.rs`; `crates/gpu/src/d3d11/inventory.rs`;
  `card_device` in `apps/desktop/src/recording/graphics/direct3d.rs`;
  `share_with_previews` and `OfThePreviews` in
  `apps/desktop/src/recording/display/windows.rs`; `BUFFER_COUNT`,
  `MOST_QUADS_IN_16_BITS` and `use_deeper_depth` in
  `vendor/gpui_renderer_d3d11/src/directx_renderer.rs`.
- **Tests:** `a_card_asked_for_under_two_names_is_shared_once`,
  `a_texture_is_listed_until_direct3d_destroys_it`,
  `mip_levels_slices_and_two_planes_are_counted` in `crates/gpu`;
  `only_what_is_recorded_on_the_previews_device_opens_through_their_port`
  and `a_display_shown_and_recorded_keeps_the_buffers_of_one_capture` (on the
  card, no window, run by hand) in `apps/desktop`; `nothing_of_a_scene_outlives_its_change_nor_an_output_its_stop`
  in `crates/compositor/tests/d3d11_live_textures.rs`.

## Context

Windows counts, for a process, the video memory of every Direct3D device it
made. On a GeForce RTX 3090 Ti an empty Direct3D 11 device is 8.4 MiB,
whatever its flags (one to four devices: 8.4, 16.9, 25.3, 33.8 MiB). Open
Record made three while recording: the window's (GPUI), the previews'
(ADR-0355) and the recorder's, which ADR-0355 kept apart "so a problem in a
preview does not reach what is recorded".

A display shown in a preview and recorded was also captured twice: the
previews read it through the shared port (ADR-0194) on their device, and the
recorder opened a session of its own on its device. A session that lends
its frames keeps four buffers of the display's size (ADR-0439): 31.6 MiB at
1920×1080 for each session.

The window itself kept three buffers and a depth buffer of 32 bits.

## Decision

1. A card is shared once. `D3d11Device::shared` gives the live shared device
   of the same card made the same way, whatever name the card was asked by
   (the default card, its vendor, its identifier). WARP is never shared this
   way.
2. Record, Go Live, the clips and the camera compose on the device the
   previews share when it is on the encoder's card (`card_device`). This
   replaces point 5 of ADR-0355. What that point protected is kept
   otherwise: a driver restart or a removed card loses every device of the card at
   once, shared or not; an error of one caller on a shared device reaches
   the other, which is the cost taken here. Where the encoder is on another card, or
   reads through Media Foundation with a device made for video
   (`AdapterPreference::Video`), the recorder keeps a device of its own.
3. A display recorded on that device is read through the previews' shared
   port: one session, one set of buffers, for the preview and the recording.
   A cropped display and a window keep the session they had.
4. The window keeps two buffers, the least a flip-model swap chain takes,
   and a depth buffer of 16 bits while a frame has at most 16 383 quads; a
   frame with more makes it again in 32 bits. The steps of depth between two
   quads are then at least four of the 65 535 values, so the order drawn is
   the same.
5. Every texture and device the `gpu` crate makes is listed with the place
   that asked for it until Direct3D destroys it (`live_textures`,
   `live_table`); `OPENRECORD_GPU_INVENTORY` names a file where the table is
   written each second. Tests count with it what a scene change, a removed
   source and a stop leave alive.

## Consequences

- Figures, and what was measured of each point alone, are in
  `docs/benchmarks/obs-2027-01-01-vram/README.md`.
- The previews and the recording take turns on one immediate context. The
  pace of the recording (frames of the file, time lost, repeated pictures)
  is part of the measurements; if a later scene shows the previews holding
  the recording back, point 2 is the one to take back, and point 3 goes with
  it.
- Linux and macOS are untouched: `card_device` there makes a device as
  before, and `vendor/gpui_renderer_d3d11` is built on Windows only.
- AMD and Intel encoders go through Media Foundation on a device made for
  video: points 2 and 3 do not apply to them, points 1, 4 and 5 do. Not
  measured: no such card here.

## Alternatives considered

- **One device for the window too.** GPUI makes its device and draws on its
  immediate context from the interface thread with no lock of ours; sharing
  it would put every pass of the recording behind the interface's, or need
  GPUI's renderer rewritten around our lock. Refused: robustness first.
- **Three buffers of a capture, two lent.** Tried before (ADR-0439): one
  buffer less, but two textures of copies more.
- **No depth buffer for the window.** GPUI draws opaque quads front to back
  with the depth test; without it the overdraw comes back.
