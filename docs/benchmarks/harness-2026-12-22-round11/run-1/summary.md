OS: Microsoft Windows [version 10.0.26300.10251] | CPU: AMD Ryzen 7 7800X3D 8-Core Processor (16 logical) | GPU: NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140, 2 DXGI entries), AMD Radeon(TM) Graphics (driver 32.0.21045.11001, 1 DXGI entries) | app 0.0.0 at ff4013890f (release, tracked changes: true) | rustc 1.100.1 (20ddd0171 2026-11-25)

3 trials per scenario, each a new process: 5 s warm-up, then 20 s measured, a sample every 1000 ms.

### `idle`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 0.00 | 1.56 | 1.57 | 0.16 | 0.47 | 0.00–0.47 | 0.07 |
| process_cpu_percent_of_machine | 0.00 | 0.10 | 0.10 | 0.01 | 0.03 | 0.00–0.03 | 0.00 |
| system_cpu_percent_of_machine | 86.52 | 98.91 | 99.42 | 83.72 | 13.46 | 77.72–91.55 | 50.30 |
| working_set_mib | 19.21 | 19.29 | 19.29 | 19.21 | 0.03 | 19.18–19.25 | 0.00 |
| private_mib | 9.18 | 9.46 | 9.46 | 9.24 | 0.13 | 9.20–9.29 | 0.00 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.07 | 27.57 | 29.08 | 18.58 | 6.61 | 17.12–19.59 | 1.67 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 0.03 to 0.07 MiB (median 0.04).

### `preview-cpu`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 20.34 | 26.44 | 31.25 | 20.71 | 3.44 | 20.38–21.25 | 0.22 |
| process_cpu_percent_of_machine | 1.27 | 1.65 | 1.95 | 1.29 | 0.21 | 1.27–1.33 | 0.00 |
| system_cpu_percent_of_machine | 99.90 | 100.00 | 100.00 | 97.17 | 5.09 | 96.26–97.74 | 0.64 |
| working_set_mib | 52.74 | 54.49 | 54.54 | 53.20 | 0.72 | 53.00–53.48 | 0.06 |
| private_mib | 42.09 | 43.84 | 43.89 | 42.58 | 0.72 | 42.33–42.85 | 0.07 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.28 | 26.62 | 27.91 | 17.24 | 5.73 | 16.42–18.37 | 1.02 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -0.77 to 0.30 MiB (median 0.14).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| frame_time.frames | 576.00 | 552.00 | 582.00 | 252.00 |
| frame_time.interval_ms.max | 91.88 | 72.88 | 96.94 | 160.92 |
| frame_time.interval_ms.mean | 34.72 | 34.36 | 36.23 | 0.98 |
| frame_time.interval_ms.p50 | 33.48 | 33.41 | 33.55 | 0.01 |
| frame_time.interval_ms.p95 | 47.66 | 43.30 | 60.05 | 75.51 |
| frame_time.interval_ms.p99 | 70.43 | 66.63 | 75.92 | 21.82 |
| frame_time.per_second | 28.80 | 27.60 | 29.10 | 0.63 |
| frame_time.took_ms.max | 40.80 | 38.27 | 56.16 | 93.78 |
| frame_time.took_ms.mean | 8.80 | 8.65 | 9.23 | 0.09 |
| frame_time.took_ms.p50 | 7.62 | 7.56 | 7.93 | 0.04 |
| frame_time.took_ms.p95 | 15.27 | 13.96 | 16.21 | 1.27 |
| frame_time.took_ms.p99 | 26.60 | 25.33 | 33.21 | 17.92 |
| frames_published_total | 739.00 | 717.00 | 747.00 | 241.33 |
| render_latency_metric.count | 576.00 | 552.00 | 582.00 | 252.00 |
| render_latency_metric.max_ms | 40.80 | 38.27 | 56.16 | 93.78 |
| render_latency_metric.mean_ms | 8.80 | 8.65 | 9.23 | 0.09 |
| render_latency_metric.p50_ms | 8.00 | 8.00 | 8.00 | 0.00 |
| render_latency_metric.p95_ms | 16.00 | 14.00 | 20.00 | 9.33 |
| render_latency_metric.p99_ms | 33.00 | 33.00 | 50.00 | 96.33 |
| render_ms.max | 40.80 | 38.27 | 56.16 | 93.78 |
| render_ms.mean | 8.80 | 8.65 | 9.23 | 0.09 |
| render_ms.p50 | 7.62 | 7.56 | 7.93 | 0.04 |
| render_ms.p95 | 15.27 | 13.96 | 16.21 | 1.27 |
| render_ms.p99 | 26.60 | 25.33 | 33.21 | 17.92 |
| renders | 576.00 | 552.00 | 582.00 | 252.00 |
| renders_per_second | 28.80 | 27.60 | 29.10 | 0.63 |

### `preview-warp`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 62.50 | 85.86 | 92.21 | 61.82 | 15.52 | 56.63–64.53 | 20.21 |
| process_cpu_percent_of_machine | 3.91 | 5.37 | 5.76 | 3.86 | 0.97 | 3.54–4.03 | 0.08 |
| system_cpu_percent_of_machine | 95.41 | 100.00 | 100.00 | 86.44 | 18.76 | 65.53–99.19 | 333.23 |
| working_set_mib | 75.52 | 77.33 | 78.07 | 75.75 | 0.71 | 75.35–76.04 | 0.13 |
| private_mib | 62.09 | 63.92 | 64.96 | 62.14 | 1.00 | 61.70–62.48 | 0.16 |
| process_gpu_busiest_engine_percent | 27.20 | 49.44 | 54.54 | 27.53 | 14.06 | 12.70–40.63 | 197.33 |
| system_gpu_busiest_engine_percent | 27.65 | 49.44 | 54.54 | 30.71 | 11.09 | 21.41–40.63 | 92.69 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 0.04 to 1.16 MiB (median 0.35).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| frame_time.frames | 570.00 | 535.00 | 600.00 | 1058.33 |
| frame_time.interval_ms.max | 80.96 | 39.51 | 118.86 | 1575.04 |
| frame_time.interval_ms.mean | 35.09 | 33.33 | 37.39 | 4.13 |
| frame_time.interval_ms.p50 | 33.46 | 33.35 | 33.52 | 0.01 |
| frame_time.interval_ms.p95 | 47.80 | 34.76 | 70.80 | 332.92 |
| frame_time.interval_ms.p99 | 73.38 | 35.26 | 84.22 | 661.41 |
| frame_time.per_second | 28.50 | 26.75 | 30.00 | 2.65 |
| frame_time.took_ms.max | 40.42 | 29.54 | 82.57 | 784.47 |
| frame_time.took_ms.mean | 12.32 | 5.38 | 17.46 | 36.75 |
| frame_time.took_ms.p50 | 10.33 | 4.39 | 15.72 | 32.16 |
| frame_time.took_ms.p95 | 25.82 | 10.74 | 33.96 | 138.79 |
| frame_time.took_ms.p99 | 35.00 | 17.24 | 48.37 | 243.92 |
| frames_published_total | 697.00 | 693.00 | 754.00 | 1164.33 |
| render_latency_metric.count | 570.00 | 535.00 | 600.00 | 1058.33 |
| render_latency_metric.max_ms | 40.42 | 29.54 | 82.57 | 784.47 |
| render_latency_metric.mean_ms | 12.32 | 5.38 | 17.46 | 36.75 |
| render_latency_metric.p50_ms | 12.00 | 5.00 | 16.00 | 31.00 |
| render_latency_metric.p95_ms | 33.00 | 12.00 | 50.00 | 362.33 |
| render_latency_metric.p99_ms | 40.42 | 20.00 | 50.00 | 234.80 |
| render_ms.max | 40.42 | 29.54 | 82.57 | 784.47 |
| render_ms.mean | 12.32 | 5.38 | 17.46 | 36.75 |
| render_ms.p50 | 10.33 | 4.39 | 15.72 | 32.16 |
| render_ms.p95 | 25.82 | 10.74 | 33.96 | 138.79 |
| render_ms.p99 | 35.00 | 17.24 | 48.37 | 243.92 |
| renders | 570.00 | 535.00 | 600.00 | 1058.33 |
| renders_per_second | 28.50 | 26.75 | 30.00 | 2.65 |

