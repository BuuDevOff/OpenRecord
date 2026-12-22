# ADR-0260: Fades and wipes on the program canvas

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7b (transitions on Record and Go Live);
  ADR-0061 section 14 (the program canvas), ADR-0078 (studio mode),
  ADR-0079 (scene transitions in the compositor), ADR-0127 (source
  filters), ADR-0141 (stingers), ADR-0194 (the studio Program view),
  ADR-0195 (fades and wipes in the program preview).
- **Code:** `crates/application/src/ports/compositor.rs`
  (`ProgramTransition`, `TransitionComposer`),
  `crates/application/src/services/program_canvas/mix.rs`
  (`TransitionComposerFactory`, `ProgramCanvas::with_transitions`,
  `Runner::compose_shot`, `Other`), `program_canvas/program.rs`
  (`FollowedProgram::shot`, `Mix`), `program_canvas.rs` (`Runner::lay_out`),
  `crates/compositor/src/program_transition.rs` (the adapters on
  `CpuSceneCompositor` and `D3d11Compositor`); tests in
  `program_canvas/mix_tests.rs`, the unit tests of
  `program_transition.rs`, `crates/compositor/tests/
  d3d11_program_transitions.rs` and `crates/compositor/tests/
  program_canvas_transitions.rs`.
- **Supersedes / superseded by:** none. Amends ADR-0141, whose program
  canvas drew a fade or a wipe as a cut.

## Context

Record and Go Live encode the program canvas, which composes the studio
Program through a `ProgramTrack` (ADR-0141, ADR-0194). A fade or a wipe
was drawn there as a cut to the incoming scene: the `SceneComposer` port
draws one scene, and a fade or a wipe mixes two whole canvases
(ADR-0079). The program preview mixes them since ADR-0195, so the user
saw a fade the recording did not have.

Constraints:

- `SceneComposer` is the composer of every canvas, wrapped in places
  (the virtual camera's read back); a defaulted method on it would be
  dropped silently by a wrapper, as ADR-0163 found for the preview.
- `openrecord-application` does not depend on the compositor crate, where
  the transition's progress (`Transition::progress`, exact integer media
  time) and its weights (`MixParams`) live.
- The canvas's ports (`CanvasPorts`) are struct literals in the app and
  many tests; a field there would touch them all.
- A fade must not make a second compositor on the device: one output pool
  of NV12 textures feeds the encoder.

## Decision

1. **A port of its own.** `TransitionComposer: SceneComposer` adds
   `compose_transition(&ProgramTransition, sources, pts)`. A
   `ProgramTransition` holds the outgoing and incoming scenes, whose
   layers name one source slice, the studio `Transition` and the media
   time of its first frame; the frame's own time is `pts`. The adapter
   derives the kind (`From<studio Transition>`, as the outputs and the
   preview do), the progress (`Transition::progress` of `pts` from the
   start) and the weights, so the application never computes them. A
   stinger, or a time base of zero, is refused.
2. **One composer.** Being a supertrait, the transition composer also
   draws single scenes: a canvas given one composes everything with it,
   so a fade uses the same device, uploads and output pool as the
   frames around it.
3. **Set up by a builder.** `ProgramCanvas::with_transitions(factory)`
   takes a `TransitionComposerFactory` (a canvas format to a boxed
   `TransitionComposer`, made when the canvas opens, as the ports'
   composer is) and uses it in place of the ports' composer; nothing is
   added to `CanvasPorts` or `CanvasConfig`.
4. **The canvas.** `FollowedProgram::shot` is told whether the canvas
   mixes. When it does and the track reports a fade or a wipe, the shot
   is the incoming scene with the outgoing one as its other scene and the
   transition and its start; otherwise a cut, as before, and a stinger
   keeps its overlay path. The canvas then:
   - lays out both scenes in one step: the outgoing scene's sources stay
     open, its layers are made from the same source frames, and the mask
     images of both scenes are wanted in one call, so neither forgets
     the other's;
   - filters the outgoing scene, then the incoming one against the
     sources that filtering returned (the originals keep their indices,
     so both scenes name one slice), as ADR-0195 does;
   - draws with `compose_transition` on every frame until the track
     reports the incoming scene alone.
   What the canvas reports as shown (`CanvasShown`) is the incoming
   scene, as for a cut. When the mix fails, the incoming scene is drawn
   alone, a cut, and the failure logged once until a mix succeeds again.
