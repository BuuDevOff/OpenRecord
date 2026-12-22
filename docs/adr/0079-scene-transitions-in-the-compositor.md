# ADR-0079: Scene transitions in the compositor

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7a (studio mode), 5.7b (transitions); ADR-0017
  (the layer compositor and its CPU reference), ADR-0061 (canvases, scene
  compositor and output fan-out).
- **Code:** `crates/compositor/src/transition.rs` (`Transition`,
  `TransitionKind`, `WipeDirection`, `MixParams`),
  `crates/compositor/src/cpu_scene.rs`
  (`CpuSceneCompositor::compose_transition`),
  `crates/compositor/tests/cpu_transitions.rs`.
- **Supersedes / superseded by:** none.

## Context

Studio mode (5.7a) sends the Preview scene to the Program with a
transition, and a scene switch outside studio mode can use one too. The
transition must be part of the composed canvas, so the recording, the
streams and the virtual camera all show it, and it must land on the same
frames whatever the machine's load.

## Decision

1. **Where it runs.** A transition is a compositor operation on one
   canvas: both scenes are drawn, then mixed per pixel. Each canvas (PC
   16:9, Mobile 9:16) mixes its own two scenes.
2. **The mix.** With `a` the outgoing canvas, `b` the incoming one and
   `w` the incoming weight at a pixel, `out = a · (1 − w) + b · w` on the
   premultiplied `f32` canvases, before the quantization to 8 bits. A
   weight of exactly 0 or 1 therefore gives the frame of one scene,
   bit for bit, and nothing is rounded twice.
3. **The kinds.**
   - Cut: `w = 1` from the first frame; its duration is ignored.
   - Fade (cross-dissolve): `w = progress`, linear, everywhere.
   - Wipe toward left, right, up or down (the direction the edge
     travels). With `s` the pixel center's distance from the side where
     the incoming scene appears and `L` the canvas extent along the wipe,
     the soft band is `softness · L` pixels (`softness` 0 to 1, a
     fraction so that 16:9 and 9:16 canvases look alike), the front is at
     `progress · (L + band)`, and `w = clamp((front − s) / band, 0, 1)`;
     a hard edge (`band = 0`) is `w = 1` where `s < front`, else 0. The
     front's range makes progress 0 all outgoing and progress 1 all
     incoming, soft edge included.
   - Stinger: out of scope here (5.7b's second part).
4. **Progress from media time.** `Transition::progress(start, now)`
   takes the presentation timestamps of the transition's first frame and
   of the current frame and divides the media time between them by the
   duration, as one exact integer ratio (any two time bases), clamped to
   0 to 1. The wall clock is never read, so a 500 ms fade at 60 fps is at
   0.5 on its 15th frame in every recording.
5. **GPU parity.** `MixParams` holds the per-frame numbers (`front`, the
   inverse band, the axis and the extent) computed once in `f32` on the
   CPU; a Direct3D 11 pass is to receive exactly these values, as the
   layer shader receives `LayerGeometry`, and multiply by the inverse band
   rather than divide. The CPU compositor is the reference that pass will
   be tested against.

## Options considered

- **Mix the two quantized 8-bit frames.** It would let a transition start
  from a frozen frame, but rounds twice and needs two NV12 or BGRA
  intermediate frames; mixing the float canvases matches how the scene
  pipeline already quantizes once at the end.
- **Progress from the wall clock.** Simpler for the UI, but a frame
  rendered late would show a later step, and a recording would not show
  the transition frame by frame. Rejected.
- **Softness in pixels.** The same value would look twice as soft on a
  canvas half as wide; a fraction of the extent does not.
- **An eased fade.** Linear is what the tests and the GPU pass can pin
  exactly; an easing curve can be a later option on top of `progress`.

## Consequences

- Every frame of a transition draws two scenes: on the CPU reference
  twice the work, on the GPU a second float canvas the size of the
  program canvas (16 bytes per pixel: 31.6 MiB at 1080p) and one more
  pass. The frame time of that pass is to be measured with the GPU half.
- Frames whose weight is 0 or 1 everywhere (a cut, a fade's ends) draw
  one scene only.

## Verification

- `cargo test -p openrecord-compositor` runs the unit tests of
  `transition.rs` (progress per frame and across time bases, wipe
  weights, hard and soft) and `tests/cpu_transitions.rs`: pixel values at
  progress 0, midway and 1 for the cut, the fade, a hard wipe in each of
  the four directions and a soft wipe; the ends of every kind equal to
  `compose` of each scene, byte for byte; a fade driven by 60 fps
  timestamps.
- The Direct3D 11 pass (2026-12-21): `ComposeEngine::compose_transition`
  in `crates/gpu` draws both scenes into float canvases and mixes them
  with `mix.hlsl` into a third before the NV12 conversion, from the
  numbers of `MixParams` passed as `TransitionMix`;
  `D3d11Compositor::compose_transition` has the reference's signature
  and draws one scene alone at a uniform weight of 0 or 1.
  `tests/d3d11_transitions.rs` (tolerance stated before measuring: max
  |Δ| ≤ 1, mean ≤ 0.25, the scene tolerance with no rotated layer): 22
  transitions (cut, fades, wipes in the four directions, hard and soft)
  on 64×36 and 36×64 canvases; bit-exact on WARP, max |Δ| 1 and mean
  0.0033 and 0.0006 on an RTX 3090 Ti; the ends of a fade and a wipe
  equal to `compose` of each scene byte for byte on both devices.
- Frame time, release. `tests/d3d11_measure.rs` on the RTX 3090 Ti: a
  single 4-layer scene took 0.20 ms of GPU time at 1920×1080 and a fade
  or soft wipe from it to a 2-layer scene about 2.0 ms (p50). The GPU
  read 100 % use in `nvidia-smi` with none of this work running, so
  these figures shared the GPU with something else. Probes run the same
  day and not kept in the committed test: between two 2-layer scenes
  0.46 ms (p50) on the RTX; on WARP at 640×360 a fade took 12.8 ms
  against 6.4 ms per scene, so the mix itself costs little there. The
  gap on the RTX is not explained: to measure again on an idle GPU.

## Remaining

- The transition's frame time on an idle GPU.
- Wiring into studio mode and scene switches (application layer), and
  the stinger.