### `record-rav1e-720p30`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 92.23 | 103.09 | 107.80 | 90.08 | 10.40 | 82.19–96.33 | 52.00 |
| process_cpu_percent_of_machine | 5.76 | 6.44 | 6.74 | 5.63 | 0.65 | 5.14–6.02 | 0.20 |
| system_cpu_percent_of_machine | 94.62 | 100.00 | 100.00 | 93.49 | 7.32 | 90.54–96.10 | 7.80 |
| working_set_mib | 199.90 | 201.82 | 208.77 | 200.14 | 1.48 | 199.88–200.48 | 0.10 |
| private_mib | 191.04 | 192.57 | 201.76 | 191.08 | 2.18 | 190.58–191.62 | 0.27 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 16.84 | 27.19 | 28.17 | 18.46 | 6.18 | 18.21–18.88 | 0.13 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 0.46 to 8.62 MiB (median 0.83).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 269.08 | 246.89 | 295.07 | 581.56 |
| bytes_written | 857881.00 | 786830.00 | 940684.00 | 5929272454.33 |
| canvas_convert.frames | 45.00 | 40.00 | 48.00 | 16.33 |
| canvas_convert.interval_ms.max | 905.68 | 724.84 | 1039.44 | 24926.89 |
| canvas_convert.interval_ms.mean | 444.69 | 395.37 | 491.92 | 2330.56 |
| canvas_convert.interval_ms.p50 | 414.42 | 378.66 | 500.50 | 3922.15 |
| canvas_convert.interval_ms.p95 | 655.07 | 548.89 | 700.59 | 6059.77 |
| canvas_convert.interval_ms.p99 | 905.68 | 724.84 | 1039.44 | 24926.89 |
| canvas_convert.per_second | 2.25 | 2.00 | 2.40 | 0.04 |
| canvas_convert.took_ms.max | 10.00 | 9.85 | 13.06 | 3.28 |
| canvas_convert.took_ms.mean | 9.04 | 8.81 | 9.27 | 0.05 |
| canvas_convert.took_ms.p50 | 9.01 | 8.79 | 9.12 | 0.03 |
| canvas_convert.took_ms.p95 | 9.79 | 9.63 | 11.14 | 0.68 |
| canvas_convert.took_ms.p99 | 10.00 | 9.85 | 13.06 | 3.28 |
| canvas_frames_presented | 78.00 | 72.00 | 84.00 | 36.00 |
| canvas_repeats | 0.00 | 0.00 | 1.00 | 0.33 |
| canvas_slots_skipped | 682.00 | 679.00 | 687.00 | 16.33 |
| capture_frames_delivered | 79.00 | 72.00 | 84.00 | 36.33 |
| capture_frames_dropped | 687.00 | 682.00 | 693.00 | 30.33 |
| encode_latency.count | 79.00 | 72.00 | 84.00 | 36.33 |
| encode_latency.max_ms | 11477.17 | 11446.72 | 11548.67 | 2739.16 |
| encode_latency.mean_ms | 6103.46 | 5631.27 | 6694.87 | 283993.59 |
| encode_latency.p50_ms | 11477.17 | 11446.72 | 11548.67 | 2739.16 |
| encode_latency.p95_ms | 11477.17 | 11446.72 | 11548.67 | 2739.16 |
| encode_latency.p99_ms | 11477.17 | 11446.72 | 11548.67 | 2739.16 |
| frame_rate | 30.00 | 30.00 | 30.00 | 0.00 |
| frames_encoded | 79.00 | 72.00 | 84.00 | 36.33 |
| frames_lost | 1369.00 | 1361.00 | 1380.00 | 91.00 |
| frames_over_budget | 66.00 | 59.00 | 71.00 | 36.33 |
| recorded_seconds | 25.50 | 25.50 | 25.51 | 0.00 |
| samples_written | 79.00 | 72.00 | 84.00 | 36.33 |

### `record-rav1e-1080p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 97.40 | 106.41 | 109.39 | 96.62 | 8.14 | 92.04–101.02 | 20.17 |
| process_cpu_percent_of_machine | 6.09 | 6.65 | 6.84 | 6.04 | 0.51 | 5.75–6.31 | 0.08 |
| system_cpu_percent_of_machine | 90.92 | 100.00 | 100.00 | 85.02 | 16.45 | 72.64–95.17 | 130.61 |
| working_set_mib | 366.30 | 369.38 | 370.55 | 356.16 | 23.25 | 352.88–361.25 | 19.96 |
| private_mib | 357.97 | 360.80 | 361.87 | 347.31 | 23.71 | 344.10–352.51 | 20.66 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.75 | 27.34 | 28.15 | 17.66 | 5.56 | 17.09–18.24 | 0.33 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 63.87 to 86.06 MiB (median 81.85).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 156.14 | 146.07 | 249.48 | 3251.01 |
| bytes_written | 497360.00 | 465055.00 | 794427.00 | 32963054983.00 |
| canvas_convert.frames | 26.00 | 21.00 | 33.00 | 36.33 |
| canvas_convert.interval_ms.max | 1599.14 | 1553.86 | 1876.49 | 30511.22 |
| canvas_convert.interval_ms.mean | 790.96 | 551.57 | 900.33 | 31816.80 |
| canvas_convert.interval_ms.p50 | 750.72 | 493.63 | 783.29 | 25177.72 |
| canvas_convert.interval_ms.p95 | 1377.44 | 946.32 | 1811.41 | 187097.07 |
| canvas_convert.interval_ms.p99 | 1599.14 | 1553.86 | 1876.49 | 30511.22 |
| canvas_convert.per_second | 1.30 | 1.05 | 1.65 | 0.09 |
| canvas_convert.took_ms.max | 22.00 | 21.28 | 22.24 | 0.25 |
| canvas_convert.took_ms.mean | 19.25 | 17.69 | 19.97 | 1.37 |
| canvas_convert.took_ms.p50 | 20.06 | 18.14 | 20.25 | 1.37 |
| canvas_convert.took_ms.p95 | 21.34 | 20.54 | 21.39 | 0.23 |
| canvas_convert.took_ms.p99 | 22.00 | 21.28 | 22.24 | 0.25 |
| canvas_frames_presented | 49.00 | 44.00 | 53.00 | 20.33 |
| canvas_repeats | 1.00 | 0.00 | 4.00 | 4.33 |
| canvas_slots_skipped | 1447.00 | 1444.00 | 1467.00 | 156.33 |
| capture_frames_delivered | 49.00 | 44.00 | 54.00 | 25.00 |
| capture_frames_dropped | 1480.00 | 1475.00 | 1484.00 | 20.33 |
| encode_latency.count | 49.00 | 45.00 | 57.00 | 37.33 |
| encode_latency.max_ms | 17936.39 | 17019.34 | 18609.25 | 636916.25 |
| encode_latency.mean_ms | 11396.36 | 9747.60 | 12499.14 | 1917587.98 |
| encode_latency.p50_ms | 17936.39 | 17019.34 | 18609.25 | 636916.25 |
| encode_latency.p95_ms | 17936.39 | 17019.34 | 18609.25 | 636916.25 |
| encode_latency.p99_ms | 17936.39 | 17019.34 | 18609.25 | 636916.25 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 49.00 | 45.00 | 57.00 | 37.33 |
| frames_lost | 2927.00 | 2919.00 | 2951.00 | 277.33 |
| frames_over_budget | 45.00 | 41.00 | 53.00 | 37.33 |
| recorded_seconds | 25.48 | 25.47 | 25.48 | 0.00 |
| samples_written | 49.00 | 45.00 | 57.00 | 37.33 |

