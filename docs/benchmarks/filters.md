# Source filters at 720p, 1080p and 1440p: CPU time per frame

`TASK.md` 4.7. ADR-0163 left the cost of the program preview's filters
unmeasured: every filtered layer was filtered on the CPU, whole and at
its source's size, on every frame drawn. This page measures colour
correction, chroma key and image mask, alone and chained in a scene, at
three sizes, before and after the changes of ADR-0198. Measured on
2026-12-22.

## How to run it

```text
cargo test --release -p openrecord-compositor --test bench_filters -- --ignored --nocapture
```

`crates/compositor/tests/bench_filters.rs` prints the table below in
Markdown. Every row filters one BGRA8 frame of the given size whose rows
are padded by 64 bytes: a green screen with noise on its left third,
noise elsewhere, half transparent at the bottom eighth.

- **Colour correction:** brightness 0.05, contrast 1.3, saturation 1.4,
  gamma 1.8, hue +25 degrees (a gamma other than 1, so the power curve
  runs).
- **Chroma key:** key (0, 210, 0), similarity 0.3, smoothness 0.1, spill
  0.4.
- **Image mask:** the luma of a 640 x 360 ramp stretched over the frame.
- **Scene, 3 filters on 2 layers:** `filter_scene` on two full-canvas
  layers of the camera, one masked, the other keyed then corrected.
- **Same scene, same frames again:** the same scene through
  `CpuSceneFilterer`, called again on the same frames, as the program
  preview calls it between two frames of a source.
- **Same scene, a new frame each time:** the same, given another buffer
  of the camera on each call (three in turn), as a live source gives it.

"Reference" is the first implementation's loop, kept in the benchmark
pixel for pixel on the public per-pixel functions; it runs in the same
process just before the crate's code, so both see the same machine
load. Before anything is timed, the benchmark checks that both give the
same bytes at full size, for every row. Each figure is the minimum and
the median of 15 runs after one to warm up, in milliseconds per frame.

## Machine and conditions

- AMD Ryzen 7 7800X3D, release build, one thread (the workspace has no
  data-parallel library and none was added).
- **The machine was not idle.** Other builds and tests shared it;
  Windows reported a CPU load between 40 % and 76 % around the runs.
  Read the times as upper figures for this machine; compare the two
  columns of one run rather than runs with each other.

## Before

Run 1, built from `bc2e38ab` with only the benchmark added, before any
change to the filters: "Now" was the code the preview ran, the same
loop as the reference. The reference is up to a fifth slower (the chroma
key most), likely because it calls the per-pixel functions from another
crate, where they may not be inlined; that cause was not checked. So
the fair before figure is this run's "Now"
column, and the summary under "After" compares it with run 2's "Now";
the speed-ups printed beside run 2 flatter the chroma key a little.

| Filter | Size | Reference ms (min / median) | Now ms (min / median) |
|---|---|---|---|
| Colour correction | 720p | 30.11 / 33.90 | 31.84 / 34.00 |
| Chroma key | 720p | 25.06 / 26.76 | 20.92 / 21.63 |
| Image mask | 720p | 10.08 / 11.53 | 9.74 / 10.93 |
| Scene, 3 filters on 2 layers | 720p | 66.54 / 72.58 | 63.63 / 67.20 |
| Same scene, same frames again | 720p | 67.20 / 71.99 | 62.31 / 65.45 |
| Colour correction | 1080p | 70.73 / 74.03 | 69.68 / 76.97 |
| Chroma key | 1080p | 56.60 / 59.17 | 42.73 / 47.12 |
| Image mask | 1080p | 21.44 / 25.39 | 22.12 / 23.67 |
| Scene, 3 filters on 2 layers | 1080p | 152.35 / 160.93 | 140.48 / 148.49 |
| Same scene, same frames again | 1080p | 154.44 / 162.97 | 149.39 / 152.42 |
| Colour correction | 1440p | 124.28 / 133.73 | 126.26 / 136.08 |
| Chroma key | 1440p | 96.38 / 104.98 | 77.18 / 86.36 |
| Image mask | 1440p | 42.73 / 44.76 | 38.99 / 42.00 |
| Scene, 3 filters on 2 layers | 1440p | 251.21 / 281.63 | 204.10 / 257.40 |
| Same scene, same frames again | 1440p | 260.95 / 279.81 | 239.11 / 262.51 |

A 30 fps preview has 33 ms per frame. Before, colour correcting one
1080p camera took about 70 ms, so a single filtered 1080p layer held
the preview under 15 frames a second on its own, and a still image with
a filter cost the same on every frame as a live capture.

## After

Run 2, built from `c8a0905e`. The "Same scene, a new frame each time"
row was added after run 1.

