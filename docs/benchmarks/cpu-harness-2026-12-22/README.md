# CPU scenarios of the benchmark harness, 2026-12-22

Raw results of one run of the harness (ADR-0221), as it wrote them:

- `idle.json`, `preview-cpu.json`, `record-rav1e-720p30.json`: the
  protocol, the environment, every resource sample of every trial
  (warm-up samples marked), each trial's media figures and the
  summary.
- `summary.md`: the tables the harness printed.
- `quality-rav1e-720p30.json`: PSNR and SSIM of 120 frames encoded
  offline by `quality-source`, decoded by FFmpeg 9.1 (libdav1d).

Machine: Windows 11 Pro 10.0.26300.10251, AMD Ryzen 7 7800X3D (16
logical processors), 64 GiB, NVIDIA GeForce RTX 3090 Ti (driver
32.0.16.2140, not used by these scenarios), release build of commit
`ef948d484b` with other uncommitted work in the tree, rustc 1.100.1.
DXGI lists the RTX 3090 Ti twice (a virtual display adapter renders on
it); the harness written after this run counts such entries
(`dxgi_entries`) instead of repeating them.

**The machine was not quiet.** Other builds ran during the whole run:
system CPU averaged 50 to 83 % per `idle` trial, 50 to 99 % per
`preview-cpu` trial and 87 to 100 % per `record-rav1e-720p30` trial
(the `system_cpu_percent` of each sample). These files show what the
harness records and the order of the figures under that load; they are
not a baseline.

Reproduce, from the repository root:

```text
cargo run --release -p openrecord-tests --example bench -- run --trials 5 --seconds 30 --warmup 5
cargo run --release -p openrecord-tests --example bench -- quality-source --out q --frames 120
ffmpeg -i q/recording.mp4 -f yuv4mpegpipe -pix_fmt yuv420p q/decoded.y4m
cargo run --release -p openrecord-tests --example bench -- quality q/reference.y4m q/decoded.y4m
```
