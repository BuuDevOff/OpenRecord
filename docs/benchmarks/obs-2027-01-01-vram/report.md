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

## Changes made, not yet measured in the application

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
- What else may move: previews and recording take turns on one context.
  Every device of the `gpu` crate has Direct3D's multithread protection on,
  and NVENC enters it as our code does. Measured without a window
  (`a_preview_drawing_on_the_shared_device_loses_no_recorded_frame`, debug
  build): a thread drew 557 two-layer 1920x1080 scenes on the shared device
  in the 5 s of a scene recording at 30 frames a second; the file holds 149
  frames for 4.97 s, none lost, and one device was alive. The pace in the
  application at 60 frames a second (time lost, repeated pictures) is still
  to compare.

### 3. A display shown and recorded is captured once

- Problem: the recorder opened a second capture session of a display the
  preview already captured: four more buffers of the display's size.
- Root cause: two devices, so two sessions (ADR-0355); fixed by change 2.
- Files: `apps/desktop/src/recording/display/windows.rs`, `display.rs`,
  `recording.rs`, `apps/desktop/src/main.rs`,
  `crates/application/src/ports/capture.rs`.
- Measured without a window, on the card
  (`a_display_shown_and_recorded_keeps_the_buffers_of_one_capture`, primary
  display 3440x1440 refreshed faster than the readers read, each reader
  keeping three frames and asking what an input asks: 60 a second, cursor,
  queue of two), two runs: (buffers, copies) = (4, 2) with the preview alone;
  (4, 3) and (4, 2) with the recorder reading through the shared port at
  half the pace; (8, 5) and (8, 4) with a port of its own beside, as before.
  The second reader cost at most one copy; a second session cost four
  buffers and two copies.
- Gain expected at 1920x1080: 31.6 MiB while recording (4 x 7.9), more
  where the second session also copied. Both go through the same
  `open_capture` of a scene's input, with the source's cursor setting; the
  session is shared when the canvas recorded runs at the previews' 60 frames
  a second. At another rate, for a cropped display and for a window, each
  keeps its own session as before.

### 4. The window keeps two buffers, and 16 bits of depth

- Problem: the window took 16 bytes a pixel (three buffers and a 32-bit
  depth buffer).
- Test: `every_quad_of_a_frame_keeps_a_depth_of_its_own_in_16_bits`
  (`crates/ui/tests/window_depth.rs`), with GPUI's own depth functions.
- Files: `vendor/gpui_renderer_d3d11/src/directx_renderer.rs`,
  `vendor/README.md` (two commits).
- Gain expected at 1080x900: 3.7 MiB (one buffer) and 1.9 MiB (depth), at
  rest and while recording. Not yet measured; that the interface draws the
  same pixels is argued (depth steps of at least 4/65535 up to 16 383 quads,
  32 bits beyond) and still to be shown by comparing two captures of the
  window.

## The inventory so far

Measured without a window, on the card (GeForce RTX 3090 Ti), dedicated and
shared memory as Windows counts them for the test process:

| What ran | Dedicated | Shared | Listed by the inventory | Rest |
|---|---|---|---|---|
| One NVENC H.264 recording of a colour, 1920x1080 at 60 (`what_one_more_recording_costs_on_the_graphics_card`) | 66.4 MiB | 12.2 MiB | 5.9 MiB: two NV12 pictures | device 8.4; NVENC's session and the driver 52.1 |
| The same, stopped, device kept | 15.4 MiB | - | 0 | device 8.4; 7.0 the driver keeps |
| A scene recorded: display 3440x1440 and a colour, 1080p30 (`records_the_active_scene_on_the_program`) | 220.4 MiB | 12.5 MiB | 132.1 MiB: canvas 31.6, four capture buffers and one copy of 18.9 each, two NV12 of 3.0 | device 8.4; 79.9 not listed |

Files: `inventory-windowless-one-nvenc-recording.tsv`,
`inventory-windowless-scene-recording.tsv`. Of the 79.9 MiB of the scene
recording, 52.1 are the encoder's as in the first row; the other 27.8 are
not attributed (the capture's own objects and what the driver adds to large
textures are candidates, not shown).