### `record-rav1e-1440p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 101.54 | 106.22 | 107.79 | 100.54 | 4.02 | 98.50–101.56 | 3.13 |
| process_cpu_percent_of_machine | 6.35 | 6.64 | 6.74 | 6.28 | 0.25 | 6.16–6.35 | 0.01 |
| system_cpu_percent_of_machine | 73.44 | 94.34 | 100.00 | 71.77 | 16.09 | 63.84–85.01 | 133.04 |
| working_set_mib | 614.56 | 617.90 | 621.14 | 579.59 | 50.62 | 573.55–585.32 | 34.71 |
| private_mib | 605.68 | 610.25 | 612.75 | 571.11 | 50.98 | 564.93–576.99 | 36.47 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.64 | 27.63 | 29.07 | 18.50 | 6.48 | 18.16–18.84 | 0.11 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 137.45 to 146.08 MiB (median 144.91).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 186.62 | 185.19 | 229.54 | 635.19 |
| bytes_written | 594120.00 | 589446.00 | 730875.00 | 6454323057.00 |
| canvas_convert.frames | 16.00 | 12.00 | 17.00 | 7.00 |
| canvas_convert.interval_ms.max | 4152.09 | 3530.44 | 4579.32 | 278188.06 |
| canvas_convert.interval_ms.mean | 1192.92 | 1152.52 | 1536.75 | 44580.90 |
| canvas_convert.interval_ms.p50 | 1033.90 | 946.17 | 1183.79 | 14438.10 |
| canvas_convert.interval_ms.p95 | 4152.09 | 3530.44 | 4579.32 | 278188.06 |
| canvas_convert.interval_ms.p99 | 4152.09 | 3530.44 | 4579.32 | 278188.06 |
| canvas_convert.per_second | 0.80 | 0.60 | 0.85 | 0.02 |
| canvas_convert.took_ms.max | 36.86 | 36.61 | 40.60 | 4.98 |
| canvas_convert.took_ms.mean | 32.96 | 30.37 | 33.50 | 2.81 |
| canvas_convert.took_ms.p50 | 33.63 | 29.82 | 34.27 | 5.78 |
| canvas_convert.took_ms.p95 | 36.86 | 36.61 | 40.60 | 4.98 |
| canvas_convert.took_ms.p99 | 36.86 | 36.61 | 40.60 | 4.98 |
| canvas_frames_presented | 37.00 | 34.00 | 40.00 | 9.00 |
| canvas_repeats | 2.00 | 1.00 | 2.00 | 0.33 |
| canvas_slots_skipped | 1478.00 | 1440.00 | 1487.00 | 622.33 |
| capture_frames_delivered | 39.00 | 34.00 | 40.00 | 10.33 |
| capture_frames_dropped | 1489.00 | 1489.00 | 1495.00 | 12.00 |
| encode_latency.count | 39.00 | 36.00 | 41.00 | 6.33 |
| encode_latency.max_ms | 29448.72 | 26368.29 | 30816.61 | 5191296.06 |
| encode_latency.mean_ms | 17208.57 | 16624.65 | 19419.71 | 2173735.51 |
| encode_latency.p50_ms | 29448.72 | 26368.29 | 30816.61 | 5191296.06 |
| encode_latency.p95_ms | 29448.72 | 26368.29 | 30816.61 | 5191296.06 |
| encode_latency.p99_ms | 29448.72 | 26368.29 | 30816.61 | 5191296.06 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 39.00 | 36.00 | 41.00 | 6.33 |
| frames_lost | 2967.00 | 2929.00 | 2982.00 | 746.33 |
| frames_over_budget | 35.00 | 32.00 | 37.00 | 6.33 |
| recorded_seconds | 25.47 | 25.46 | 25.47 | 0.00 |
| samples_written | 39.00 | 36.00 | 41.00 | 6.33 |

### `record-rav1e-2160p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 92.00 | 103.09 | 109.40 | 89.40 | 10.63 | 80.15–98.52 | 84.34 |
| process_cpu_percent_of_machine | 5.75 | 6.44 | 6.84 | 5.59 | 0.66 | 5.01–6.16 | 0.33 |
| system_cpu_percent_of_machine | 95.51 | 100.00 | 100.00 | 87.83 | 14.38 | 73.69–96.14 | 151.53 |
| working_set_mib | 1015.18 | 1128.40 | 1191.17 | 1023.73 | 37.80 | 1009.57–1044.97 | 350.90 |
| private_mib | 1006.35 | 1120.33 | 1183.77 | 1015.79 | 37.91 | 1001.74–1037.08 | 351.42 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.33 | 27.15 | 30.30 | 17.86 | 6.21 | 17.04–18.87 | 0.87 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -10.93 to 174.05 MiB (median 49.73).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 207.17 | 207.17 | 207.17 | 0.00 |
| bytes_written | 657530.00 | 657530.00 | 657530.00 | 0.00 |
| canvas_convert.frames | 1.00 | 0.00 | 3.00 | 2.33 |
| canvas_convert.interval_ms.max | 2744.31 | 2744.31 | 2744.31 | 0.00 |
| canvas_convert.interval_ms.mean | 2547.50 | 2547.50 | 2547.50 | 0.00 |
| canvas_convert.interval_ms.p50 | 2350.69 | 2350.69 | 2350.69 | 0.00 |
| canvas_convert.interval_ms.p95 | 2744.31 | 2744.31 | 2744.31 | 0.00 |
| canvas_convert.interval_ms.p99 | 2744.31 | 2744.31 | 2744.31 | 0.00 |
| canvas_convert.per_second | 0.05 | 0.00 | 0.15 | 0.01 |
| canvas_convert.took_ms.max | 76.80 | 76.80 | 87.27 | 54.88 |
| canvas_convert.took_ms.mean | 69.47 | 69.47 | 87.27 | 158.54 |
| canvas_convert.took_ms.p50 | 68.96 | 68.96 | 87.27 | 167.64 |
| canvas_convert.took_ms.p95 | 76.80 | 76.80 | 87.27 | 54.88 |
| canvas_convert.took_ms.p99 | 76.80 | 76.80 | 87.27 | 54.88 |
| canvas_frames_presented | 21.00 | 19.00 | 23.00 | 4.00 |
| canvas_repeats | 3.00 | 3.00 | 4.00 | 0.33 |
| canvas_slots_skipped | 1355.00 | 151.00 | 1417.00 | 509369.33 |
| capture_frames_delivered | 21.00 | 19.00 | 23.00 | 4.00 |
| capture_frames_dropped | 1501.00 | 1500.00 | 1504.00 | 4.33 |
| encode_latency.count | 24.00 | 23.00 | 26.00 | 2.33 |
| encode_latency.max_ms | 84713.51 | 77328.59 | 92991.23 | 61395941.26 |
| encode_latency.mean_ms | 50572.61 | 41039.47 | 52936.60 | 39668521.79 |
| encode_latency.p50_ms | 84713.51 | 77328.59 | 92991.23 | 61395941.26 |
| encode_latency.p95_ms | 84713.51 | 77328.59 | 92991.23 | 61395941.26 |
| encode_latency.p99_ms | 84713.51 | 77328.59 | 92991.23 | 61395941.26 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 24.00 | 23.00 | 26.00 | 2.33 |
| frames_lost | 2859.00 | 1651.00 | 2918.00 | 511339.00 |
| frames_over_budget | 20.00 | 19.00 | 22.00 | 2.33 |
| recorded_seconds | 25.39 | 25.35 | 25.41 | 0.00 |
| samples_written | 26.00 | 26.00 | 26.00 | 0.00 |

