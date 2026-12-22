# ADR-0141: Stinger transitions

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7b (transitions for studio mode and scene
  switches on both canvases). Builds on
  [ADR-0079](0079-scene-transitions-in-the-compositor.md) (cut, fade and
  wipe in the compositor, progress from media time) and
  [ADR-0078](0078-studio-mode-on-both-canvases.md) (studio mode, the
  program track of each canvas). Code in
  `crates/compositor/src/stinger.rs` (`Stinger`, `StingerStep`,
  `CpuSceneCompositor::compose_stinger`,
  `D3d11Compositor::compose_stinger`),
  `crates/compositor/src/transition.rs` (`TransitionKind::Stinger`),
  `crates/domain/src/studio.rs` (`TransitionKind::Stinger`,
  `Transition::stinger`, a transition per canvas),
  `crates/domain/src/studio/stinger.rs` (`StingerSettings`,
  `CanvasStingers`), `crates/application/src/services/studio.rs`
  (`StudioService::set_canvas_transition`) and
  `crates/capture/src/image_sequence.rs` (`ImageSequenceLoader`).
- **Supersedes / superseded by:** none.

## Context

ADR-0079 left the stinger out: a sequence of frames with alpha played
over a scene switch, which hides the moment the scene changes. OBS
plays a video file for it and cuts at a point the user sets. Open
Record must draw it in the compositor, as the other transitions, so the
recording, the streams and the virtual camera show it on the same
frames, on the PC 16:9 and the Mobile 9:16 canvas. No new crate may be
added, and the stinger must work on the CPU reference and on Direct3D
11 with a parity test.

## Decision

1. **What a stinger is.** A folder of images with alpha, one frame per
   file, in the natural order of the file names (`frame_2` before
   `frame_10`); a frame rate, its own, 1 to 240 frames per second; and a
   cut point, in milliseconds from its start, within its length. The
   frames are decoded by the image decoder image sources already use
   (ADR-0028: PNG, JPEG, BMP, GIF, WebP through the `image` crate), into
   straight-alpha RGBA8 frames. A video file is not read: no decoder in
   the workspace reads one yet.
2. **Loaded once, kept in memory.** `ImageSequenceLoader` decodes every
   frame when the stinger is chosen, so nothing reads the disk while a
   transition is on air and a damaged frame is refused then, not on
   air. At most 1,200 frames and 1 GiB of decoded frames (about 128
   frames of 1920 x 1080), checked from the file count and the first
   frame's size before the others are decoded. Refusals are sentences
   for the user that name no file: a missing or unreadable folder, a
   file in place of a folder, no image in it, too many frames or bytes,
   a frame that cannot be decoded (by its number), frames of different
   sizes.
3. **How it is drawn.** Each canvas frame during a stinger is one scene,
   the outgoing one before the cut point and the incoming one from it
   on, with the stinger frame of that moment as one more layer over the
   whole canvas, stretched to it if its size differs. Nothing is mixed:
   `MixParams` refuses a stinger. Because the stinger frame is a layer,
   the CPU reference and the Direct3D 11 compositor draw it with the
   layer passes ADR-0017 already tests against each other (straight
   alpha premultiplied, blended before the quantization to 8 bits), and
   no shader is added. A scene whose layers went through
   `filter_scene` (ADR-0127) takes the overlay after it, so the source
   indices stay right (`Stinger::overlay`).
4. **Timing from media time, exactly.** The canvas frame stamped `now`
   of a stinger started on the frame stamped `start` shows stinger
   frame `floor((now - start) * rate)` and the incoming scene once
   `now - start` reaches the cut point, both in 128-bit integers over
   the two time bases, as `Transition::progress` computes. A 30 fps
   stinger on a 60 fps canvas shows each frame twice; a 60 fps one on
   a 30 fps canvas every other frame. Past the last frame the incoming
   scene is drawn alone, byte for byte as `compose` draws it.
