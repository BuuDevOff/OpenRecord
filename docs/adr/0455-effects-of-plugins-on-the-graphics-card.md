# ADR-0455: Effects of plugins on the graphics card

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (the shared device), ADR-0393 (Vulkan and Metal),
  ADR-0451 (video filters over a pipe).
- **Code:** `crates/gpu/src/effect.rs`, `crates/gpu/src/d3d11/effect.rs`,
  `crates/gpu/src/d3d11/source_filter.rs`.
- **Tests:** `crates/gpu/tests/d3d11_effect.rs`.
- **Supersedes / superseded by:** none.

## Context

A plugin's video filter gets each picture over a pipe and sends it back
(ADR-0451): 1920 x 1080 at most, sources in memory only, and about 500 MB a
second each way at 60 pictures a second. A display, a window or a game captured
on the card is not filtered. Blur, masks, glow, perspective and shaders need
those sources, at their full size.

## Decision

1. **The plugin gives a shader, Open Record runs it.** The source is WGSL with
   one function, `fn effect(uv: vec2f) -> vec4f`. The plugin never holds the card,
   a texture or the picture, and no picture crosses a process.
2. **It reaches nothing else.** The host puts its own text before and after it:
   the picture, the picture before the first pass, the size, the time and 16
   vectors of parameters. A binding, an entry point or an `override` of its own
   is refused.
3. **It ends.** Open Record counts the turns of every loop and the calls of every
   function in the shader's tree before it is translated. Past 1,024 for one
   pixel in one pass, loops end and functions give zero.
4. **`naga` reads and checks it**, then writes HLSL of shader model 5 on Windows,
   which `d3dcompiler_47.dll` compiles as it does for our own passes. Linux and
   macOS already build `naga`, under `wgpu`; Windows did not. MIT or Apache-2.0.
5. **No sampler.** `naga` writes samplers for Direct3D 12 only. `picture(uv)`
   reads four texels and mixes them, the same on every system.

## Measured

`cargo test -p openrecord-gpu --test d3d11_effect -- --include-ignored --nocapture`
on an RTX 3090 Ti, Windows 11, 2026-12-31, median of 60 passes, time on the card:

| Pass | 1920 x 1080 | 2560 x 1440 | 3840 x 2160 |
|---|---|---|---|
| copy | 0.03 ms | 0.04 ms | 0.07 ms |
| blur of 17 texels | 0.05 ms | 0.07 ms | 0.14 ms |
| loop without end | 2.35 ms | 3.94 ms | 9.77 ms |

Reading and compiling took 8 to 16 ms, on the processor, once per shader. It is
never done on the thread that draws.

## Consequences

- A slower card takes longer on a loop without end. An effect whose time on the
  card stays over its share has to be turned off, with the reason shown.
- One pass more is one texture more of the source's size: 32 MiB at 3840 x 2160.
  Passes swap two textures of the pool, and an effect that is off holds none.
- The processor's compositor cannot run WGSL. It shows the source without the
  effect and the inspector says so.
- Linux and macOS run the filters of Open Record on the processor today. Their
  effects need a pass in `wgpu` first, and are not offered there until then.
