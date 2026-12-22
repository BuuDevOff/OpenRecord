# ADR-0198: Cheaper CPU source filters, and filtered copies kept between preview frames

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7 (filtering in the previews); ADR-0127 (blend
  modes and source filters in scenes), ADR-0163 (what the program
  preview draws), ADR-0195 (fades and wipes in the program preview).
- **Code:** `crates/compositor/src/filters.rs`,
  `crates/compositor/src/filters/{color,chroma_key,mask,layer,cache}.rs`,
  `crates/compositor/src/preview_effects.rs` (`CpuSceneFilterer`);
  benchmark `crates/compositor/tests/bench_filters.rs`, figures in
  [`../benchmarks/filters.md`](../benchmarks/filters.md).
- **Supersedes / superseded by:** none. Answers the cost ADR-0163 left
  unmeasured.

## Context

The program preview passes every frame's scene through
`SceneFilterer::filter_scene` (ADR-0163), and `CpuSceneFilterer` filtered
each filtered layer's source whole, at its own size, on every call. The
benchmark measured the cost before any change (AMD Ryzen 7 7800X3D, one
thread, a loaded machine): colour correction of one 1080p frame took
about 77 ms, a chroma key 47 ms, an image mask 24 ms, and a scene with a
mask on one layer and a key and a correction on another 148 ms. A 30 fps
preview has 33 ms per frame. A still image with a filter cost as much
on every frame as a live capture.

Constraints:

- The CPU filters are the reference the Direct3D 11 shaders are checked
  against (ADR-0127): every byte they give must stay the same.
- The `SceneFilterer` port is frozen for its existing items, and the
  program preview (`program_preview*`) is another lane's.
- No new dependency: the workspace has no data-parallel library, so the
  work stays on one thread.
- The compositor crate forbids `unsafe`.

## Decision

1. **Fewer operations per pixel, the same operations per value.** The
   frame loop is compiled once per byte order and walks whole pixels
   into a packed buffer allocated once at its full size. Quantization
   truncates the clamped sum `clamp(v, 0, 1) · 255 + 0.5` (0.5 to 255.5,
   or NaN) instead of calling `floorf`: truncation is the floor there,
   and NaN still gives 0. Colour correction computes the tone (gamma,
   contrast, brightness) of each of the 256 codes once per frame, with
   the same function `correct_color` now calls, and looks it up; the
   matrix stays per pixel. The image mask finds each source column's
   mask column once per frame and reads each distinct mask texel once
   per mask row, through the same `mask_texel` and `mask_value`. The
   public per-pixel functions are unchanged.
2. **A chain writes over its own buffer.** The first filter of a chain
   reads the source and writes a packed copy; the next ones overwrite
   that copy, which nothing else holds yet. The free `filter_scene`
   keeps no state.
3. **`CpuSceneFilterer` keeps its copies.** For each chain it runs, it
   keeps the source frame, the frames of the chain's image masks and the
   filtered copy. When the same chain meets frames with the same pixel
   buffers (the same `Arc` address, format, size and stride), it returns
   the kept copy with the source's colour space and timestamp. The kept
   clones stop those buffers from being freed and their addresses
   reused, and a shared buffer is never written, so the same address
   means the same pixels. A copy unused for two calls is dropped: a
   transition filters its two scenes in two calls per frame
   (ADR-0195), and both stay kept.
4. **A new source reuses a free buffer.** When a chain meets a source it
   has not kept, it takes the oldest copy of the same chain that was not
   used in this call, whose source is not among this call's sources (a
   still image another layer or the other scene of a transition still
   shows) and whose pixels nothing else (a renderer still drawing them)
   holds, and writes into its buffer if the size fits; otherwise it
   allocates. The Direct3D 11 preview renderer holds the frames it
   uploaded, so their buffers are not reused while it keeps them.
5. **No parallelism.** Row-parallel filtering would need a library the
   workspace does not have; it is left out.

## Consequences

- Measured medians at 1080p, before and after: colour correction 77 to
  8 ms, chroma key 47 to 17 ms, image mask 24 to 14 ms, the scene above
  148 to 35 ms, and the same scene again on the same frames 152 ms to
  under a microsecond (all sizes in the benchmark page).
- The preview filters a still image, a colour source or a mask image
  once, and a capture once per new frame of the capture rather than per
  preview frame.
- A capture that hands over a new buffer for every frame gains the
  cheaper loop and the reused buffer only; the chroma key stays the
  dearest filter (16 ms per 1080p frame on this machine).
- Memory: per filtered layer, the filterer holds one source frame and
  one filtered copy for up to two calls after their last use, so a
  capture's buffer can live one or two preview frames longer.
- `CpuSceneFilterer` is no longer `Copy`; a clone starts with nothing
  kept. Only tests constructed it by value.
- The CPU compositor's `compose_filtered` keeps no copies: it only gains
  the cheaper loop. The Direct3D 11 compositor of the program filters its
  CPU sources through the same kept copies since, and keeps the mask
  images of its GPU sources on the device; before, a filtered camera or
  image was filtered again for every program frame.

## Verification

- `cargo test -p openrecord-compositor --lib filters`: every filter
  against its per-pixel functions on 37 x 23 frames with padded rows in
  both byte orders, with three colour corrections, three keys, four
  masks and masks smaller and larger than the source; a chain against
  its filters one by one, the source left untouched; the spare buffer
  written only when it fits and is not held; `quantize` against the
  `floor` form on every 4099th `f32` bit pattern and on 600 values
  around every code boundary; the kept copy returned for the same
  buffers with the new timestamp, a new copy for another buffer, chain
  or mask buffer, copies dropped after two unused calls while two
  alternating scenes stay kept, a freed buffer reused, a still source
  kept beside a live one on the same chain and in both scenes of a
  transition, and the same errors as without the cache.
- `cargo test -p openrecord-compositor --test kept_filter_copies`: a
  live source on a new buffer every frame (keyed and corrected) and a
  still one masked by a still image, drawn by the CPU preview renderer
  and by the Direct3D 11 one on WARP with the kept copies and with
  copies filtered afresh: the same bytes on all eight frames.
- `cargo test -p openrecord-compositor --test d3d11_kept_uploads`: the
  program compositor on WARP uploads a still source and a mask image once
  over several frames, and hands back the kept copy of a CPU source that
  did not change, with the pictures of a compositor that kept nothing.
- Unchanged and passing: the `d3d11_filters`, `d3d11_scene_filters`,
  `preview_effects`, `d3d11_preview_effects`, `scene_effects_pipeline`
  and `cpu_stinger` targets (Direct3D 11 on WARP only).
- `cargo test --release -p openrecord-compositor --test bench_filters --
  --ignored --nocapture` checks every row's bytes against the first
  implementation at 720p, 1080p and 1440p before timing them.
- Not verified: the preview's own frame time with live captures, the
  memory held, any other CPU, anything on screen. Only tests build a
  `CpuSceneFilterer`; nothing here shows the app handing one to the
  preview.
