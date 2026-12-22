OS: Microsoft Windows [version 10.0.26300.10251] | CPU: AMD Ryzen 7 7800X3D 8-Core Processor (16 logical) | GPU: NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140), AMD Radeon(TM) Graphics (driver 32.0.21045.11001), NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140) | app 0.0.0 at ef948d484b (release, tracked changes: true) | rustc 1.100.1 (20ddd0171 2026-11-25)

5 trials per scenario, each a new process: 5 s warm-up, then 30 s measured, a sample every 1000 ms.

### `idle`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 0.00 | 0.00 | 1.56 | 0.07 | 0.33 | 0.00–0.16 | 0.00 |
| process_cpu_percent_of_machine | 0.00 | 0.00 | 0.10 | 0.00 | 0.02 | 0.00–0.01 | 0.00 |
| system_cpu_percent_of_machine | 75.78 | 100.00 | 100.00 | 73.77 | 19.45 | 49.72–82.76 | 189.99 |
| working_set_mib | 21.03 | 21.10 | 21.10 | 21.04 | 0.04 | 21.01–21.06 | 0.00 |
| private_mib | 9.14 | 9.40 | 9.43 | 9.18 | 0.12 | 9.10–9.25 | 0.00 |

Working set growth over the measured window, per trial: 0.08 to 0.11 MiB (median 0.09).

### `preview-cpu`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 18.75 | 28.10 | 31.09 | 19.69 | 4.17 | 17.71–21.55 | 2.50 |
| process_cpu_percent_of_machine | 1.17 | 1.76 | 1.94 | 1.23 | 0.26 | 1.11–1.35 | 0.01 |
| system_cpu_percent_of_machine | 97.36 | 100.00 | 100.00 | 83.06 | 24.52 | 50.38–98.68 | 457.83 |
| working_set_mib | 54.05 | 55.87 | 55.92 | 54.42 | 0.72 | 54.31–54.67 | 0.02 |
| private_mib | 42.13 | 43.91 | 43.98 | 42.57 | 0.74 | 42.38–42.85 | 0.04 |

Working set growth over the measured window, per trial: -0.72 to 1.91 MiB (median 0.20).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| frames_published_total | 1024.00 | 972.00 | 1065.00 | 1133.20 |
| render_latency_metric.count | 859.00 | 815.00 | 900.00 | 946.70 |
| render_latency_metric.max_ms | 38.60 | 12.69 | 43.63 | 167.27 |
| render_latency_metric.mean_ms | 8.09 | 5.83 | 9.01 | 1.74 |
| render_latency_metric.p50_ms | 8.00 | 6.00 | 8.00 | 0.80 |
| render_latency_metric.p95_ms | 14.00 | 8.00 | 16.00 | 11.20 |
| render_latency_metric.p99_ms | 25.00 | 10.00 | 33.00 | 71.30 |
| render_ms.max | 38.60 | 12.69 | 43.63 | 167.27 |
| render_ms.mean | 8.09 | 5.83 | 9.01 | 1.74 |
| render_ms.p50 | 7.20 | 5.65 | 7.95 | 0.86 |
| render_ms.p95 | 12.66 | 7.19 | 15.60 | 11.26 |
| render_ms.p99 | 20.79 | 8.32 | 28.85 | 54.04 |
| renders | 859.00 | 815.00 | 900.00 | 946.70 |
| renders_per_second | 28.63 | 27.17 | 30.00 | 1.05 |

### `record-rav1e-720p30`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 83.65 | 103.32 | 107.78 | 80.21 | 19.71 | 50.81–93.00 | 309.30 |
| process_cpu_percent_of_machine | 5.23 | 6.46 | 6.74 | 5.01 | 1.23 | 3.18–5.81 | 1.21 |
| system_cpu_percent_of_machine | 100.00 | 100.00 | 100.00 | 94.55 | 11.93 | 86.96–100.00 | 30.67 |
| working_set_mib | 200.46 | 203.91 | 205.72 | 200.71 | 2.41 | 200.27–201.32 | 0.19 |
| private_mib | 191.05 | 194.64 | 197.93 | 191.21 | 2.43 | 190.71–191.76 | 0.18 |

Working set growth over the measured window, per trial: -0.75 to 5.15 MiB (median 0.87).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 244.50 | 155.66 | 255.90 | 1816.93 |
| bytes_written | 1083850.00 | 692969.00 | 1136763.00 | 35608807453.30 |
| canvas_frames_presented | 98.00 | 60.00 | 107.00 | 405.30 |
| canvas_repeats | 2.00 | 0.00 | 5.00 | 5.20 |
| canvas_slots_skipped | 954.00 | 944.00 | 983.00 | 221.70 |
| capture_frames_delivered | 99.00 | 64.00 | 107.00 | 331.30 |
| capture_frames_dropped | 965.00 | 959.00 | 997.00 | 255.20 |
| encode_latency.count | 100.00 | 64.00 | 107.00 | 330.70 |
| encode_latency.max_ms | 12277.64 | 10311.51 | 17241.67 | 7721435.37 |
| encode_latency.mean_ms | 6120.94 | 5902.73 | 10832.36 | 4365279.36 |
| encode_latency.p50_ms | 12277.64 | 10311.51 | 17241.67 | 7721435.37 |
| encode_latency.p95_ms | 12277.64 | 10311.51 | 17241.67 | 7721435.37 |
| encode_latency.p99_ms | 12277.64 | 10311.51 | 17241.67 | 7721435.37 |
| frames_encoded | 100.00 | 64.00 | 107.00 | 330.70 |
| frames_lost | 1921.00 | 1910.00 | 1980.00 | 780.50 |
| frames_over_budget | 90.00 | 52.00 | 94.00 | 318.20 |
| recorded_seconds | 35.54 | 35.46 | 35.62 | 0.00 |
| samples_written | 100.00 | 64.00 | 107.00 | 330.70 |
