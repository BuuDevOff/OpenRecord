# ADR-0455: Effects of plugins on the graphics card

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (the shared device), ADR-0393 (Vulkan and Metal),
  ADR-0451 (video filters over a pipe).
- **Code:** `crates/gpu/src/effect.rs`, `crates/gpu/src/d3d11/effect.rs`,
  `crates/gpu/src/d3d11/source_filter.rs`, `crates/gpu/src/portable/effect.rs`,
  `crates/compositor/src/{effect_room,d3d11_effects,wgpu_effects,stills}.rs`,
  `crates/application/src/ports/compositor/effect.rs`,
  `crates/domain/src/plugin/effect.rs`, `crates/plugins/src/card_effect.rs`.
- **Tests:** `crates/gpu/tests/d3d11_effect.rs`,
  `crates/compositor/tests/{d3d11_effects,plugin_effects}.rs`.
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
   is refused. So is `discard`: a texture that serves again is not cleared, and the
   pixel would show what another effect left there.
3. **It ends.** Open Record counts the turns of every loop and the calls of every
   function in the shader's tree before it is translated. Past 1,024 for one
   pixel in one pass, loops end and functions give zero.
4. **`naga` reads and checks it**, then writes HLSL of shader model 5 on Windows,
   which `d3dcompiler_47.dll` compiles as it does for our own passes. Linux and
   macOS already build `naga`, under `wgpu`; Windows did not. MIT or Apache-2.0.
5. **No sampler.** `naga` writes samplers for Direct3D 12 only. `picture(uv)`
   reads four texels and mixes them, the same on every system.

6. **Room around the source is read, not drawn.** An effect may ask for up to
   512 transparent pixels on each side (`grow`, a number or a setting).
   `picture`, `original`, `pixel` and `original_pixel` count that margin
   themselves, so there is no larger copy of the source and no pass to make one. The layer's crop and
   rectangle then grow by as much: the source stays where it was, turned, leaning
   or mirrored. On a side the layer crops, the room does not show. A blurred
   background is still that of the source alone. An image mask after such an
   effect covers the picture with its room: put it before.
7. **The user's picture** is a frame given with the sources, like the image of a
   mask, uploaded once and let go two seconds after its last use.
8. **The past of an effect** (`remembers`) is the texture one of its passes gave,
   kept instead of given back: no copy. It has an owner, the effect on one item
   of a scene, and moves on when the number of the frame changes. Asked again for
   the same frame, as by both scenes of a transition, the effect gives the same
   picture and does not run.
9. **Each view has its own past.** The program, the preview and the virtual
   camera filter each on their own, some on different devices, at different
   rates. One past for all would run at the sum of their rates and copy textures
   between devices. So a view opened later starts from nothing, and two views may
   show a different trail. What has to agree goes through the actions.
10. **A past stays when its source changes size**, stretched, and when its pass is
    left out. It goes with the effect, when its shaders are compiled again, two
    seconds after its last drawing, and with the device.
11. **An action** gives the shader whether it is on, the seconds since the last
    press and how many there were. An effect that does not move is drawn at each
    frame for a minute after a press, then only when something else changes.
12. **A pass may be left out** by a choice or a toggle; the next reads what came
    before it. The application answers every question about settings: a compositor
    is given numbers, never a key.
13. **A shader of the user's** (`@key`) is checked and bounded as the others, alone,
    so an error names one file and its line.
14. **The time on the card** is measured for one drawing in fifteen, with timestamp
    queries read later, never waited for. What counts is the fastest of the last
    eight: the clock also runs while a game has the card, so a time is only ever
    too long. An effect is too slow past a quarter of a frame, and the slowest of a
    view when all of them take more than half (`effect_to_stop`). The application
    turns it off and says why.
15. **Vulkan and Metal** run the same WGSL after the count of its turns was put in,
    in one render pass for each pass. A texture an effect gave is drawn by the
    compositor of the same device. The other filters run on the processor there,
    so one placed after an effect has the picture read back.

## Memory

- A pass gives its texture back as soon as the next has read it. Free textures are
  shared by all effects of a view, by size.
- Free textures no recent frame used hold 64 MiB at most. They go, as do the pasts,
  after two seconds or 120 scenes filtered, whichever comes first; a view
  that filters nothing more keeps them until it is told to rest.
  When no layer has a filter, everything goes.
- A CPU picture that stands still under an effect that moves is uploaded once, after
  the same frame was met eight times.
- No texture is made at each frame. Small objects are: a counter for each pass on
  Direct3D, the bindings of each pass on Vulkan and Metal.

## Measured

`cargo test -p openrecord-gpu --test d3d11_effect -- --include-ignored --nocapture`
on an RTX 3090 Ti, Windows 11, 2026-12-31, median of 60 passes, time on the card:

| Pass | 1920 x 1080 | 2560 x 1440 | 3840 x 2160 |
|---|---|---|---|
| copy | 0.03 ms | 0.05 ms | 0.09 ms |
| blur of 17 texels | 0.07 ms | 0.11 ms | 0.23 ms |
| loop without end | 2.54 ms | 4.39 ms | 10.56 ms |

Before decisions 6 to 15 the blur took 0.05, 0.07 and 0.14 ms. The two runs were not
made under the same load, so what the margin costs in each read is not known.

Reading and compiling took 8 to 37 ms, on the processor, once per shader; the
longest while other programs were being built. It is never done on the thread that
draws on Windows.

`cargo test -p openrecord-compositor --test plugin_effects -- --ignored
--nocapture`, same computer and day, a texture as the source, another at each
frame, 300 frames, fastest of the last eight times. The textures are those the
filters hold after the last frame, without the source:

| Effect | 1920 x 1080 | 3840 x 2160 | Textures |
|---|---|---|---|
| copy | 0.02 ms | 0.08 ms | 1: 7 and 31 MiB |
| trail, which remembers | 0.03 ms | 0.13 ms | 2: 15 and 63 MiB |
| glow of 6 passes, room of 64 | 0.11 ms | 0.37 ms | 4: 12 and 45 MiB |
| 12 passes at full size | 0.27 ms | 0.93 ms | 2: 15 and 63 MiB |

Queueing them took 0.09 to 0.21 ms of the processor a frame, in a build without
optimization, on a computer busy with other builds.

Two sources of different sizes under twelve passes of eleven sizes, a margin and a
past hold 28 textures, and make none from the fifth frame to the sixtieth. 125
scenes without an effect later, none is held.

## Consequences

- A slower card takes longer on a loop without end. An effect whose time on the
  card stays over its share has to be turned off, with the reason shown.
- An effect costs one to three textures of the source's size, whatever the number
  of its passes: 32 MiB each at 3840 x 2160. One that is off holds none.
- The processor's compositor cannot run WGSL. It shows the source without the
  effect and the inspector says so.
- On Vulkan and Metal the driver compiles a shader when it is first drawn, on the
  thread that draws: that frame is late.
- The same tests pass on Vulkan with a software adapter (llvmpipe, Mesa 22.3.6, in
  a container). No graphics card was tried on Linux, and nothing was run on macOS.
- The calls of the functions a shader is offered count as turns too: `picture(uv)`
  takes 6 of the 1,024, `pixel(at)` 2, `param(i)` 1.