### `record-rav1e-mobile`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 98.42 | 104.71 | 106.28 | 96.98 | 6.61 | 89.84–101.25 | 38.70 |
| process_cpu_percent_of_machine | 6.15 | 6.54 | 6.64 | 6.06 | 0.41 | 5.62–6.33 | 0.15 |
| system_cpu_percent_of_machine | 79.79 | 100.00 | 100.00 | 81.62 | 15.83 | 67.91–99.24 | 256.90 |
| working_set_mib | 371.18 | 375.55 | 380.32 | 369.52 | 10.42 | 367.46–372.00 | 5.28 |
| private_mib | 362.71 | 368.03 | 373.79 | 361.06 | 10.91 | 358.70–363.78 | 6.53 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 18.13 | 27.36 | 28.47 | 19.10 | 6.49 | 16.79–20.59 | 4.13 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -1.75 to 50.27 MiB (median 49.58).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 354.98 | 270.65 | 367.02 | 2757.37 |
| bytes_written | 1131400.00 | 862650.00 | 1168926.00 | 27906625225.33 |
| canvas_convert.frames | 31.00 | 23.00 | 34.00 | 32.33 |
| canvas_convert.interval_ms.max | 1306.98 | 1044.78 | 1460.63 | 44215.43 |
| canvas_convert.interval_ms.mean | 634.61 | 595.58 | 855.05 | 19572.96 |
| canvas_convert.interval_ms.p50 | 737.23 | 641.16 | 948.75 | 24762.32 |
| canvas_convert.interval_ms.p95 | 1289.52 | 1013.53 | 1422.37 | 43495.46 |
| canvas_convert.interval_ms.p99 | 1306.98 | 1044.78 | 1460.63 | 44215.43 |
| canvas_convert.per_second | 1.55 | 1.15 | 1.70 | 0.08 |
| canvas_convert.took_ms.max | 9.92 | 9.61 | 10.02 | 0.04 |
| canvas_convert.took_ms.mean | 8.15 | 7.90 | 9.14 | 0.43 |
| canvas_convert.took_ms.p50 | 8.48 | 7.99 | 9.12 | 0.33 |
| canvas_convert.took_ms.p95 | 9.58 | 9.56 | 9.81 | 0.02 |
| canvas_convert.took_ms.p99 | 9.92 | 9.61 | 10.02 | 0.04 |
| canvas_frames_presented | 56.00 | 47.00 | 61.00 | 50.33 |
| canvas_repeats | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_slots_skipped | 1433.00 | 1425.00 | 1467.00 | 497.33 |
| capture_frames_delivered | 58.00 | 47.00 | 61.00 | 54.33 |
| capture_frames_dropped | 1472.00 | 1468.00 | 1481.00 | 44.33 |
| encode_latency.count | 56.00 | 47.00 | 61.00 | 50.33 |
| encode_latency.max_ms | 17861.08 | 16799.80 | 25382.78 | 21894971.08 |
| encode_latency.mean_ms | 9787.10 | 9390.73 | 13781.65 | 5898947.00 |
| encode_latency.p50_ms | 17861.08 | 16799.80 | 25382.78 | 21894971.08 |
| encode_latency.p95_ms | 17861.08 | 16799.80 | 25382.78 | 21894971.08 |
| encode_latency.p99_ms | 17861.08 | 16799.80 | 25382.78 | 21894971.08 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 56.00 | 47.00 | 61.00 | 50.33 |
| frames_lost | 2914.00 | 2893.00 | 2939.00 | 530.33 |
| frames_over_budget | 52.00 | 43.00 | 57.00 | 50.33 |
| recorded_seconds | 25.50 | 25.48 | 25.50 | 0.00 |
| samples_written | 56.00 | 47.00 | 61.00 | 50.33 |