The copy texture of the scene recording was as old as the buffers in every
table of the run: each refused loan starts the count of ADR-0439 again, so
where the display is refreshed faster than it is read the copies are never
given back. Whether that happens on the bench display (60 Hz read at 60) is
to be read in the inventory of the real runs; if it does, it is 7.9 MiB at
rest and while recording, and the next thing to work on.

Expected for the bench scene (window 1080x900, one 1920x1080 display), from
sizes; to be replaced by the inventory of the real runs:

| Item | Rest | Recording | Can it go |
|---|---|---|---|
| Device of the window (GPUI) | 8.4 | 8.4 | Only by drawing the interface on our device: refused in ADR-0475 |
| Device of previews and recorder | 8.4 | 8.4 | No: the least for a capture on the card |
| Device of the recorder | 0 | 8.4 -> 0 | Gone (change 2) |
| Window, buffers | 11.1 -> 7.4 | same | Two is the least of the flip model |
| Window, depth | 3.7 -> 1.9 | same | Kept: GPUI's opaque pass needs it |
| GPUI atlases and preview pictures | about 6.6 | same | The surface preview of the "perf" job removes the pictures and adds a swap chain |
| Capture buffers of the preview | 31.6 | 31.6 | Open: an input holds three frames (ADR-0359); a preview that held one would need two buffers |
| Copies of frames not lent | 0 to 7.9 | 0 to 7.9 | Open, see above |
| Capture buffers of the recorder | 0 | 31.6 -> 0 | Gone at the same rate and cursor (change 3) |
| Preview targets | about 1 | same | Already small (613x344, 192x344) |
| NV12 pictures to encode | 0 | 5.9 | Pool bounded at 16, two alive |
| NVENC session and driver | 0 | 52.1 | Not ours; changing it means changing what is encoded |
| Not attributed | about 5 | up to 28 | Unknown |

Before: 76.2 MiB at rest and 191.0 recording. Taking off what the changes
remove (5.5 MiB at rest; 5.5 + 8.4 + 31.6 = 45.5 MiB recording) gives about
71 MiB at rest and about 145 MiB recording. These are subtractions, not
measurements.

**Rest below OBS (37.6 MiB) is not reached.** Two devices (16.9) and the
four buffers of a 1920x1080 capture (31.6) are 48.5 MiB before the window.
Getting under would take both open items above and the interface on the
capture's device; none of the three was done.

## The preview shown from the card (ADR-0474, branch `w-perf`)

Not in this branch. As read in its code, it adds for each preview a swap
chain of two BGRA buffers at the size shown and one spare texture of rows,
and removes GPUI's picture texture and the staging textures; its first
reading at rest was 86.1 MiB against 76.2, not gated. To look at once both
branches are together, with the inventory (swap-chain buffers are made by
DXGI and are not listed: they are to be added to it):

- the Mobile canvas's swap chain only while its preview is shown;
- one swap chain for both previews, drawn side by side, if the two visuals
  can be one;
- two buffers is already the least; their size must follow the size shown,
  never the canvas's.

## How the measurements are to be run

When no other Open Record or OBS Studio is open, from
`C:/Users/mafia/AppData/Local/Temp/claude/s/493455879677/scratchpad/vram`:
`python inv.py NAME i-NAME 10 12` for NAME in base, inv, dev1, cap2, gp1,
gp2, fin (one run each, with the inventory at rest, recording and after),
then `bash cmp.sh c-fin fin 3:base 10 video solo` for the ten passes against
the build before and OBS Studio, `verify` for the repeated pictures, and
`python table.py` on its `results.jsonl`.

## Tried or considered, and dropped

- Three capture buffers with two lent: measured before this work at 83.5
  and 85.1 MiB against 76.2; not retried. The likely cause, copies of
  7.9 MiB in place of the buffer saved, fits the copies counted in the
  windowless runs above.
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
