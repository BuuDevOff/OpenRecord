# ADR-0195: Fades and wipes in the program preview

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7a (the program preview reading the tracks) and
  5.7b (transitions); ADR-0028 (the program preview), ADR-0030 (its
  Direct3D 11 renderer), ADR-0078 (studio mode), ADR-0079 (scene
  transitions in the compositor), ADR-0141 (stingers), ADR-0163 (what the
  program preview draws).
- **Code:** `crates/application/src/ports/compositor.rs`
  (`PreviewTransition`, `PreviewTransitionRenderer`),
  `crates/application/src/services/program_preview.rs`
  (`with_transitions`, `Inner::prepare`, `Inner::mix`),
  `program_preview/program.rs` (`Shot::mix`),
  `crates/compositor/src/preview.rs` (`CpuPreviewRenderer`,
  `preview_mix`), `crates/compositor/src/d3d11_preview.rs`
  (`D3d11PreviewRenderer::submit_transition`),
  `crates/gpu/src/d3d11/preview.rs` (`PreviewEngine::submit_transition`);
  tests in `program_preview/tests/program.rs`, the unit tests of
  `crates/compositor/src/preview.rs`,
  `crates/compositor/tests/preview_transitions.rs` and
  `crates/compositor/tests/d3d11_preview_transitions.rs`.
- **Supersedes / superseded by:** none. Amends ADR-0163, decision 5,
  which showed a fade or a wipe as a cut in the preview.

## Context

A preview that follows a canvas's Program (ADR-0163) shows a fade or a
wipe as a cut: the frozen `PreviewRenderer::render` takes one scene, and a
fade or a wipe mixes two whole canvases (ADR-0079). The outputs draw the
transition, so the preview showed something the recording did not.

Constraints:

- `PreviewRenderer` is frozen, and a defaulted method beside it would be
  dropped silently by the timed, throttled and recovering wrappers
  between the service and the renderer (ADR-0163).
- `openrecord-application` does not depend on the compositor crate, where
  the transition's progress (`Transition::progress`, exact integer media
  time) and its per-pixel weights (`MixParams`) live.
- The app builds the preview with `PreviewPorts` and `PreviewConfig`
  struct literals in `main.rs`, which this change may not touch.

## Decision

1. **A port of its own.** `PreviewTransitionRenderer::render_transition`
   draws one `PreviewTransition` into opaque BGRA rows: the outgoing and
   incoming scenes, whose layers name one source slice, the studio
   `Transition`, the media times of its first frame and of this frame,
   and the width and height of the canvas as drawn from the preview's
   top-left corner. The adapter derives the kind (as `From<studio
   Transition>` does for the outputs), the progress (`Transition::
   progress`) and the weights (`MixParams` over that canvas), so the
   preview never computes them again and a wipe crosses the canvas, not
   a taller or wider preview well. A stinger, or a time base of zero, is
   refused.
2. **Set up by a builder.** `with_transitions(renderer)` takes the
   preview by value and stops it first, like `with_filters`; nothing is
   added to `PreviewPorts` or `PreviewConfig`.
3. **The service.** While its `ProgramTrack` reports a fade or a wipe and
   it has a transition renderer, the preview:
   - lays out both scenes in one step, reconciling the captures and
     wanting the mask images of both at once, so neither scene closes
     what the other draws;
   - filters the outgoing scene, then the incoming one against the
     sources that filtering returned (the originals keep their indices,
     so both scenes name one slice);
   - draws with the transition renderer on every tick until the
     transition ends, then draws the incoming scene once more with the
     frozen renderer.
   `DrawnFrame::scene` is the incoming scene throughout, as for a cut, so
   the stage places items on the scene the Program is going to. Without
   a transition renderer, or when it fails (the status then reads "The
   transition could not be drawn."), the incoming scene is drawn alone,
   as before. Stingers keep their overlay path (ADR-0163).
4. **The CPU adapter.** `CpuPreviewRenderer` draws each scene as `render`
   does and mixes the two 8-bit canvases, `round(a · (1 − w) + b · w)`
   per channel, with `w` from `MixParams::weight` at the pixel centre.
5. **The Direct3D 11 adapter.** `D3d11PreviewRenderer` claims the uploads
   of both scenes' visible layers in one call (a second would hand a
   texture the first scene draws to another frame), and
   `PreviewEngine::submit_transition` draws each scene into a float
   canvas of the preview's size, mixes them into the preview canvas with
   the compositor's `mix.hlsl` and the same `TransitionMix` numbers, then
   makes the BGRA rows and queues the read back as `submit` does. The two
   extra canvases are made on the first transition and dropped with the
   other targets on a resize.