### `dual-canvas-rav1e`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 183.98 | 204.63 | 209.34 | 178.99 | 21.43 | 171.52–183.99 | 43.46 |
| process_cpu_percent_of_machine | 11.50 | 12.79 | 13.08 | 11.19 | 1.34 | 10.72–11.50 | 0.17 |
| system_cpu_percent_of_machine | 94.82 | 100.00 | 100.00 | 90.99 | 10.54 | 88.66–94.56 | 9.83 |
| working_set_mib | 698.12 | 703.22 | 704.20 | 691.86 | 17.89 | 689.27–694.01 | 5.76 |
| private_mib | 689.87 | 695.88 | 697.30 | 683.69 | 18.38 | 681.40–685.96 | 5.19 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 16.51 | 26.96 | 27.88 | 17.58 | 5.84 | 16.97–18.05 | 0.30 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 25.77 to 80.87 MiB (median 80.37).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| capture_sessions_opened | 1.00 | 1.00 | 1.00 | 0.00 |
| mobile.average_kbps | 274.71 | 264.16 | 328.36 | 1185.39 |
| mobile.bytes_written | 1372740.00 | 1315127.00 | 1597841.00 | 22319487294.33 |
| mobile.canvas_convert.frames | 25.00 | 21.00 | 26.00 | 7.00 |
| mobile.canvas_convert.interval_ms.max | 1276.33 | 1253.81 | 1560.61 | 29242.02 |
| mobile.canvas_convert.interval_ms.mean | 791.44 | 789.26 | 952.70 | 8786.71 |
| mobile.canvas_convert.interval_ms.p50 | 926.07 | 865.03 | 927.78 | 1277.55 |
| mobile.canvas_convert.interval_ms.p95 | 1221.23 | 1214.11 | 1387.90 | 9672.42 |
| mobile.canvas_convert.interval_ms.p99 | 1276.33 | 1253.81 | 1560.61 | 29242.02 |
| mobile.canvas_convert.per_second | 1.25 | 1.05 | 1.30 | 0.02 |
| mobile.canvas_convert.took_ms.max | 10.38 | 10.22 | 11.27 | 0.32 |
| mobile.canvas_convert.took_ms.mean | 8.80 | 8.58 | 9.54 | 0.26 |
| mobile.canvas_convert.took_ms.p50 | 9.13 | 8.72 | 9.43 | 0.13 |
| mobile.canvas_convert.took_ms.p95 | 10.09 | 9.79 | 10.67 | 0.20 |
| mobile.canvas_convert.took_ms.p99 | 10.38 | 10.22 | 11.27 | 0.32 |
| mobile.canvas_frames_presented | 76.00 | 71.00 | 79.00 | 16.33 |
| mobile.canvas_repeats | 0.00 | 0.00 | 0.00 | 0.00 |
| mobile.canvas_slots_skipped | 2286.00 | 2234.00 | 2290.00 | 976.00 |
| mobile.capture_frames_delivered | 0.00 | 0.00 | 0.00 | 0.00 |
| mobile.capture_frames_dropped | 0.00 | 0.00 | 0.00 | 0.00 |
| mobile.encode_latency.count | 76.00 | 71.00 | 79.00 | 16.33 |
| mobile.encode_latency.max_ms | 15088.66 | 14782.13 | 19675.54 | 7513164.57 |
| mobile.encode_latency.mean_ms | 9802.90 | 9461.40 | 10070.51 | 93207.12 |
| mobile.encode_latency.p50_ms | 15088.66 | 14782.13 | 19675.54 | 7513164.57 |
| mobile.encode_latency.p95_ms | 15088.66 | 14782.13 | 19675.54 | 7513164.57 |
| mobile.encode_latency.p99_ms | 15088.66 | 14782.13 | 19675.54 | 7513164.57 |
| mobile.frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| mobile.frames_encoded | 76.00 | 71.00 | 79.00 | 16.33 |
| mobile.frames_lost | 2286.00 | 2234.00 | 2290.00 | 976.00 |
| mobile.frames_over_budget | 72.00 | 67.00 | 75.00 | 16.33 |
| mobile.recorded_seconds | 39.83 | 38.93 | 39.98 | 0.32 |
| mobile.samples_written | 76.00 | 71.00 | 79.00 | 16.33 |
| pc.average_kbps | 172.32 | 170.73 | 187.94 | 90.41 |
| pc.bytes_written | 548769.00 | 543801.00 | 599155.00 | 937915889.33 |
| pc.canvas_convert.frames | 24.00 | 20.00 | 24.00 | 5.33 |
| pc.canvas_convert.interval_ms.max | 1529.65 | 1475.80 | 2413.87 | 277450.99 |
| pc.canvas_convert.interval_ms.mean | 852.06 | 851.75 | 966.62 | 4386.91 |
| pc.canvas_convert.interval_ms.p50 | 828.23 | 802.84 | 874.45 | 1318.13 |
| pc.canvas_convert.interval_ms.p95 | 1392.53 | 1336.50 | 2413.87 | 367833.20 |
| pc.canvas_convert.interval_ms.p99 | 1529.65 | 1475.80 | 2413.87 | 277450.99 |
| pc.canvas_convert.per_second | 1.20 | 1.00 | 1.20 | 0.01 |
| pc.canvas_convert.took_ms.max | 22.88 | 22.59 | 24.29 | 0.82 |
| pc.canvas_convert.took_ms.mean | 20.00 | 19.54 | 21.07 | 0.62 |
| pc.canvas_convert.took_ms.p50 | 20.12 | 19.78 | 21.12 | 0.49 |
| pc.canvas_convert.took_ms.p95 | 22.25 | 22.16 | 22.58 | 0.05 |
| pc.canvas_convert.took_ms.p99 | 22.88 | 22.59 | 24.29 | 0.82 |
| pc.canvas_frames_presented | 48.00 | 45.00 | 49.00 | 4.33 |
| pc.canvas_repeats | 0.00 | 0.00 | 0.00 | 0.00 |
| pc.canvas_slots_skipped | 1478.00 | 1461.00 | 1479.00 | 102.33 |
| pc.capture_frames_delivered | 0.00 | 0.00 | 0.00 | 0.00 |
| pc.capture_frames_dropped | 0.00 | 0.00 | 0.00 | 0.00 |
| pc.encode_latency.count | 48.00 | 45.00 | 49.00 | 4.33 |
| pc.encode_latency.max_ms | 16828.13 | 16314.54 | 18938.33 | 1933492.78 |
| pc.encode_latency.mean_ms | 11158.16 | 11130.96 | 12147.91 | 335759.87 |
| pc.encode_latency.p50_ms | 16828.13 | 16314.54 | 18938.33 | 1933492.78 |
| pc.encode_latency.p95_ms | 16828.13 | 16314.54 | 18938.33 | 1933492.78 |
| pc.encode_latency.p99_ms | 16828.13 | 16314.54 | 18938.33 | 1933492.78 |
| pc.frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| pc.frames_encoded | 48.00 | 45.00 | 49.00 | 4.33 |
| pc.frames_lost | 1478.00 | 1461.00 | 1479.00 | 102.33 |
| pc.frames_over_budget | 44.00 | 41.00 | 45.00 | 4.33 |
| pc.recorded_seconds | 25.48 | 25.48 | 25.50 | 0.00 |
| pc.samples_written | 48.00 | 45.00 | 49.00 | 4.33 |

