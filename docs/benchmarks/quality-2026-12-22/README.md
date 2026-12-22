# rav1e against x264 at equal bitrates, 2026-12-22

Raw results of `bench quality-matrix` (ADR-0326) on two clips. The tables
and what they say are in
[`../../benchmarks.md`](../../benchmarks.md#quality-at-equal-bitrates-adr-0326).

| File | What it is |
|---|---|
| `motion.json`, `page.json` | every score, the bytes and the settings of each encode |
| `motion-1500.png`, `motion-6000.png`, `page-300.png`, `page-1200.png` | the same part of frame 90, doubled: the clip, rav1e, x264, from left to right |

The harness was built from `42d1f5ce` with rustc 1.100.1, rav1e and its
encoder optimized, on a machine busy with other builds. Every frame was
encoded offline, one after the other, so the load changed how long it
took and nothing else. In each JSON, `commit`, `tracked_changes` and
`rustc` are those of the folder it ran from, not of the build. x264 runs
on several threads and its rate control is not the same to the byte from
one run to the next: a second run of `motion` at 3000 kb/s gave 3338 kb/s
and VMAF 69.51 where the file says 3385 and 69.71. rav1e gave the same
figures twice.

Reproduce, with FFmpeg 9.1 (`motion` is a zoom into the Mandelbrot set,
`page` the text of `CONTRIBUTING.md` at `f7323229` scrolling 6 pixels a
frame in Consolas):

```text
ffmpeg -f lavfi -i "mandelbrot=size=1920x1080:rate=60:start_scale=0.3:end_scale=0.0008:end_pts=600:inner=mincol" -frames:v 240 -vf format=yuv420p motion-1080.y4m
ffmpeg -f lavfi -i "color=c=0x1e1e28:size=1920x1080:rate=60" -frames:v 240 -vf "drawtext=fontfile=font.ttf:textfile=page.txt:expansion=none:fontsize=22:fontcolor=0xd8d8e0:line_spacing=6:x=40:y=40-6*n,format=yuv420p" page-1080.y4m
ffmpeg -i motion-1080.y4m -frames:v 180 -vf "scale=1280:720:flags=lanczos,format=yuv420p" motion.y4m
ffmpeg -i page-1080.y4m -frames:v 180 -vf "scale=1280:720:flags=lanczos,format=yuv420p" page.y4m
bench quality-matrix --reference motion.y4m --kbps 1500,3000,6000,12000 --out motion --frame 90
bench quality-matrix --reference page.y4m --kbps 300,600,1200 --out page --frame 90
```

`bench quality-table motion.json` prints the tables again, the scores at
equal bitrates included.
