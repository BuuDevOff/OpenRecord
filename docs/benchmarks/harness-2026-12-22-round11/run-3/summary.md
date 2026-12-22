OS: Microsoft Windows [version 10.0.26300.10251] | CPU: AMD Ryzen 7 7800X3D 8-Core Processor (16 logical) | GPU: NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140, 2 DXGI entries), AMD Radeon(TM) Graphics (driver 32.0.21045.11001, 1 DXGI entries) | app 0.0.0 at 72788c90b5 (release, tracked changes: true) | rustc 1.100.1 (20ddd0171 2026-11-25)

3 trials per scenario, each a new process: 5 s warm-up, then 20 s measured, a sample every 1000 ms.

### `record-rav1e-2160p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 93.53 | 100.28 | 106.30 | 88.38 | 13.74 | 78.23–94.51 | 78.35 |
| process_cpu_percent_of_machine | 5.85 | 6.27 | 6.64 | 5.52 | 0.86 | 4.89–5.91 | 0.31 |
| system_cpu_percent_of_machine | 93.75 | 99.90 | 100.00 | 88.96 | 14.92 | 86.48–91.67 | 6.78 |
| working_set_mib | 1014.69 | 1080.57 | 1128.34 | 1019.96 | 26.66 | 1015.10–1026.95 | 38.49 |
| private_mib | 1006.75 | 1073.17 | 1120.97 | 1012.38 | 26.71 | 1007.89–1019.20 | 36.09 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.28 | 25.95 | 29.19 | 16.22 | 6.08 | 15.23–16.95 | 0.79 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 63.28 to 111.61 MiB (median 64.73).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 57.07 | 45.29 | 210.40 | 8485.50 |
| bytes_written | 181375.00 | 143805.00 | 666561.00 | 85015132505.33 |
| canvas_convert.frames | 1.00 | 1.00 | 2.00 | 0.33 |
| canvas_convert.interval_ms.max | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| canvas_convert.interval_ms.mean | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| canvas_convert.interval_ms.p50 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| canvas_convert.interval_ms.p95 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| canvas_convert.interval_ms.p99 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| canvas_convert.per_second | 0.05 | 0.05 | 0.10 | 0.00 |
| canvas_convert.took_ms.max | 73.70 | 62.35 | 90.35 | 198.27 |
| canvas_convert.took_ms.mean | 64.57 | 62.35 | 90.35 | 242.16 |
| canvas_convert.took_ms.p50 | 62.35 | 55.45 | 90.35 | 341.52 |
| canvas_convert.took_ms.p95 | 73.70 | 62.35 | 90.35 | 198.27 |
| canvas_convert.took_ms.p99 | 73.70 | 62.35 | 90.35 | 198.27 |
| canvas_frames_presented | 21.00 | 20.00 | 22.00 | 1.00 |
| canvas_repeats | 3.00 | 3.00 | 4.00 | 0.33 |
| canvas_slots_skipped | 1408.00 | 1376.00 | 1458.00 | 1708.00 |
| capture_frames_delivered | 21.00 | 20.00 | 22.00 | 1.00 |
| capture_frames_dropped | 1503.00 | 1500.00 | 1504.00 | 4.33 |
| encode_feed.frames | 1.00 | 1.00 | 2.00 | 0.33 |
| encode_feed.interval_ms.max | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_feed.interval_ms.mean | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_feed.interval_ms.p50 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_feed.interval_ms.p95 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_feed.interval_ms.p99 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_feed.per_second | 0.05 | 0.05 | 0.10 | 0.00 |
| encode_feed.took_ms.max | 172.94 | 145.26 | 221.73 | 1499.24 |
| encode_feed.took_ms.mean | 154.45 | 145.26 | 221.73 | 1743.26 |
| encode_feed.took_ms.p50 | 145.26 | 135.97 | 221.73 | 2215.16 |
| encode_feed.took_ms.p95 | 172.94 | 145.26 | 221.73 | 1499.24 |
| encode_feed.took_ms.p99 | 172.94 | 145.26 | 221.73 | 1499.24 |
| encode_latency.count | 24.00 | 24.00 | 25.00 | 0.33 |
| encode_latency.max_ms | 90644.36 | 81118.80 | 91744.66 | 34142638.42 |
| encode_latency.mean_ms | 50188.39 | 46687.08 | 51643.57 | 6490589.02 |
| encode_latency.p50_ms | 90644.36 | 81118.80 | 91744.66 | 34142638.42 |
| encode_latency.p95_ms | 90644.36 | 81118.80 | 91744.66 | 34142638.42 |
| encode_latency.p99_ms | 90644.36 | 81118.80 | 91744.66 | 34142638.42 |
| encode_latency_exact.frames | 1.00 | 1.00 | 2.00 | 0.33 |
| encode_latency_exact.interval_ms.max | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_latency_exact.interval_ms.mean | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_latency_exact.interval_ms.p50 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_latency_exact.interval_ms.p95 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_latency_exact.interval_ms.p99 | 2991.17 | 2991.17 | 2991.17 | 0.00 |
| encode_latency_exact.per_second | 0.05 | 0.05 | 0.10 | 0.00 |
| encode_latency_exact.took_ms.max | 68263.25 | 60118.40 | 71823.86 | 36005672.28 |
| encode_latency_exact.took_ms.mean | 68263.25 | 60118.40 | 70328.27 | 29140708.23 |
| encode_latency_exact.took_ms.p50 | 68263.25 | 60118.40 | 68832.69 | 23766922.79 |
| encode_latency_exact.took_ms.p95 | 68263.25 | 60118.40 | 71823.86 | 36005672.28 |
| encode_latency_exact.took_ms.p99 | 68263.25 | 60118.40 | 71823.86 | 36005672.28 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 24.00 | 24.00 | 25.00 | 0.33 |
| frames_lost | 2911.00 | 2876.00 | 2962.00 | 1870.33 |
| frames_over_budget | 21.00 | 20.00 | 21.00 | 0.33 |
| mux_finished | 0.00 | 0.00 | 1.00 | 0.33 |
| recorded_seconds | 25.40 | 25.34 | 25.43 | 0.00 |
| samples_written | 12.00 | 11.00 | 24.00 | 52.33 |