### `live-rav1e-720p30-1`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 95.30 | 103.13 | 104.66 | 93.25 | 8.21 | 89.04–97.97 | 20.13 |
| process_cpu_percent_of_machine | 5.96 | 6.45 | 6.54 | 5.83 | 0.51 | 5.57–6.12 | 0.08 |
| system_cpu_percent_of_machine | 95.14 | 100.00 | 100.00 | 90.97 | 9.72 | 83.52–98.90 | 59.36 |
| working_set_mib | 172.79 | 175.06 | 176.64 | 171.33 | 6.18 | 169.79–172.53 | 1.97 |
| private_mib | 163.82 | 166.83 | 167.29 | 162.49 | 5.99 | 160.61–163.67 | 2.70 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 16.24 | 26.77 | 27.89 | 17.44 | 5.77 | 16.69–18.74 | 1.28 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -8.43 to 22.93 MiB (median 0.96).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| canvas_frames.frames | 42.00 | 37.00 | 63.00 | 190.33 |
| canvas_frames.interval_ms.count | 41.00 | 36.00 | 62.00 | 190.33 |
| canvas_frames.interval_ms.max | 785.82 | 768.82 | 828.82 | 956.42 |
| canvas_frames.interval_ms.mean | 480.54 | 318.00 | 538.54 | 13070.08 |
| canvas_frames.interval_ms.min | 241.45 | 132.29 | 279.60 | 5845.54 |
| canvas_frames.interval_ms.p50 | 490.65 | 320.44 | 520.20 | 11624.71 |
| canvas_frames.interval_ms.p95 | 666.49 | 502.37 | 711.61 | 12125.70 |
| canvas_frames.interval_ms.p99 | 785.82 | 768.82 | 828.82 | 956.42 |
| canvas_frames.interval_ms.std_dev | 114.50 | 109.28 | 122.92 | 47.35 |
| canvas_frames.interval_ms.variance | 13111.02 | 11942.14 | 15109.02 | 2564566.57 |
| canvas_frames.per_second | 2.10 | 1.85 | 3.15 | 0.48 |
| canvas_frames.took_ms.count | 42.00 | 37.00 | 63.00 | 190.33 |
| canvas_frames.took_ms.max | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.mean | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.min | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p50 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p95 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p99 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.std_dev | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.variance | 0.00 | 0.00 | 0.00 | 0.00 |
| capture_frames_delivered_total | 80.00 | 74.00 | 102.00 | 217.33 |
| capture_frames_dropped_total | 685.00 | 664.00 | 692.00 | 212.33 |
| destination.1.bytes_sent_total | 757379.00 | 675659.00 | 832386.00 | 6144593496.33 |
| destination.1.dropped_frames_total | 13.00 | 12.00 | 13.00 | 0.33 |
| destination.1.reconnects_total | 0.00 | 0.00 | 0.00 | 0.00 |
| destination.1.upload_kbps_measured | 215.69 | 192.31 | 230.46 | 370.15 |
| destination.1.video_frames_sent_measured | 42.00 | 37.00 | 63.00 | 190.33 |
| destinations_live_at_measure_start | 1.00 | 1.00 | 1.00 | 0.00 |
| encode_feed.frames | 42.00 | 37.00 | 63.00 | 190.33 |
| encode_feed.interval_ms.count | 41.00 | 36.00 | 62.00 | 190.33 |
| encode_feed.interval_ms.max | 785.85 | 768.84 | 828.80 | 954.81 |
| encode_feed.interval_ms.mean | 480.54 | 318.00 | 538.54 | 13070.15 |
| encode_feed.interval_ms.min | 241.45 | 132.28 | 279.60 | 5845.69 |
| encode_feed.interval_ms.p50 | 490.65 | 320.41 | 520.20 | 11628.12 |
| encode_feed.interval_ms.p95 | 666.47 | 502.37 | 711.61 | 12124.74 |
| encode_feed.interval_ms.p99 | 785.85 | 768.84 | 828.80 | 954.81 |
| encode_feed.interval_ms.std_dev | 114.51 | 109.13 | 122.92 | 48.30 |
| encode_feed.interval_ms.variance | 13111.54 | 11909.23 | 15108.85 | 2612049.94 |
| encode_feed.per_second | 2.10 | 1.85 | 3.15 | 0.48 |
| encode_feed.took_ms.count | 42.00 | 37.00 | 63.00 | 190.33 |
| encode_feed.took_ms.max | 34.47 | 25.91 | 38.51 | 41.34 |
| encode_feed.took_ms.mean | 21.73 | 19.92 | 24.38 | 5.03 |
| encode_feed.took_ms.min | 15.56 | 2.31 | 17.96 | 70.99 |
| encode_feed.took_ms.p50 | 20.74 | 19.92 | 24.58 | 6.18 |
| encode_feed.took_ms.p95 | 30.00 | 24.85 | 34.05 | 21.28 |
| encode_feed.took_ms.p99 | 34.47 | 25.91 | 38.51 | 41.34 |
| encode_feed.took_ms.std_dev | 4.36 | 3.38 | 4.45 | 0.36 |
| encode_feed.took_ms.variance | 19.02 | 11.41 | 19.84 | 21.62 |
| encode_latency.frames | 42.00 | 37.00 | 63.00 | 190.33 |
| encode_latency.interval_ms.count | 41.00 | 36.00 | 62.00 | 190.33 |
| encode_latency.interval_ms.max | 785.85 | 768.84 | 828.80 | 954.81 |
| encode_latency.interval_ms.mean | 480.54 | 318.00 | 538.54 | 13070.15 |
| encode_latency.interval_ms.min | 241.45 | 132.28 | 279.60 | 5845.69 |
| encode_latency.interval_ms.p50 | 490.65 | 320.41 | 520.20 | 11628.12 |
| encode_latency.interval_ms.p95 | 666.47 | 502.37 | 711.61 | 12124.74 |
| encode_latency.interval_ms.p99 | 785.85 | 768.84 | 828.80 | 954.81 |
| encode_latency.interval_ms.std_dev | 114.51 | 109.13 | 122.92 | 48.30 |
| encode_latency.interval_ms.variance | 13111.54 | 11909.23 | 15108.85 | 2612049.94 |
| encode_latency.per_second | 2.10 | 1.85 | 3.15 | 0.48 |
| encode_latency.took_ms.count | 42.00 | 37.00 | 63.00 | 190.33 |
| encode_latency.took_ms.max | 11524.94 | 10696.37 | 11713.50 | 292776.30 |
| encode_latency.took_ms.mean | 7238.84 | 4860.71 | 7976.67 | 2651523.59 |
| encode_latency.took_ms.min | 5332.86 | 3535.03 | 6854.33 | 2760815.82 |
| encode_latency.took_ms.p50 | 6952.71 | 4149.04 | 7761.15 | 3593586.54 |
| encode_latency.took_ms.p95 | 10478.44 | 6583.39 | 11220.06 | 6203340.02 |
| encode_latency.took_ms.p99 | 11524.94 | 10696.37 | 11713.50 | 292776.30 |
| encode_latency.took_ms.std_dev | 1341.32 | 1063.61 | 1548.22 | 59130.02 |
| encode_latency.took_ms.variance | 1799147.44 | 1131263.92 | 2396986.83 | 400922471681.23 |
| frame_rate | 30.00 | 30.00 | 30.00 | 0.00 |
| upload_kbps_all_destinations | 215.69 | 192.31 | 230.46 | 370.15 |