6. **Ends.** A frame whose weight is 0 or 1 everywhere (a fade's ends)
   draws one scene alone, byte for byte as `render`.

## Options considered

- **A defaulted method on `PreviewRenderer`.** Rejected for the reason
  ADR-0163 gives: the wrappers would drop it.
- **Mixing two rendered BGRA frames in the application.** It would work
  with any renderer, but the application would compute the progress and
  weights again, and on Direct3D 11 it would read back two frames instead
  of one.
- **Passing the progress instead of the times.** The preview would have
  to compute it; the adapter already has the exact integer method the
  outputs use.

## Consequences

- The program preview can show a studio fade or wipe as the outputs draw
  it, once the app calls `with_program` and `with_transitions`. It calls
  neither today: `main.rs` builds the preview with `with_text` only.
- A transition frame bypasses the wrappers around the frozen renderer:
  it is not throttled, not timed, and not recovered after a device loss.
  A failed transition frame falls back to the incoming scene through the
  wrapped renderer, so a lost device shows a cut, not a blank preview.
- Each transition frame draws two scenes: on the CPU twice the work and
  one more pass over the rows; on the GPU two more float canvases of the
  preview's size (16 bytes a pixel) and one more pass. Not measured.
- The CPU preview rounds each scene to 8 bits before mixing; the GPU
  mixes the float canvases and rounds once, so they may differ by one.
- A wipe's weights run on past the canvas into a preview of another
  aspect, but both scenes show the preview's one background there, so
  the strip outside the canvas never changes during the transition.

## Verification

- `cargo test -p openrecord-application --lib program_preview`: with a
  fake transition renderer, a studio fade reaches it with both scenes
  (one layer and three), the fade, its start and the frame's media time,
  one source slice of four, the canvas 192 × 108 on a 192 × 150 preview,
  and draws on every tick while the frozen renderer draws nothing; once
  it ends, the incoming scene is drawn once through the frozen renderer.
  A wipe reaches it; a stinger never does; a failing renderer gives a
  cut and the problem, which goes once the transition ends. A display
  shown only by the outgoing scene stays open while it is mixed and
  closes once the fade ends. The earlier test of a fade without a
  transition renderer still shows a cut.
- `cargo test -p openrecord-compositor --lib preview::`: the CPU fade at
  0, 0.25, 0.5 and 1 (the ends equal to `render` byte for byte), the
  studio wipe at 0.5 on a 100-pixel canvas (incoming on the right,
  outgoing on the left, the soft band at its computed weight), a wipe
  crossing a canvas half the preview's width, a stinger and a zero time
  base refused.
- `cargo test -p openrecord-compositor --test preview_transitions`: the
  real service with `CpuPreviewRenderer` as both renderers draws a red to
  blue fade as `[120, 20, 120]` midway and `[70, 20, 170]` at 0.75, then
  blue (each within 1); and the same with `CpuSceneFilterer`, when each
  scene has a layer over its colour that a chroma key takes out, so
  both scenes are filtered into one source list.
- `cargo test -p openrecord-compositor --test d3d11_preview_transitions`
  (WARP only; tolerance stated before measuring: |Δ| ≤ 1 on every
  R', G', B' sample, the `d3d11_preview_parity` tolerance against the CPU
  preview for layers drawn 1:1 or enlarged; alpha 255): fades and wipes
  at 0, 200, 500, 800 and 1000 ms on 192 × 108, 108 × 192, and a
  192 × 108 canvas on 192 × 150 and 240 × 108 previews, with
  half-transparent layers. Measured 2026-12-22: 40 frames, max |Δ| 1
  (fades at 500 and 800 ms, wipes at 800 ms), 0 elsewhere; the ends
  equal to one scene drawn alone byte for byte; the middle frames
  differ from both; four uploads for two frames of the same sources.
- Not verified: a hardware GPU, the cost of a transition frame, anything
  on screen, and the app wiring (see Consequences).
