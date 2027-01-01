# Video memory: what was changed, and what each change gave

Branch `w-vram`. Targets of the mission: dedicated video memory while
recording 1080p60 at most 160 MiB (145 wished), and at rest below OBS Studio
(37.6 MiB). Figures before (ten-run medians of `../obs-2026-12-31`, window
1080x900, one 1920x1080 display): rest 76.2 MiB against 37.6; recording
191.0 against 173.9.

**State of the measurements.** While this was written the owner was using
the computer with an Open Record and an OBS Studio of their own open, so no
window of a measured build was opened: no figure of the application itself
was taken after the changes. What is below is either measured without a
window (said so, with the test that gave it), or computed from sizes and
marked "expected". The ten-run campaign and `README.md` of this folder are
still to be made; `table.py` is ready for them.

## Kept changes

### 1. Every texture and device is listed with who asked for it

- Problem: nothing said which texture was alive, whose it was and since
  when; leaks after a scene change or a stop could not be tested.
- Root cause: textures were made in ten places and never counted.
- Files: `crates/gpu/src/d3d11/inventory.rs` (new), `device.rs`, `pool.rs`,
  `mod.rs`.
- How: a COM object attached to each texture as private data is released by
  Direct3D when the texture is destroyed, which takes it out of the list: the
  list says what the card holds, not what our code believes. The place that
  asked is kept with `#[track_caller]`. `OPENRECORD_GPU_INVENTORY=file`
  writes the table each second.
- Gain: none by itself; cost: one small allocation a texture.
- New `unsafe`: the three methods of `IUnknown` of that object, each with its
  SAFETY comment; tests `a_texture_is_listed_until_direct3d_destroys_it`,
  `mip_levels_slices_and_two_planes_are_counted`.
- Not listed: what GPUI, Windows.Graphics.Capture's own pool before a frame
  is lent, and NVENC allocate inside the driver; they are known by
  difference with what Windows counts.

### 2. One device for the previews and what is recorded

- Problem: three Direct3D devices while recording (window, previews,
  recorder).
- Root cause: ADR-0355 point 5 kept the recorder's device apart; and a card
  asked for as "default" and as "NVIDIA" made two shared devices.
- Files: `crates/gpu/src/d3d11/device.rs`,
  `apps/desktop/src/recording/graphics/direct3d.rs`, `portable.rs`,
  `recording.rs`, `recording/system/prepared.rs`, `camera.rs`.
- Gain expected: 8.4 MiB while recording (an empty device measured alone
  with no window: 8.4, 16.9, 25.3, 33.8 MiB for one to four, whatever the
  flags). Not yet measured in the application.
- What else may move: previews and recording take turns on one context; the
  pace of the recording must be compared (frames, time lost, repeated
  pictures) before this is called kept for good.

### 3. A display shown and recorded is captured once

- Problem: the recorder opened a second capture session of a display the
  preview already captured: four more buffers of the display's size.
- Root cause: two devices, so two sessions (ADR-0355); fixed by change 2.
- Files: `apps/desktop/src/recording/display/windows.rs`, `display.rs`,
  `recording.rs`, `apps/desktop/src/main.rs`,
  `crates/application/src/ports/capture.rs`.
- Measured without a window, on the card
  (`a_display_shown_and_recorded_keeps_the_buffers_of_one_capture`, primary
  display 3440x1440): 3 buffers alive with the preview alone, 3 with the
  preview and the recorder through the shared port, 6 with a port of its
  own as before.
- Gain expected at 1920x1080: 31.6 MiB while recording (4 x 7.9). Shared
  only when the recording and the preview ask for the same rate and cursor;
  a cropped display and a window keep their own session.

### 4. The window keeps two buffers, and 16 bits of depth

- Problem: the window took 16 bytes a pixel (three buffers and a 32-bit
  depth buffer).