5. **The adapters.** `CpuSceneCompositor` and `D3d11Compositor` implement
   the port over their existing `compose_transition` (ADR-0079): the mix
   is the one already tested against the CPU reference.
6. **The app.** `device_canvas`, which makes the NVENC program canvas of
   Record and Go Live, is to give it a transition composer factory making
   the same `D3d11Compositor` its ports' composer makes. Not done yet:
   see Consequences.

## Options considered

- **A defaulted method on `SceneComposer`.** No change in the app, but a
  wrapper such as the virtual camera's read back would drop it, and the
  canvas could not tell a composer that mixes from one that does not.
- **A second compositor for the mix.** It would make a second output
  pool on the device feeding the same encoder, and upload the sources
  again for every transition frame.
- **Mixing two composed frames in the application.** The application
  would compute the progress and the weights again, and on Direct3D 11
  it would need a pass of its own over two NV12 textures.

## Consequences

- Once `device_canvas` calls `with_transitions`, Record and Go Live with
  NVENC show a studio fade or wipe as the program preview shows it, from
  the first frame of the transition to its last, placed by media time.
  Until then they still draw it as a cut.
- Each transition frame draws two scenes: on the GPU two more float
  canvases of the canvas's size and one more pass (ADR-0079), on the CPU
  twice the work. Not measured on the program canvas.
- The outgoing scene's sources stay open for the length of the
  transition, as a stinger's other scene does.
- Not wired: the virtual camera's canvas (`camera.rs`, whose read back
  wraps a `SceneComposer`), the Mobile canvas's Program, and the rav1e
  path, which records the primary display, not a scene. Each still draws
  a fade or a wipe as a cut.

## Verification

- `cargo test -p openrecord-compositor --lib program_transition`: through
  the port, a studio fade on the CPU reference at 0, 0.25, 0.5 and 1
  equals `compose_transition` at that progress byte for byte, its ends
  equal one scene alone; the studio wipe at 0.5 equals the reference
  wipe toward the studio direction and softness, and neither scene
  alone; a stinger and a zero time base are refused.
- `cargo test -p openrecord-compositor --test d3d11_program_transitions`
  (WARP only; tolerance stated before measuring: max |Δ| ≤ 1 on every
  Y', Cb and Cr sample and mean |Δ| ≤ 0.25, the scene tolerance of
  `d3d11_transitions`): studio fades and wipes of 1 s at six media times
  on 64 × 36 and 36 × 64 NV12 canvases, with a half-transparent layer.
  Measured 2026-12-22: 24 frames, max |Δ| 0 (bit-exact). The ends equal
  one scene drawn alone byte for byte, the middle differs from both; a
  stinger is refused.
- `cargo test -p openrecord-application --lib program_canvas`: with a
  fake transition composer, a studio fade reaches it on every frame with
  both scenes (one layer and three), the fade, its start, the frame's
  time and one list of four sources every layer names, while the canvas
  reports the incoming scene; once it ends, the incoming scene alone. A
  wipe reaches it; a stinger never does and still plays over both
  scenes; a failing mix gives the incoming scene alone and its frames
  are delivered. The earlier tests without a transition composer still
  draw a fade as a cut.
- `cargo test -p openrecord-compositor --test program_canvas_transitions`:
  the real program canvas with `CpuSceneCompositor` as its transition
  composer draws a red to blue fade; the frame stamped at its midpoint is
  the reference mix within 1 on every sample and far from either scene
  alone, and the frame after its end is blue.
- Not verified: the app wiring (decision 6), a hardware GPU, the encoder and a recording or stream
  file, the cost of a transition frame, and anything on screen.