| Filter | Size | Reference ms (min / median) | Now ms (min / median) | Median speed-up |
|---|---|---|---|---|
| Colour correction | 720p | 24.24 / 26.06 | 3.4609 / 4.0451 | 6.4x |
| Chroma key | 720p | 18.78 / 20.43 | 6.5759 / 7.1031 | 2.9x |
| Image mask | 720p | 7.31 / 9.07 | 4.5881 / 5.8133 | 1.6x |
| Scene, 3 filters on 2 layers | 720p | 52.11 / 55.55 | 13.9399 / 14.9839 | 3.7x |
| Same scene, same frames again | 720p | 47.95 / 54.34 | 0.0003 / 0.0004 | no filtering |
| Same scene, a new frame each time | 720p | 47.47 / 54.17 | 12.6394 / 13.0395 | 4.2x |
| Colour correction | 1080p | 53.73 / 55.09 | 7.4488 / 7.8497 | 7.0x |
| Chroma key | 1080p | 40.47 / 43.50 | 16.0808 / 17.4621 | 2.5x |
| Image mask | 1080p | 21.00 / 22.87 | 9.8873 / 14.1190 | 1.6x |
| Scene, 3 filters on 2 layers | 1080p | 137.04 / 144.06 | 31.0797 / 34.8251 | 4.1x |
| Same scene, same frames again | 1080p | 115.68 / 124.75 | 0.0006 / 0.0007 | no filtering |
| Same scene, a new frame each time | 1080p | 114.83 / 123.47 | 29.2181 / 31.5901 | 3.9x |
| Colour correction | 1440p | 108.41 / 113.63 | 14.0001 / 16.6333 | 6.8x |
| Chroma key | 1440p | 77.52 / 80.75 | 26.8608 / 27.9861 | 2.9x |
| Image mask | 1440p | 34.86 / 37.15 | 16.6683 / 19.5065 | 1.9x |
| Scene, 3 filters on 2 layers | 1440p | 230.67 / 255.30 | 54.6311 / 63.1206 | 4.0x |
| Same scene, same frames again | 1440p | 215.69 / 243.75 | 0.0006 / 0.0007 | no filtering |
| Same scene, a new frame each time | 1440p | 198.60 / 214.21 | 48.8884 / 51.9458 | 4.1x |

Median before (run 1, "Now") against median after (run 2, "Now").
The two runs met different loads, so this table carries that
difference as well as the change:

| Filter | 720p | 1080p | 1440p |
|---|---|---|---|
| Colour correction | 34.00 → 4.05 ms | 76.97 → 7.85 ms | 136.08 → 16.63 ms |
| Chroma key | 21.63 → 7.10 ms | 47.12 → 17.46 ms | 86.36 → 27.99 ms |
| Image mask | 10.93 → 5.81 ms | 23.67 → 14.12 ms | 42.00 → 19.51 ms |
| Scene, 3 filters on 2 layers | 67.20 → 14.98 ms | 148.49 → 34.83 ms | 257.40 → 63.12 ms |
| Same scene, same frames again | 65.45 → 0.0004 ms | 152.42 → 0.0007 ms | 262.51 → 0.0007 ms |

## What changed

See ADR-0198 for the decision. In short:

- The frame loop runs once per byte order chosen when compiling, over
  whole pixels, into a packed buffer allocated at its full size, instead
  of growing a vector pixel by pixel, branching on the byte order for
  every pixel and copying the vector into the frame's buffer.
- Quantization truncates the clamped sum instead of calling `floorf`
  (the default x86-64 target has no SSE4.1 rounding instruction), which
  gives the same code for every input.
- Colour correction looks up the tone of each of the 256 codes, computed
  once per frame with the shader's operations, instead of a `log2` and an
  `exp2` per channel.
- The image mask finds the mask column under each source column once
  per frame and reads each distinct mask texel once per mask row.
- A chain writes its second and later filters over its own buffer.
- `CpuSceneFilterer` keeps, for each chain, the buffers it read and the
  copy it made: the same chain on the same buffers returns that copy,
  and a chain on a new source writes into the buffer of its oldest copy
  whose source is gone and which nobody holds any more.

## Same results

The benchmark compares every row's bytes with the reference at full
size. The parity tests of the filters pass unchanged:
`cargo test -p openrecord-compositor --lib filters` (now also every
filter against its per-pixel functions on odd, padded frames in both
byte orders, a chain against its filters one by one, the spare buffer
rules, `quantize` against `floor` over a spread of every `f32` bit
pattern and around every code boundary, and the kept copies), and the
`d3d11_filters`, `d3d11_scene_filters`, `preview_effects`,
`d3d11_preview_effects`, `scene_effects_pipeline` and `cpu_stinger`
targets (the Direct3D 11 ones on WARP). `kept_filter_copies` draws a
changing live source and a masked still one through the CPU and the
WARP preview renderers with kept and with fresh copies, and finds the
same frames.

## Not measured

- The preview itself: these are the filters alone, not a preview tick
  with captures, layout and drawing. Nothing here shows the app giving
  the preview a `CpuSceneFilterer` (`with_filters`); only tests build
  one, so the gain in the running app is not verified.
- How often a live capture hands the preview the same buffer twice: the
  third row of each size is the worst case, where it never does.
- Memory: a kept copy and the source it came from live until two calls
  have passed without them; not measured.
- The chroma key remains the dearest filter per pixel; its arithmetic is
  unchanged, and a variant without the spill branch was slower here.
- Any other CPU, and the Direct3D 11 filters, which this change does not
  touch.