### `multistream-rav1e-720p30-3`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 92.19 | 101.58 | 107.87 | 89.36 | 10.60 | 84.35–93.14 | 20.44 |
| process_cpu_percent_of_machine | 5.76 | 6.35 | 6.74 | 5.58 | 0.66 | 5.27–5.82 | 0.08 |
| system_cpu_percent_of_machine | 99.62 | 100.00 | 100.00 | 91.55 | 13.46 | 80.11–99.72 | 104.06 |
| working_set_mib | 174.32 | 176.43 | 179.39 | 172.78 | 6.76 | 171.33–173.96 | 1.79 |
| private_mib | 165.48 | 168.14 | 170.21 | 164.22 | 6.44 | 162.68–165.15 | 1.80 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.78 | 26.15 | 27.26 | 16.53 | 5.52 | 15.98–17.40 | 0.57 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -1.84 to 25.45 MiB (median 1.61).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| canvas_frames.frames | 40.00 | 36.00 | 44.00 | 16.00 |
| canvas_frames.interval_ms.count | 39.00 | 35.00 | 43.00 | 16.00 |
| canvas_frames.interval_ms.max | 743.09 | 730.39 | 785.50 | 832.69 |
| canvas_frames.interval_ms.mean | 498.73 | 448.04 | 553.48 | 2780.86 |
| canvas_frames.interval_ms.min | 262.61 | 234.68 | 281.41 | 552.92 |
| canvas_frames.interval_ms.p50 | 498.19 | 410.44 | 544.18 | 4617.03 |
| canvas_frames.interval_ms.p95 | 723.25 | 681.77 | 741.42 | 934.61 |
| canvas_frames.interval_ms.p99 | 743.09 | 730.39 | 785.50 | 832.69 |
| canvas_frames.interval_ms.std_dev | 111.54 | 108.58 | 139.23 | 285.87 |
| canvas_frames.interval_ms.variance | 12440.12 | 11789.90 | 19385.34 | 17724924.51 |
| canvas_frames.per_second | 2.00 | 1.80 | 2.20 | 0.04 |
| canvas_frames.took_ms.count | 40.00 | 36.00 | 44.00 | 16.00 |
| canvas_frames.took_ms.max | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.mean | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.min | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p50 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p95 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p99 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.std_dev | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.variance | 0.00 | 0.00 | 0.00 | 0.00 |
| capture_frames_delivered_total | 77.00 | 71.00 | 82.00 | 30.33 |
| capture_frames_dropped_total | 688.00 | 686.00 | 689.00 | 2.33 |
| destination.1.bytes_sent_total | 841905.00 | 612150.00 | 888362.00 | 21873113636.33 |
| destination.1.dropped_frames_total | 11.00 | 11.00 | 12.00 | 0.33 |
| destination.1.reconnects_total | 0.00 | 0.00 | 0.00 | 0.00 |
| destination.1.upload_kbps_measured | 202.53 | 174.27 | 224.59 | 636.15 |
| destination.1.video_frames_sent_measured | 40.00 | 36.00 | 44.00 | 16.00 |
| destination.2.bytes_sent_total | 853239.00 | 603469.00 | 888362.00 | 24130449913.00 |
| destination.2.dropped_frames_total | 11.00 | 10.00 | 13.00 | 2.33 |
| destination.2.reconnects_total | 0.00 | 0.00 | 0.00 | 0.00 |
| destination.2.upload_kbps_measured | 202.53 | 174.27 | 224.59 | 636.15 |
| destination.2.video_frames_sent_measured | 40.00 | 36.00 | 44.00 | 16.00 |
| destination.3.bytes_sent_total | 841905.00 | 603469.00 | 874829.00 | 21928660912.00 |
| destination.3.dropped_frames_total | 12.00 | 11.00 | 13.00 | 1.00 |
| destination.3.reconnects_total | 0.00 | 0.00 | 0.00 | 0.00 |
| destination.3.upload_kbps_measured | 202.53 | 174.27 | 224.59 | 636.15 |
| destination.3.video_frames_sent_measured | 40.00 | 36.00 | 44.00 | 16.00 |
| destinations_live_at_measure_start | 3.00 | 3.00 | 3.00 | 0.00 |
| encode_feed.frames | 40.00 | 36.00 | 44.00 | 16.00 |
| encode_feed.interval_ms.count | 39.00 | 35.00 | 43.00 | 16.00 |
| encode_feed.interval_ms.max | 743.08 | 730.39 | 785.50 | 832.69 |
| encode_feed.interval_ms.mean | 498.73 | 448.03 | 553.48 | 2781.36 |
| encode_feed.interval_ms.min | 262.61 | 234.67 | 281.41 | 553.06 |
| encode_feed.interval_ms.p50 | 498.19 | 410.44 | 543.52 | 4577.36 |
| encode_feed.interval_ms.p95 | 723.25 | 681.75 | 741.02 | 924.98 |
| encode_feed.interval_ms.p99 | 743.08 | 730.39 | 785.50 | 832.69 |
| encode_feed.interval_ms.std_dev | 111.54 | 108.58 | 139.22 | 285.72 |
| encode_feed.interval_ms.variance | 12440.94 | 11789.60 | 19383.47 | 17714952.82 |
| encode_feed.per_second | 2.00 | 1.80 | 2.20 | 0.04 |
| encode_feed.took_ms.count | 40.00 | 36.00 | 44.00 | 16.00 |
| encode_feed.took_ms.max | 45.97 | 35.07 | 52.15 | 74.75 |
| encode_feed.took_ms.mean | 22.67 | 21.38 | 27.45 | 10.21 |
| encode_feed.took_ms.min | 17.13 | 13.00 | 18.60 | 8.44 |
| encode_feed.took_ms.p50 | 21.70 | 19.61 | 24.54 | 6.11 |
| encode_feed.took_ms.p95 | 33.92 | 29.26 | 45.44 | 69.39 |
| encode_feed.took_ms.p99 | 45.97 | 35.07 | 52.15 | 74.75 |
| encode_feed.took_ms.std_dev | 6.73 | 3.66 | 7.80 | 4.62 |
| encode_feed.took_ms.variance | 45.35 | 13.40 | 60.83 | 584.94 |
| encode_latency.frames | 40.00 | 36.00 | 44.00 | 16.00 |
| encode_latency.interval_ms.count | 39.00 | 35.00 | 43.00 | 16.00 |
| encode_latency.interval_ms.max | 743.08 | 730.39 | 785.50 | 832.69 |
| encode_latency.interval_ms.mean | 498.73 | 448.03 | 553.48 | 2781.36 |
| encode_latency.interval_ms.min | 262.61 | 234.67 | 281.41 | 553.06 |
| encode_latency.interval_ms.p50 | 498.19 | 410.44 | 543.52 | 4577.36 |
| encode_latency.interval_ms.p95 | 723.25 | 681.75 | 741.02 | 924.98 |
| encode_latency.interval_ms.p99 | 743.08 | 730.39 | 785.50 | 832.69 |
| encode_latency.interval_ms.std_dev | 111.54 | 108.58 | 139.22 | 285.72 |
| encode_latency.interval_ms.variance | 12440.94 | 11789.60 | 19383.47 | 17714952.82 |
| encode_latency.per_second | 2.00 | 1.80 | 2.20 | 0.04 |
| encode_latency.took_ms.count | 40.00 | 36.00 | 44.00 | 16.00 |
| encode_latency.took_ms.max | 15407.15 | 14287.19 | 15620.99 | 513180.16 |
| encode_latency.took_ms.mean | 7742.74 | 7377.69 | 8305.47 | 218453.72 |
| encode_latency.took_ms.min | 6205.58 | 4865.91 | 7223.87 | 1398597.65 |
| encode_latency.took_ms.p50 | 7249.86 | 6423.48 | 7888.35 | 539405.18 |
| encode_latency.took_ms.p95 | 14038.17 | 13607.02 | 14885.18 | 422835.62 |
| encode_latency.took_ms.p99 | 15407.15 | 14287.19 | 15620.99 | 513180.16 |
| encode_latency.took_ms.std_dev | 2220.85 | 1686.06 | 2561.16 | 194599.42 |
| encode_latency.took_ms.variance | 4932160.53 | 2842801.65 | 6559518.00 | 3471282228135.90 |
| frame_rate | 30.00 | 30.00 | 30.00 | 0.00 |
| upload_kbps_all_destinations | 607.59 | 522.81 | 673.76 | 5725.39 |