5. **Driven by the transition engine.** The domain's transition gains
   the `Stinger` kind with a duration (the stinger's length, rounded up
   to the millisecond so the last frame shows its whole time) and a cut
   point. `StingerSettings::transition` gives it from the frame count
   the loader found, comparing the cut point with the end of the last
   frame exactly. The program track of each canvas runs it as any
   transition with a duration and ends it on the frame its duration
   covers; the compositor's `Transition` keeps the cut point.
6. **Per canvas.** Studio mode kept one transition for both canvases.
   Each canvas now has its own (`Studio::set_canvas_transition`,
   `transition_for`), and the stinger settings are kept per canvas
   (`CanvasStingers`), so a 16:9 stinger is not played over the 9:16
   canvas. Setting the transition of both canvases still sets both.
   `Studio` and `Transition` stay `Copy`: the folder lives in the
   settings, not in the transition.

## Options considered

- **A video file decoded on the fly**, as OBS does. It needs a video
  decoder the workspace does not have, and reading while on air; an
  image sequence is what stinger packs also ship, and can be made from
  any video by an export.
- **A third pass on the GPU** mixing the stinger over the transition's
  canvases. It would need new HLSL and a parity test of its own for
  what the layer passes already do.
- **The stinger frame chosen from the `f32` progress.** Off by one at
  exact frame boundaries; the integer test lands the cut on the same
  canvas frame for every time base.
- **Decoding each frame when it is shown.** No memory bound to set, but
  disk reads and decoding on the frame clock, and a damaged frame found
  on air.

## Consequences

- A stinger holds its decoded frames in memory: up to 1 GiB. Long or
  large stingers are refused with the reason.
- On Direct3D 11 the stinger frame, a CPU frame, is uploaded for each
  canvas frame (8 MiB at 1080p). Keeping the frames as textures on the
  device is later work if the measured frame time asks for it.
- The track matte some OBS stingers use (a second sequence masking the
  scenes) is not supported.

## Verification

- `cargo test -p openrecord-compositor --lib stinger`: frame and cut
  steps for a 30 fps stinger on a 60 fps canvas and the reverse, the
  cut point at 60 Hz, 90 kHz and nanosecond time bases, the 24000/1001
  rate, refusals (no frame, mixed sizes, a non-RGBA frame, a zero rate,
  a cut point past the end), the overlay layer.
- `cargo test -p openrecord-compositor --test cpu_stinger`: on 16:9 and
  9:16 canvases, the exact canvas frame of the cut; each stinger frame's
  opaque, half-transparent and transparent bands over the outgoing
  scene before it and over the incoming one after it; 30 fps on 60 fps,
  60 fps on 30 fps, and 30 and 60 fps stingers at the canvas rate;
  past the end, the incoming scene byte for byte; studio mode playing a
  PC canvas stinger through the program track while the Mobile canvas
  fades; scenes with filter chains taking the stinger after
  `filter_scene`, equal to `compose_filtered` under transparent frames.
- `cargo test -p openrecord-capture --test stinger_folder`: PNG frames
  written to a folder, loaded, timed by `StingerSettings` and drawn by
  the CPU reference, from the folder to the canvas.
- `cargo test -p openrecord-compositor --test d3d11_stinger` (WARP
  only; tolerance stated before measuring: max |Δ| ≤ 1, mean ≤ 0.25):
  ten canvas frames each before, on and after the cut and past the end,
  on 64 x 36 and 36 x 64 canvases, with a stinger of the canvas size
  and a stretched one. Measured 2026-12-22: bit-exact on WARP.
- `cargo test -p openrecord-capture --lib image_sequence`: natural
  order, alpha kept, other files ignored, and every refusal above.
- `cargo test -p openrecord-domain --lib studio`: per-canvas
  transitions through pick, Transition and Swap; stinger lengths and
  cut points.

## Remaining

- Wiring: the canvas loops (`program_live.rs`, `program_record.rs`)
  drawing `ProgramFrame::Transition` with a stinger kind through
  `compose_stinger`, with the canvas's loaded `Stinger`; a stinger
  picker and cut point field in the studio controls; saving the
  settings with the profile.
- The stinger's frame time on hardware, with the upload per frame.