- Files: `vendor/gpui_renderer_d3d11/src/directx_renderer.rs`,
  `vendor/README.md` (two commits).
- Gain expected at 1080x900: 3.7 MiB (one buffer) and 1.9 MiB (depth), at
  rest and while recording. Not yet measured; that the interface draws the
  same pixels is argued (depth steps of at least 4/65535 up to 16 383 quads,
  32 bits beyond) and still to be shown by comparing two captures of the
  window.

## The inventory so far

Windowless recording of a scene (display 3440x1440 and a colour, 1080p30,
NVENC; `records_the_active_scene_on_the_program`, debug build):
`inventory-windowless-scene-recording.tsv`. Listed: 132.1 MiB (canvas 31.6,
four capture buffers and one copy of 18.9 each, two NV12 pictures of 3.0).
Windows counted 220.4 MiB dedicated and 12.5 MiB shared for the process: the
device is 8.4, and 79.9 MiB are NVENC's session and the driver, which no
code of ours allocates.

Expected for the bench scene (window 1080x900, one 1920x1080 display), to be
replaced by the inventory of the real runs:

| Item | Rest | Recording | Can it go |
|---|---|---|---|
| Device of the window (GPUI) | 8.4 | 8.4 | Only by drawing the interface on our device: refused in ADR-0475 |
| Device of previews and recorder | 8.4 | 8.4 | No: the least for a capture on the card |
| Device of the recorder | 0 | 8.4 -> 0 | Gone (change 2) |
| Window, buffers | 11.1 -> 7.4 | same | Two is the least of the flip model |
| Window, depth | 3.7 -> 1.9 | same | Kept: GPUI's opaque pass needs it |
| GPUI atlases and preview pictures | about 6.6 | same | The surface preview of the "perf" job removes the pictures |
| Capture buffers of the preview | 31.6 | 31.6 | Four are what ADR-0359 and ADR-0439 hold; three was measured worse |
| Capture buffers of the recorder | 0 | 31.6 -> 0 | Gone when rate and cursor match (change 3) |
| Preview targets | about 1 | same | Already small (613x344, 192x344) |
| NV12 pictures to encode | 0 | 6 to 9 | Pool bounded at 16, two seen alive |
| NVENC session and driver | 0 | 65 to 80 | Not ours; OBS pays it too |

Sum expected: rest about 70 MiB, recording about 145 MiB.

**Rest below OBS (37.6 MiB) is not reached and cannot be with this design:**
two devices (16.9) and the four buffers of a 1920x1080 capture (31.6) are
48.5 MiB before the window. It would take both the interface on the
capture's device and a preview that holds one buffer instead of three.

## Tried or considered, and dropped

- Three capture buffers with two lent: measured before this work at 83.5
  and 85.1 MiB against 76.2; not retried, the cause (copies of 7.9 MiB
  replace the buffer saved) is visible in the windowless inventory, where
  one copy texture lives beside the four buffers.
- `windows-core` as a dependency for the COM object of change 1: refused by
  the architecture check; written by hand instead, no dependency added.
- Trimming the driver's memory to look better: not done (ADR-0441's existing
  trim is unchanged).

## Not verified

- Every figure of the application after the changes (see the first
  paragraph); pace of the recording on the shared device.
- AMD and Intel cards: their encoders go through Media Foundation on a
  device made for video (`AdapterPreference::Video`), so changes 2 and 3 do
  not apply to them; changes 1 and 4 do. Read in
  `apps/desktop/src/recording/system/system_encoder.rs` and
  `crates/encoding/src/media_foundation/textures.rs`, not run.
- HDR displays (16-bit float buffers, twice the size), several displays.
- Linux and macOS: `cargo check` of `openrecord-application`,
  `openrecord-gpu` and `openrecord-compositor` passes for
  `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`; `openrecord-desktop`
  could not be checked from Windows (C build scripts of `wayland-backend`,
  `ring`, `aws-lc-sys`).