### `record-and-live-rav1e-720p30`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 70.91 | 87.84 | 96.84 | 68.09 | 13.34 | 61.52–71.50 | 32.34 |
| process_cpu_percent_of_machine | 4.43 | 5.49 | 6.05 | 4.26 | 0.83 | 3.85–4.47 | 0.13 |
| system_cpu_percent_of_machine | 100.00 | 100.00 | 100.00 | 99.60 | 1.80 | 99.02–100.00 | 0.27 |
| working_set_mib | 172.84 | 175.78 | 177.26 | 171.17 | 6.67 | 170.30–171.63 | 0.57 |
| private_mib | 163.89 | 167.49 | 169.32 | 162.21 | 6.61 | 161.41–162.66 | 0.49 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 12.37 | 25.64 | 26.60 | 12.40 | 7.35 | 9.10–14.54 | 8.49 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -0.59 to 1.84 MiB (median 1.84).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| canvas_frames.frames | 27.00 | 26.00 | 30.00 | 4.33 |
| canvas_frames.interval_ms.count | 26.00 | 25.00 | 29.00 | 4.33 |
| canvas_frames.interval_ms.max | 992.93 | 977.42 | 1441.77 | 69551.54 |
| canvas_frames.interval_ms.mean | 751.46 | 672.43 | 762.27 | 2405.26 |
| canvas_frames.interval_ms.min | 303.76 | 249.73 | 332.91 | 1781.37 |
| canvas_frames.interval_ms.p50 | 710.54 | 708.07 | 775.10 | 1444.52 |
| canvas_frames.interval_ms.p95 | 989.87 | 911.07 | 1084.35 | 7527.05 |
| canvas_frames.interval_ms.p99 | 992.93 | 977.42 | 1441.77 | 69551.54 |
| canvas_frames.interval_ms.std_dev | 193.88 | 175.74 | 234.63 | 909.56 |
| canvas_frames.interval_ms.variance | 37588.88 | 30883.64 | 55049.51 | 155637245.96 |
| canvas_frames.per_second | 1.35 | 1.30 | 1.50 | 0.01 |
| canvas_frames.took_ms.count | 27.00 | 26.00 | 30.00 | 4.33 |
| canvas_frames.took_ms.max | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.mean | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.min | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p50 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p95 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.p99 | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.std_dev | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_frames.took_ms.variance | 0.00 | 0.00 | 0.00 | 0.00 |
| capture_frames_delivered_total | 63.00 | 59.00 | 64.00 | 7.00 |
| capture_frames_dropped_total | 702.00 | 693.00 | 703.00 | 30.33 |
| destination.1.bytes_sent_total | 477396.00 | 455091.00 | 582131.00 | 4601015808.33 |
| destination.1.dropped_frames_total | 13.00 | 13.00 | 13.00 | 0.00 |
| destination.1.reconnects_total | 0.00 | 0.00 | 0.00 | 0.00 |
| destination.1.upload_kbps_measured | 134.10 | 131.43 | 150.16 | 102.60 |
| destination.1.video_frames_sent_measured | 26.00 | 21.00 | 27.00 | 10.33 |
| destinations_live_at_measure_start | 1.00 | 1.00 | 1.00 | 0.00 |
| encode_feed.frames | 27.00 | 26.00 | 30.00 | 4.33 |
| encode_feed.interval_ms.count | 26.00 | 25.00 | 29.00 | 4.33 |
| encode_feed.interval_ms.max | 992.93 | 977.42 | 1441.77 | 69552.47 |
| encode_feed.interval_ms.mean | 751.46 | 672.43 | 762.27 | 2405.29 |
| encode_feed.interval_ms.min | 303.77 | 250.46 | 332.93 | 1748.91 |
| encode_feed.interval_ms.p50 | 710.56 | 708.07 | 774.36 | 1411.84 |
| encode_feed.interval_ms.p95 | 989.87 | 911.07 | 1084.37 | 7528.56 |
| encode_feed.interval_ms.p99 | 992.93 | 977.42 | 1441.77 | 69552.47 |
| encode_feed.interval_ms.std_dev | 193.78 | 175.74 | 234.61 | 909.80 |
| encode_feed.interval_ms.variance | 37551.82 | 30883.05 | 55042.00 | 155672370.97 |
| encode_feed.per_second | 1.35 | 1.30 | 1.50 | 0.01 |
| encode_feed.took_ms.count | 27.00 | 26.00 | 30.00 | 4.33 |
| encode_feed.took_ms.max | 73.31 | 62.79 | 82.55 | 97.74 |
| encode_feed.took_ms.mean | 35.39 | 33.55 | 40.18 | 11.72 |
| encode_feed.took_ms.min | 20.23 | 13.31 | 21.23 | 18.61 |
| encode_feed.took_ms.p50 | 29.63 | 28.12 | 31.66 | 3.15 |
| encode_feed.took_ms.p95 | 61.76 | 59.12 | 80.78 | 139.68 |
| encode_feed.took_ms.p99 | 73.31 | 62.79 | 82.55 | 97.74 |
| encode_feed.took_ms.std_dev | 13.80 | 13.69 | 19.37 | 10.57 |
| encode_feed.took_ms.variance | 190.36 | 187.40 | 375.35 | 11592.79 |
| encode_latency.frames | 27.00 | 26.00 | 30.00 | 4.33 |
| encode_latency.interval_ms.count | 26.00 | 25.00 | 29.00 | 4.33 |
| encode_latency.interval_ms.max | 992.93 | 977.42 | 1441.77 | 69552.47 |
| encode_latency.interval_ms.mean | 751.46 | 672.43 | 762.27 | 2405.29 |
| encode_latency.interval_ms.min | 303.77 | 250.46 | 332.93 | 1748.91 |
| encode_latency.interval_ms.p50 | 710.56 | 708.07 | 774.36 | 1411.84 |
| encode_latency.interval_ms.p95 | 989.87 | 911.07 | 1084.37 | 7528.56 |
| encode_latency.interval_ms.p99 | 992.93 | 977.42 | 1441.77 | 69552.47 |
| encode_latency.interval_ms.std_dev | 193.78 | 175.74 | 234.61 | 909.80 |
| encode_latency.interval_ms.variance | 37551.82 | 30883.05 | 55042.00 | 155672370.97 |
| encode_latency.per_second | 1.35 | 1.30 | 1.50 | 0.01 |
| encode_latency.took_ms.count | 27.00 | 26.00 | 30.00 | 4.33 |
| encode_latency.took_ms.max | 18089.73 | 15373.75 | 20391.00 | 6307537.73 |
| encode_latency.took_ms.mean | 11302.65 | 10766.46 | 11309.78 | 97121.97 |
| encode_latency.took_ms.min | 9412.84 | 9080.58 | 9617.90 | 73528.58 |
| encode_latency.took_ms.p50 | 10758.73 | 9695.57 | 11074.98 | 522181.01 |
| encode_latency.took_ms.p95 | 17325.60 | 14630.16 | 19654.43 | 6322028.45 |
| encode_latency.took_ms.p99 | 18089.73 | 15373.75 | 20391.00 | 6307537.73 |
| encode_latency.took_ms.std_dev | 2277.59 | 1366.07 | 3061.47 | 719949.45 |
| encode_latency.took_ms.variance | 5187435.27 | 1866150.86 | 9372579.77 | 14148806586688.75 |
| frame_rate | 30.00 | 30.00 | 30.00 | 0.00 |
| recording.bytes_written | 460663.00 | 369635.00 | 461726.00 | 2794663172.33 |
| recording.packets_sent | 38.00 | 35.00 | 40.00 | 6.33 |
| recording.packets_written | 38.00 | 35.00 | 40.00 | 6.33 |
| recording.write_kbps_measured | 149.97 | 131.24 | 168.78 | 352.28 |
| upload_kbps_all_destinations | 134.10 | 131.43 | 150.16 | 102.60 |
