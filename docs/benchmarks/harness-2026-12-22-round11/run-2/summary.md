OS: Microsoft Windows [version 10.0.26300.10251] | CPU: AMD Ryzen 7 7800X3D 8-Core Processor (16 logical) | GPU: NVIDIA GeForce RTX 3090 Ti (driver 32.0.16.2140, 2 DXGI entries), AMD Radeon(TM) Graphics (driver 32.0.21045.11001, 1 DXGI entries) | app 0.0.0 at 5c9535a25f (release, tracked changes: true) | rustc 1.100.1 (20ddd0171 2026-11-25)

3 trials per scenario, each a new process: 5 s warm-up, then 20 s measured, a sample every 1000 ms.

### `audio-engine-8-tracks`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 3.13 | 9.43 | 15.62 | 4.37 | 3.43 | 3.81–5.39 | 0.78 |
| process_cpu_percent_of_machine | 0.20 | 0.59 | 0.98 | 0.27 | 0.21 | 0.24–0.34 | 0.00 |
| system_cpu_percent_of_machine | 96.48 | 100.00 | 100.00 | 92.60 | 10.44 | 87.73–97.50 | 23.90 |
| working_set_mib | 31.63 | 31.81 | 31.86 | 31.64 | 0.09 | 31.58–31.73 | 0.01 |
| private_mib | 21.55 | 21.75 | 21.75 | 21.58 | 0.13 | 21.43–21.75 | 0.03 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 16.13 | 27.00 | 27.57 | 17.05 | 6.43 | 16.42–17.83 | 0.52 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 0.15 to 0.27 MiB (median 0.23).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| blocks | 2054.00 | 2051.00 | 2054.00 | 3.00 |
| devices | 4.00 | 4.00 | 4.00 | 0.00 |
| engine_latency_ms | 30.00 | 30.00 | 30.00 | 0.00 |
| late_blocks | 75.00 | 66.00 | 85.00 | 90.33 |
| max_late_us_total | 36720.00 | 31092.00 | 49262.00 | 86520841.33 |
| source_underrun_blocks | 12.00 | 11.00 | 13.00 | 1.00 |
| tap_frames_read_total | 20424.00 | 20408.00 | 20432.00 | 149.33 |
| tap_overflow_blocks | 0.00 | 0.00 | 0.00 | 0.00 |
| tracks | 8.00 | 8.00 | 8.00 | 0.00 |

### `record-rav1e-720p30`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 87.36 | 104.71 | 107.80 | 88.33 | 10.20 | 83.75–95.71 | 41.63 |
| process_cpu_percent_of_machine | 5.46 | 6.54 | 6.74 | 5.52 | 0.64 | 5.23–5.98 | 0.16 |
| system_cpu_percent_of_machine | 96.07 | 100.00 | 100.00 | 83.02 | 28.31 | 69.31–98.53 | 216.01 |
| working_set_mib | 200.02 | 201.59 | 206.58 | 200.24 | 1.08 | 200.12–200.45 | 0.03 |
| private_mib | 191.23 | 192.73 | 197.61 | 191.35 | 1.15 | 191.19–191.64 | 0.06 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.82 | 28.06 | 30.46 | 17.56 | 6.57 | 16.27–18.61 | 1.42 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 0.92 to 4.55 MiB (median 1.33).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 254.37 | 227.48 | 288.84 | 945.93 |
| bytes_written | 812023.00 | 725151.00 | 920458.00 | 9574952976.33 |
| canvas_convert.frames | 45.00 | 36.00 | 53.00 | 72.33 |
| canvas_convert.interval_ms.max | 805.49 | 797.51 | 1002.90 | 13536.81 |
| canvas_convert.interval_ms.mean | 440.50 | 371.96 | 556.34 | 8685.66 |
| canvas_convert.interval_ms.p50 | 456.33 | 336.48 | 551.31 | 11589.39 |
| canvas_convert.interval_ms.p95 | 705.64 | 696.86 | 769.72 | 1581.82 |
| canvas_convert.interval_ms.p99 | 805.49 | 797.51 | 1002.90 | 13536.81 |
| canvas_convert.per_second | 2.25 | 1.80 | 2.65 | 0.18 |
| canvas_convert.took_ms.max | 10.51 | 10.19 | 10.90 | 0.12 |
| canvas_convert.took_ms.mean | 8.13 | 7.82 | 9.32 | 0.63 |
| canvas_convert.took_ms.p50 | 8.64 | 8.63 | 9.26 | 0.13 |
| canvas_convert.took_ms.p95 | 10.25 | 9.85 | 10.38 | 0.08 |
| canvas_convert.took_ms.p99 | 10.51 | 10.19 | 10.90 | 0.12 |
| canvas_frames_presented | 74.00 | 67.00 | 81.00 | 49.00 |
| canvas_repeats | 1.00 | 0.00 | 3.00 | 2.33 |
| canvas_slots_skipped | 676.00 | 676.00 | 695.00 | 120.33 |
| capture_frames_delivered | 74.00 | 67.00 | 84.00 | 73.00 |
| capture_frames_dropped | 691.00 | 680.00 | 698.00 | 82.33 |
| encode_feed.frames | 45.00 | 36.00 | 53.00 | 72.33 |
| encode_feed.interval_ms.max | 805.50 | 797.51 | 1002.44 | 13474.98 |
| encode_feed.interval_ms.mean | 440.50 | 371.96 | 556.34 | 8685.66 |
| encode_feed.interval_ms.p50 | 456.33 | 336.48 | 551.31 | 11589.47 |
| encode_feed.interval_ms.p95 | 705.80 | 697.26 | 769.72 | 1568.17 |
| encode_feed.interval_ms.p99 | 805.50 | 797.51 | 1002.44 | 13474.98 |
| encode_feed.per_second | 2.25 | 1.80 | 2.65 | 0.18 |
| encode_feed.took_ms.max | 35.13 | 32.63 | 61.80 | 261.35 |
| encode_feed.took_ms.mean | 19.82 | 18.21 | 23.46 | 7.23 |
| encode_feed.took_ms.p50 | 19.77 | 19.24 | 22.44 | 2.93 |
| encode_feed.took_ms.p95 | 32.32 | 27.17 | 34.81 | 15.19 |
| encode_feed.took_ms.p99 | 35.13 | 32.63 | 61.80 | 261.35 |
| encode_latency.count | 75.00 | 67.00 | 84.00 | 72.33 |
| encode_latency.max_ms | 14662.70 | 8856.76 | 17047.75 | 17748267.97 |
| encode_latency.mean_ms | 7055.23 | 5298.75 | 8306.56 | 2282981.25 |
| encode_latency.p50_ms | 14662.70 | 8856.76 | 17047.75 | 17748267.97 |
| encode_latency.p95_ms | 14662.70 | 8856.76 | 17047.75 | 17748267.97 |
| encode_latency.p99_ms | 14662.70 | 8856.76 | 17047.75 | 17748267.97 |
| encode_latency_exact.frames | 45.00 | 36.00 | 53.00 | 72.33 |
| encode_latency_exact.interval_ms.max | 805.50 | 797.51 | 1002.44 | 13474.98 |
| encode_latency_exact.interval_ms.mean | 440.50 | 371.96 | 556.34 | 8685.66 |
| encode_latency_exact.interval_ms.p50 | 456.33 | 336.48 | 551.31 | 11589.47 |
| encode_latency_exact.interval_ms.p95 | 705.80 | 697.26 | 769.72 | 1568.17 |
| encode_latency_exact.interval_ms.p99 | 805.50 | 797.51 | 1002.44 | 13474.98 |
| encode_latency_exact.per_second | 2.25 | 1.80 | 2.65 | 0.18 |
| encode_latency_exact.took_ms.max | 14662.70 | 8856.76 | 17047.74 | 17748259.76 |
| encode_latency_exact.took_ms.mean | 6765.59 | 5308.51 | 8608.49 | 2734868.46 |
| encode_latency_exact.took_ms.p50 | 6861.19 | 5278.72 | 7952.69 | 1807605.74 |
| encode_latency_exact.took_ms.p95 | 13821.67 | 7961.22 | 16351.01 | 18521850.90 |
| encode_latency_exact.took_ms.p99 | 14662.70 | 8856.76 | 17047.74 | 17748259.76 |
| frame_rate | 30.00 | 30.00 | 30.00 | 0.00 |
| frames_encoded | 75.00 | 67.00 | 84.00 | 72.33 |
| frames_lost | 1367.00 | 1356.00 | 1393.00 | 361.00 |
| frames_over_budget | 63.00 | 55.00 | 71.00 | 64.00 |
| recorded_seconds | 25.50 | 25.49 | 25.54 | 0.00 |
| samples_written | 75.00 | 67.00 | 84.00 | 72.33 |

### `record-rav1e-1080p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 84.35 | 95.35 | 106.24 | 82.54 | 12.68 | 73.63–90.20 | 69.82 |
| process_cpu_percent_of_machine | 5.27 | 5.96 | 6.64 | 5.16 | 0.79 | 4.60–5.64 | 0.27 |
| system_cpu_percent_of_machine | 100.00 | 100.00 | 100.00 | 95.34 | 12.95 | 88.23–99.98 | 39.10 |
| working_set_mib | 365.59 | 370.70 | 371.74 | 344.61 | 30.99 | 337.27–350.32 | 44.62 |
| private_mib | 356.82 | 361.33 | 363.95 | 335.47 | 31.62 | 327.80–341.40 | 48.45 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 13.98 | 26.48 | 28.74 | 14.57 | 6.82 | 12.21–17.08 | 5.95 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 81.79 to 84.46 MiB (median 84.43).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 125.04 | 115.16 | 160.12 | 558.31 |
| bytes_written | 399516.00 | 367233.00 | 510273.00 | 5628291123.00 |
| canvas_convert.frames | 15.00 | 14.00 | 20.00 | 10.33 |
| canvas_convert.interval_ms.max | 2178.62 | 1907.16 | 3923.14 | 1196864.38 |
| canvas_convert.interval_ms.mean | 1159.55 | 896.54 | 1159.84 | 23082.72 |
| canvas_convert.interval_ms.p50 | 951.87 | 804.38 | 985.92 | 9311.76 |
| canvas_convert.interval_ms.p95 | 2178.62 | 1907.16 | 3923.14 | 1196864.38 |
| canvas_convert.interval_ms.p99 | 2178.62 | 1907.16 | 3923.14 | 1196864.38 |
| canvas_convert.per_second | 0.75 | 0.70 | 1.00 | 0.03 |
| canvas_convert.took_ms.max | 23.04 | 22.82 | 23.93 | 0.34 |
| canvas_convert.took_ms.mean | 20.87 | 19.19 | 21.15 | 1.12 |
| canvas_convert.took_ms.p50 | 20.88 | 19.73 | 21.14 | 0.56 |
| canvas_convert.took_ms.p95 | 22.82 | 21.85 | 23.93 | 1.08 |
| canvas_convert.took_ms.p99 | 23.04 | 22.82 | 23.93 | 0.34 |
| canvas_frames_presented | 37.00 | 33.00 | 43.00 | 25.33 |
| canvas_repeats | 2.00 | 1.00 | 5.00 | 4.33 |
| canvas_slots_skipped | 1467.00 | 1458.00 | 1475.00 | 72.33 |
| capture_frames_delivered | 37.00 | 33.00 | 43.00 | 25.33 |
| capture_frames_dropped | 1487.00 | 1481.00 | 1490.00 | 21.00 |
| encode_feed.frames | 15.00 | 14.00 | 20.00 | 10.33 |
| encode_feed.interval_ms.max | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_feed.interval_ms.mean | 1159.40 | 896.54 | 1159.84 | 23069.52 |
| encode_feed.interval_ms.p50 | 951.87 | 804.39 | 985.92 | 9310.72 |
| encode_feed.interval_ms.p95 | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_feed.interval_ms.p99 | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_feed.per_second | 0.75 | 0.70 | 1.00 | 0.03 |
| encode_feed.took_ms.max | 100.53 | 68.11 | 116.91 | 616.88 |
| encode_feed.took_ms.mean | 62.60 | 46.43 | 62.91 | 88.83 |
| encode_feed.took_ms.p50 | 59.11 | 46.59 | 59.61 | 54.43 |
| encode_feed.took_ms.p95 | 100.53 | 61.23 | 116.91 | 818.68 |
| encode_feed.took_ms.p99 | 100.53 | 68.11 | 116.91 | 616.88 |
| encode_latency.count | 39.00 | 38.00 | 44.00 | 10.33 |
| encode_latency.max_ms | 23985.08 | 23775.17 | 28924.63 | 8493357.70 |
| encode_latency.mean_ms | 16101.66 | 15990.53 | 16762.22 | 174033.64 |
| encode_latency.p50_ms | 23985.08 | 23775.17 | 28924.63 | 8493357.70 |
| encode_latency.p95_ms | 23985.08 | 23775.17 | 28924.63 | 8493357.70 |
| encode_latency.p99_ms | 23985.08 | 23775.17 | 28924.63 | 8493357.70 |
| encode_latency_exact.frames | 15.00 | 14.00 | 20.00 | 10.33 |
| encode_latency_exact.interval_ms.max | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_latency_exact.interval_ms.mean | 1159.40 | 896.54 | 1159.84 | 23069.52 |
| encode_latency_exact.interval_ms.p50 | 951.87 | 804.39 | 985.92 | 9310.72 |
| encode_latency_exact.interval_ms.p95 | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_latency_exact.interval_ms.p99 | 2176.47 | 1907.16 | 3929.56 | 1205993.91 |
| encode_latency_exact.per_second | 0.75 | 0.70 | 1.00 | 0.03 |
| encode_latency_exact.took_ms.max | 23985.08 | 23775.17 | 28924.63 | 8493350.73 |
| encode_latency_exact.took_ms.mean | 15491.98 | 15480.98 | 16970.93 | 734562.67 |
| encode_latency_exact.took_ms.p50 | 13344.56 | 13181.84 | 15700.65 | 1987000.19 |
| encode_latency_exact.took_ms.p95 | 23985.08 | 23775.17 | 28335.71 | 6628438.49 |
| encode_latency_exact.took_ms.p99 | 23985.08 | 23775.17 | 28924.63 | 8493350.73 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 39.00 | 38.00 | 44.00 | 10.33 |
| frames_lost | 2956.00 | 2945.00 | 2957.00 | 44.33 |
| frames_over_budget | 35.00 | 34.00 | 40.00 | 10.33 |
| recorded_seconds | 25.51 | 25.50 | 25.56 | 0.00 |
| samples_written | 39.00 | 38.00 | 44.00 | 10.33 |

### `record-rav1e-1440p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 87.25 | 101.68 | 109.40 | 85.64 | 11.71 | 79.63–95.80 | 79.18 |
| process_cpu_percent_of_machine | 5.45 | 6.35 | 6.84 | 5.35 | 0.73 | 4.98–5.99 | 0.31 |
| system_cpu_percent_of_machine | 99.81 | 100.00 | 100.00 | 92.32 | 13.38 | 79.23–99.46 | 131.13 |
| working_set_mib | 507.25 | 615.20 | 616.16 | 539.34 | 54.66 | 525.32–560.58 | 354.97 |
| private_mib | 498.22 | 606.55 | 607.45 | 530.45 | 54.79 | 516.39–551.80 | 358.46 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.67 | 26.91 | 27.64 | 16.66 | 6.71 | 15.72–17.90 | 1.26 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 131.32 to 137.01 MiB (median 132.00).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 134.42 | 118.52 | 164.65 | 549.09 |
| bytes_written | 428375.00 | 390169.00 | 523759.00 | 4734015665.33 |
| canvas_convert.frames | 6.00 | 6.00 | 11.00 | 8.33 |
| canvas_convert.interval_ms.max | 6884.89 | 4229.43 | 8064.77 | 3858907.36 |
| canvas_convert.interval_ms.mean | 2778.55 | 1605.44 | 2889.42 | 506184.10 |
| canvas_convert.interval_ms.p50 | 1186.25 | 1016.99 | 1217.93 | 11671.57 |
| canvas_convert.interval_ms.p95 | 6884.89 | 4229.43 | 8064.77 | 3858907.36 |
| canvas_convert.interval_ms.p99 | 6884.89 | 4229.43 | 8064.77 | 3858907.36 |
| canvas_convert.per_second | 0.30 | 0.30 | 0.55 | 0.02 |
| canvas_convert.took_ms.max | 48.46 | 39.00 | 52.13 | 45.95 |
| canvas_convert.took_ms.mean | 41.17 | 33.88 | 41.26 | 17.94 |
| canvas_convert.took_ms.p50 | 37.26 | 33.77 | 41.57 | 15.27 |
| canvas_convert.took_ms.p95 | 48.46 | 39.00 | 52.13 | 45.95 |
| canvas_convert.took_ms.p99 | 48.46 | 39.00 | 52.13 | 45.95 |
| canvas_frames_presented | 28.00 | 28.00 | 33.00 | 8.33 |
| canvas_repeats | 2.00 | 1.00 | 2.00 | 0.33 |
| canvas_slots_skipped | 1473.00 | 1458.00 | 1535.00 | 1666.33 |
| capture_frames_delivered | 28.00 | 28.00 | 33.00 | 8.33 |
| capture_frames_dropped | 1494.00 | 1296.00 | 1501.00 | 13546.33 |
| encode_feed.frames | 6.00 | 6.00 | 11.00 | 8.33 |
| encode_feed.interval_ms.max | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_feed.interval_ms.mean | 2778.55 | 1605.44 | 2889.43 | 506184.27 |
| encode_feed.interval_ms.p50 | 1186.25 | 1017.17 | 1215.93 | 11496.11 |
| encode_feed.interval_ms.p95 | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_feed.interval_ms.p99 | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_feed.per_second | 0.30 | 0.30 | 0.55 | 0.02 |
| encode_feed.took_ms.max | 132.20 | 105.75 | 135.74 | 268.57 |
| encode_feed.took_ms.mean | 110.69 | 73.91 | 111.28 | 458.19 |
| encode_feed.took_ms.p50 | 103.99 | 69.88 | 112.91 | 515.77 |
| encode_feed.took_ms.p95 | 132.20 | 105.75 | 135.74 | 268.57 |
| encode_feed.took_ms.p99 | 132.20 | 105.75 | 135.74 | 268.57 |
| encode_latency.count | 30.00 | 30.00 | 34.00 | 5.33 |
| encode_latency.max_ms | 39652.48 | 38222.32 | 42626.45 | 5047703.03 |
| encode_latency.mean_ms | 26734.72 | 23134.20 | 28061.69 | 6500789.70 |
| encode_latency.p50_ms | 39652.48 | 38222.32 | 42626.45 | 5047703.03 |
| encode_latency.p95_ms | 39652.48 | 38222.32 | 42626.45 | 5047703.03 |
| encode_latency.p99_ms | 39652.48 | 38222.32 | 42626.45 | 5047703.03 |
| encode_latency_exact.frames | 6.00 | 6.00 | 11.00 | 8.33 |
| encode_latency_exact.interval_ms.max | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_latency_exact.interval_ms.mean | 2778.55 | 1605.44 | 2889.43 | 506184.27 |
| encode_latency_exact.interval_ms.p50 | 1186.25 | 1017.17 | 1215.93 | 11496.11 |
| encode_latency_exact.interval_ms.p95 | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_latency_exact.interval_ms.p99 | 6884.89 | 4229.43 | 8064.77 | 3858904.33 |
| encode_latency_exact.per_second | 0.30 | 0.30 | 0.55 | 0.02 |
| encode_latency_exact.took_ms.max | 39410.86 | 38222.31 | 42626.44 | 5191498.36 |
| encode_latency_exact.took_ms.mean | 32187.92 | 26240.43 | 33227.47 | 14212010.72 |
| encode_latency_exact.took_ms.p50 | 30723.30 | 21879.25 | 31300.59 | 27885333.33 |
| encode_latency_exact.took_ms.p95 | 39410.86 | 38222.31 | 42626.44 | 5191498.36 |
| encode_latency_exact.took_ms.p99 | 39410.86 | 38222.31 | 42626.44 | 5191498.36 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 30.00 | 30.00 | 34.00 | 5.33 |
| frames_lost | 2952.00 | 2831.00 | 2974.00 | 5929.00 |
| frames_over_budget | 26.00 | 26.00 | 30.00 | 5.33 |
| recorded_seconds | 25.50 | 25.45 | 26.34 | 0.25 |
| samples_written | 30.00 | 30.00 | 34.00 | 5.33 |

### `record-rav1e-2160p60`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 82.96 | 95.49 | 101.87 | 74.65 | 20.03 | 48.20–88.75 | 525.44 |
| process_cpu_percent_of_machine | 5.18 | 5.97 | 6.37 | 4.67 | 1.25 | 3.01–5.55 | 2.05 |
| system_cpu_percent_of_machine | 100.00 | 100.00 | 100.00 | 98.78 | 3.34 | 97.33–100.00 | 1.81 |
| working_set_mib | 1016.38 | 1028.80 | 1030.96 | 1013.54 | 7.70 | 1011.55–1016.62 | 7.28 |
| private_mib | 1008.40 | 1020.32 | 1022.73 | 1005.55 | 7.62 | 1003.62–1008.64 | 7.32 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.17 | 27.01 | 28.14 | 15.62 | 6.55 | 15.07–16.16 | 0.30 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -11.69 to 3.26 MiB (median -11.55).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| canvas_convert.frames | 0.00 | 0.00 | 1.00 | 0.33 |
| canvas_convert.per_second | 0.00 | 0.00 | 0.05 | 0.00 |
| canvas_convert.took_ms.max | 181.09 | 181.09 | 181.09 | 0.00 |
| canvas_convert.took_ms.mean | 181.09 | 181.09 | 181.09 | 0.00 |
| canvas_convert.took_ms.p50 | 181.09 | 181.09 | 181.09 | 0.00 |
| canvas_convert.took_ms.p95 | 181.09 | 181.09 | 181.09 | 0.00 |
| canvas_convert.took_ms.p99 | 181.09 | 181.09 | 181.09 | 0.00 |
| canvas_frames_presented | 19.00 | 17.00 | 20.00 | 2.33 |
| canvas_repeats | 4.00 | 3.00 | 6.00 | 2.33 |
| canvas_slots_skipped | 121.00 | 118.00 | 278.00 | 8376.33 |
| capture_frames_delivered | 19.00 | 17.00 | 20.00 | 2.33 |
| capture_frames_dropped | 1487.00 | 1481.00 | 1503.00 | 129.33 |
| encode_feed.frames | 0.00 | 0.00 | 1.00 | 0.33 |
| encode_feed.per_second | 0.00 | 0.00 | 0.05 | 0.00 |
| encode_feed.took_ms.max | 494.21 | 494.21 | 494.21 | 0.00 |
| encode_feed.took_ms.mean | 494.21 | 494.21 | 494.21 | 0.00 |
| encode_feed.took_ms.p50 | 494.21 | 494.21 | 494.21 | 0.00 |
| encode_feed.took_ms.p95 | 494.21 | 494.21 | 494.21 | 0.00 |
| encode_feed.took_ms.p99 | 494.21 | 494.21 | 494.21 | 0.00 |
| encode_latency.count | 23.00 | 23.00 | 23.00 | 0.00 |
| encode_latency.max_ms | 109352.34 | 107919.38 | 121412.50 | 54927573.68 |
| encode_latency.mean_ms | 65738.14 | 64009.17 | 72146.24 | 18377478.87 |
| encode_latency.p50_ms | 109352.34 | 107919.38 | 121412.50 | 54927573.68 |
| encode_latency.p95_ms | 109352.34 | 107919.38 | 121412.50 | 54927573.68 |
| encode_latency.p99_ms | 109352.34 | 107919.38 | 121412.50 | 54927573.68 |
| encode_latency_exact.frames | 0.00 | 0.00 | 1.00 | 0.33 |
| encode_latency_exact.per_second | 0.00 | 0.00 | 0.05 | 0.00 |
| encode_latency_exact.took_ms.max | 107845.01 | 107845.01 | 107845.01 | 0.00 |
| encode_latency_exact.took_ms.mean | 107845.01 | 107845.01 | 107845.01 | 0.00 |
| encode_latency_exact.took_ms.p50 | 107845.01 | 107845.01 | 107845.01 | 0.00 |
| encode_latency_exact.took_ms.p95 | 107845.01 | 107845.01 | 107845.01 | 0.00 |
| encode_latency_exact.took_ms.p99 | 107845.01 | 107845.01 | 107845.01 | 0.00 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 23.00 | 23.00 | 23.00 | 0.00 |
| frames_lost | 1624.00 | 1605.00 | 1759.00 | 7050.33 |
| frames_over_budget | 19.00 | 19.00 | 20.00 | 0.33 |
| recorded_seconds | 25.34 | 25.33 | 25.39 | 0.00 |

### `record-rav1e-mobile`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 96.96 | 104.66 | 107.83 | 94.32 | 8.96 | 89.75–96.96 | 15.78 |
| process_cpu_percent_of_machine | 6.06 | 6.54 | 6.74 | 5.89 | 0.56 | 5.61–6.06 | 0.06 |
| system_cpu_percent_of_machine | 84.57 | 100.00 | 100.00 | 82.65 | 14.38 | 78.61–86.84 | 16.94 |
| working_set_mib | 370.83 | 375.19 | 376.83 | 368.82 | 11.38 | 364.41–371.10 | 14.56 |
| private_mib | 362.37 | 367.96 | 369.17 | 360.22 | 11.93 | 355.86–362.51 | 14.28 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 17.73 | 28.56 | 42.96 | 19.24 | 7.42 | 17.82–20.22 | 1.78 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: -2.06 to 64.52 MiB (median 17.57).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| average_kbps | 349.52 | 243.89 | 354.08 | 3886.84 |
| bytes_written | 1112480.00 | 777203.00 | 1127673.00 | 39245119146.33 |
| canvas_convert.frames | 25.00 | 25.00 | 28.00 | 3.00 |
| canvas_convert.interval_ms.max | 1738.18 | 1232.92 | 1890.41 | 118460.28 |
| canvas_convert.interval_ms.mean | 799.92 | 703.94 | 803.47 | 3188.39 |
| canvas_convert.interval_ms.p50 | 739.46 | 667.67 | 870.21 | 10545.88 |
| canvas_convert.interval_ms.p95 | 1311.03 | 1158.12 | 1595.34 | 49229.85 |
| canvas_convert.interval_ms.p99 | 1738.18 | 1232.92 | 1890.41 | 118460.28 |
| canvas_convert.per_second | 1.25 | 1.25 | 1.40 | 0.01 |
| canvas_convert.took_ms.max | 11.35 | 10.04 | 11.52 | 0.66 |
| canvas_convert.took_ms.mean | 8.49 | 8.24 | 8.97 | 0.14 |
| canvas_convert.took_ms.p50 | 8.77 | 8.23 | 8.81 | 0.10 |
| canvas_convert.took_ms.p95 | 9.95 | 9.49 | 10.70 | 0.38 |
| canvas_convert.took_ms.p99 | 11.35 | 10.04 | 11.52 | 0.66 |
| canvas_frames_presented | 51.00 | 50.00 | 51.00 | 0.33 |
| canvas_repeats | 0.00 | 0.00 | 0.00 | 0.00 |
| canvas_slots_skipped | 1417.00 | 1409.00 | 1443.00 | 316.00 |
| capture_frames_delivered | 51.00 | 50.00 | 51.00 | 0.33 |
| capture_frames_dropped | 1478.00 | 1474.00 | 1479.00 | 7.00 |
| encode_feed.frames | 25.00 | 25.00 | 28.00 | 3.00 |
| encode_feed.interval_ms.max | 1738.18 | 1232.92 | 1890.41 | 118457.99 |
| encode_feed.interval_ms.mean | 799.92 | 703.94 | 803.47 | 3188.41 |
| encode_feed.interval_ms.p50 | 739.47 | 667.64 | 870.21 | 10547.39 |
| encode_feed.interval_ms.p95 | 1311.03 | 1158.11 | 1595.34 | 49230.21 |
| encode_feed.interval_ms.p99 | 1738.18 | 1232.92 | 1890.41 | 118457.99 |
| encode_feed.per_second | 1.25 | 1.25 | 1.40 | 0.01 |
| encode_feed.took_ms.max | 72.05 | 58.24 | 92.71 | 301.06 |
| encode_feed.took_ms.mean | 45.99 | 42.32 | 47.71 | 7.57 |
| encode_feed.took_ms.p50 | 42.38 | 41.96 | 45.19 | 3.08 |
| encode_feed.took_ms.p95 | 57.00 | 54.22 | 86.49 | 319.75 |
| encode_feed.took_ms.p99 | 72.05 | 58.24 | 92.71 | 301.06 |
| encode_latency.count | 51.00 | 50.00 | 51.00 | 0.33 |
| encode_latency.max_ms | 22732.53 | 21708.31 | 34497.07 | 50500982.51 |
| encode_latency.mean_ms | 11955.99 | 11926.97 | 15009.66 | 3138128.01 |
| encode_latency.p50_ms | 22732.53 | 21708.31 | 34497.07 | 50500982.51 |
| encode_latency.p95_ms | 22732.53 | 21708.31 | 34497.07 | 50500982.51 |
| encode_latency.p99_ms | 22732.53 | 21708.31 | 34497.07 | 50500982.51 |
| encode_latency_exact.frames | 25.00 | 25.00 | 28.00 | 3.00 |
| encode_latency_exact.interval_ms.max | 1738.18 | 1232.92 | 1890.41 | 118457.99 |
| encode_latency_exact.interval_ms.mean | 799.92 | 703.94 | 803.47 | 3188.41 |
| encode_latency_exact.interval_ms.p50 | 739.47 | 667.64 | 870.21 | 10547.39 |
| encode_latency_exact.interval_ms.p95 | 1311.03 | 1158.11 | 1595.34 | 49230.21 |
| encode_latency_exact.interval_ms.p99 | 1738.18 | 1232.92 | 1890.41 | 118457.99 |
| encode_latency_exact.per_second | 1.25 | 1.25 | 1.40 | 0.01 |
| encode_latency_exact.took_ms.max | 22732.52 | 21708.31 | 34497.07 | 50500985.12 |
| encode_latency_exact.took_ms.mean | 12552.93 | 12283.58 | 16547.83 | 5702603.40 |
| encode_latency_exact.took_ms.p50 | 11494.12 | 10285.64 | 15747.93 | 8231990.99 |
| encode_latency_exact.took_ms.p95 | 22373.73 | 21394.39 | 34075.21 | 49781182.19 |
| encode_latency_exact.took_ms.p99 | 22732.52 | 21708.31 | 34497.07 | 50500985.12 |
| frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| frames_encoded | 51.00 | 50.00 | 51.00 | 0.33 |
| frames_lost | 2891.00 | 2888.00 | 2921.00 | 333.00 |
| frames_over_budget | 47.00 | 46.00 | 47.00 | 0.33 |
| recorded_seconds | 25.48 | 25.46 | 25.49 | 0.00 |
| samples_written | 51.00 | 50.00 | 51.00 | 0.33 |

### `dual-canvas-rav1e`

| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |
|---|---|---|---|---|---|---|---|
| process_cpu_percent_of_one_core | 196.86 | 206.25 | 206.38 | 190.04 | 15.65 | 183.97–198.75 | 59.89 |
| process_cpu_percent_of_machine | 12.30 | 12.89 | 12.90 | 11.88 | 0.98 | 11.50–12.42 | 0.23 |
| system_cpu_percent_of_machine | 83.30 | 100.00 | 100.00 | 82.03 | 15.61 | 70.59–88.14 | 98.34 |
| working_set_mib | 696.89 | 704.29 | 706.64 | 674.71 | 45.96 | 663.25–690.99 | 209.84 |
| private_mib | 688.38 | 695.77 | 698.70 | 666.45 | 46.21 | 655.30–682.36 | 200.11 |
| process_gpu_busiest_engine_percent | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |
| system_gpu_busiest_engine_percent | 15.31 | 27.33 | 28.73 | 17.71 | 6.33 | 17.37–18.41 | 0.35 |
| process_video_memory_mib | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00–0.00 | 0.00 |

Working set growth over the measured window, per trial: 76.91 to 169.64 MiB (median 166.38).

| Media figure, one value per trial | median | min | max | variance |
|---|---|---|---|---|
| capture_frames_delivered | 2634.00 | 2354.00 | 2814.00 | 53733.33 |
| capture_frames_dropped | 0.00 | 0.00 | 2.00 | 1.33 |
| capture_sessions_opened | 1.00 | 1.00 | 1.00 | 0.00 |
| mobile.average_kbps | 217.90 | 176.97 | 261.50 | 1786.85 |
| mobile.bytes_written | 1069918.00 | 972865.00 | 1532555.00 | 89450862446.33 |
| mobile.canvas_convert.frames | 23.00 | 21.00 | 28.00 | 13.00 |
| mobile.canvas_convert.interval_ms.max | 1606.87 | 1310.55 | 1670.92 | 36961.02 |
| mobile.canvas_convert.interval_ms.mean | 855.79 | 714.52 | 887.88 | 8506.52 |
| mobile.canvas_convert.interval_ms.p50 | 829.53 | 716.91 | 971.07 | 16219.73 |
| mobile.canvas_convert.interval_ms.p95 | 1385.62 | 1055.38 | 1487.04 | 50947.22 |
| mobile.canvas_convert.interval_ms.p99 | 1606.87 | 1310.55 | 1670.92 | 36961.02 |
| mobile.canvas_convert.per_second | 1.15 | 1.05 | 1.40 | 0.03 |
| mobile.canvas_convert.took_ms.max | 10.27 | 9.74 | 10.68 | 0.22 |
| mobile.canvas_convert.took_ms.mean | 8.64 | 7.87 | 8.93 | 0.30 |
| mobile.canvas_convert.took_ms.p50 | 9.02 | 7.81 | 9.07 | 0.51 |
| mobile.canvas_convert.took_ms.p95 | 9.89 | 9.52 | 10.18 | 0.11 |
| mobile.canvas_convert.took_ms.p99 | 10.27 | 9.74 | 10.68 | 0.22 |
| mobile.canvas_frames_presented | 67.00 | 58.00 | 87.00 | 220.33 |
| mobile.canvas_repeats | 0.00 | 0.00 | 5.00 | 8.33 |
| mobile.canvas_slots_skipped | 2515.00 | 2254.00 | 2716.00 | 53661.00 |
| mobile.capture_frames_delivered | 0.00 | 0.00 | 0.00 | 0.00 |
| mobile.capture_frames_dropped | 0.00 | 0.00 | 0.00 | 0.00 |
| mobile.encode_feed.frames | 23.00 | 21.00 | 28.00 | 13.00 |
| mobile.encode_feed.interval_ms.max | 1606.87 | 1310.56 | 1671.16 | 36995.25 |
| mobile.encode_feed.interval_ms.mean | 855.79 | 714.52 | 887.84 | 8503.78 |
| mobile.encode_feed.interval_ms.p50 | 829.58 | 716.91 | 970.71 | 16171.88 |
| mobile.encode_feed.interval_ms.p95 | 1385.37 | 1055.37 | 1487.04 | 50929.14 |
| mobile.encode_feed.interval_ms.p99 | 1606.87 | 1310.56 | 1671.16 | 36995.25 |
| mobile.encode_feed.per_second | 1.15 | 1.05 | 1.40 | 0.03 |
| mobile.encode_feed.took_ms.max | 89.20 | 63.02 | 107.01 | 489.65 |
| mobile.encode_feed.took_ms.mean | 47.47 | 39.00 | 49.16 | 29.68 |
| mobile.encode_feed.took_ms.p50 | 45.66 | 36.14 | 49.24 | 45.84 |
| mobile.encode_feed.took_ms.p95 | 56.25 | 54.33 | 57.25 | 2.21 |
| mobile.encode_feed.took_ms.p99 | 89.20 | 63.02 | 107.01 | 489.65 |
| mobile.encode_latency.count | 67.00 | 63.00 | 87.00 | 165.33 |
| mobile.encode_latency.max_ms | 19319.79 | 15794.53 | 19349.11 | 4177225.76 |
| mobile.encode_latency.mean_ms | 11145.83 | 10319.78 | 12439.59 | 1141637.64 |
| mobile.encode_latency.p50_ms | 19319.79 | 15794.53 | 19349.11 | 4177225.76 |
| mobile.encode_latency.p95_ms | 19319.79 | 15794.53 | 19349.11 | 4177225.76 |
| mobile.encode_latency.p99_ms | 19319.79 | 15794.53 | 19349.11 | 4177225.76 |
| mobile.encode_latency_exact.frames | 23.00 | 21.00 | 28.00 | 13.00 |
| mobile.encode_latency_exact.interval_ms.max | 1606.87 | 1310.56 | 1671.16 | 36995.25 |
| mobile.encode_latency_exact.interval_ms.mean | 855.79 | 714.52 | 887.84 | 8503.78 |
| mobile.encode_latency_exact.interval_ms.p50 | 829.58 | 716.91 | 970.71 | 16171.88 |
| mobile.encode_latency_exact.interval_ms.p95 | 1385.37 | 1055.37 | 1487.04 | 50929.14 |
| mobile.encode_latency_exact.interval_ms.p99 | 1606.87 | 1310.56 | 1671.16 | 36995.25 |
| mobile.encode_latency_exact.per_second | 1.15 | 1.05 | 1.40 | 0.03 |
| mobile.encode_latency_exact.took_ms.max | 15794.53 | 12800.27 | 18105.89 | 7076264.08 |
| mobile.encode_latency_exact.took_ms.mean | 13074.89 | 10667.68 | 13944.21 | 2881004.50 |
| mobile.encode_latency_exact.took_ms.p50 | 13886.53 | 10205.67 | 13984.58 | 4639748.96 |
| mobile.encode_latency_exact.took_ms.p95 | 15547.34 | 12449.09 | 18043.25 | 7853903.05 |
| mobile.encode_latency_exact.took_ms.p99 | 15794.53 | 12800.27 | 18105.89 | 7076264.08 |
| mobile.frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| mobile.frames_encoded | 67.00 | 63.00 | 87.00 | 165.33 |
| mobile.frames_lost | 2515.00 | 2254.00 | 2716.00 | 53661.00 |
| mobile.frames_over_budget | 63.00 | 59.00 | 83.00 | 165.33 |
| mobile.recorded_seconds | 43.98 | 39.28 | 46.89 | 14.73 |
| mobile.samples_written | 67.00 | 63.00 | 87.00 | 165.33 |
| pc.average_kbps | 208.56 | 156.94 | 213.57 | 982.81 |
| pc.bytes_written | 664383.00 | 499939.00 | 682044.00 | 10085995180.33 |
| pc.canvas_convert.frames | 22.00 | 22.00 | 27.00 | 8.33 |
| pc.canvas_convert.interval_ms.max | 1797.93 | 1496.64 | 2978.96 | 613814.28 |
| pc.canvas_convert.interval_ms.mean | 762.95 | 745.87 | 811.43 | 1156.91 |
| pc.canvas_convert.interval_ms.p50 | 683.15 | 620.38 | 713.79 | 2267.46 |
| pc.canvas_convert.interval_ms.p95 | 1391.78 | 1311.02 | 1731.86 | 49879.46 |
| pc.canvas_convert.interval_ms.p99 | 1797.93 | 1496.64 | 2978.96 | 613814.28 |
| pc.canvas_convert.per_second | 1.10 | 1.10 | 1.35 | 0.02 |
| pc.canvas_convert.took_ms.max | 22.11 | 21.59 | 22.45 | 0.19 |
| pc.canvas_convert.took_ms.mean | 18.99 | 18.13 | 19.38 | 0.41 |
| pc.canvas_convert.took_ms.p50 | 19.88 | 18.40 | 20.19 | 0.91 |
| pc.canvas_convert.took_ms.p95 | 21.90 | 21.43 | 22.10 | 0.12 |
| pc.canvas_convert.took_ms.p99 | 22.11 | 21.59 | 22.45 | 0.19 |
| pc.canvas_frames_presented | 43.00 | 41.00 | 51.00 | 28.00 |
| pc.canvas_repeats | 2.00 | 0.00 | 5.00 | 6.33 |
| pc.canvas_slots_skipped | 1454.00 | 1447.00 | 1467.00 | 103.00 |
| pc.capture_frames_delivered | 0.00 | 0.00 | 0.00 | 0.00 |
| pc.capture_frames_dropped | 0.00 | 0.00 | 0.00 | 0.00 |
| pc.encode_feed.frames | 22.00 | 22.00 | 27.00 | 8.33 |
| pc.encode_feed.interval_ms.max | 1797.93 | 1496.64 | 2978.96 | 613813.14 |
| pc.encode_feed.interval_ms.mean | 762.95 | 745.87 | 811.56 | 1161.88 |
| pc.encode_feed.interval_ms.p50 | 683.15 | 620.38 | 713.79 | 2267.32 |
| pc.encode_feed.interval_ms.p95 | 1391.78 | 1311.02 | 1731.84 | 49875.17 |
| pc.encode_feed.interval_ms.p99 | 1797.93 | 1496.64 | 2978.96 | 613813.14 |
| pc.encode_feed.per_second | 1.10 | 1.10 | 1.35 | 0.02 |
| pc.encode_feed.took_ms.max | 63.32 | 49.49 | 84.75 | 315.51 |
| pc.encode_feed.took_ms.mean | 42.42 | 38.38 | 46.36 | 15.90 |
| pc.encode_feed.took_ms.p50 | 39.64 | 39.42 | 40.75 | 0.51 |
| pc.encode_feed.took_ms.p95 | 53.51 | 47.90 | 64.03 | 67.09 |
| pc.encode_feed.took_ms.p99 | 63.32 | 49.49 | 84.75 | 315.51 |
| pc.encode_latency.count | 46.00 | 45.00 | 51.00 | 10.33 |
| pc.encode_latency.max_ms | 21585.96 | 18834.29 | 24452.74 | 7892833.77 |
| pc.encode_latency.mean_ms | 12569.66 | 11613.04 | 13305.57 | 720220.06 |
| pc.encode_latency.p50_ms | 21585.96 | 18834.29 | 24452.74 | 7892833.77 |
| pc.encode_latency.p95_ms | 21585.96 | 18834.29 | 24452.74 | 7892833.77 |
| pc.encode_latency.p99_ms | 21585.96 | 18834.29 | 24452.74 | 7892833.77 |
| pc.encode_latency_exact.frames | 22.00 | 22.00 | 27.00 | 8.33 |
| pc.encode_latency_exact.interval_ms.max | 1797.93 | 1496.64 | 2978.96 | 613813.14 |
| pc.encode_latency_exact.interval_ms.mean | 762.95 | 745.87 | 811.56 | 1161.88 |
| pc.encode_latency_exact.interval_ms.p50 | 683.15 | 620.38 | 713.79 | 2267.32 |
| pc.encode_latency_exact.interval_ms.p95 | 1391.78 | 1311.02 | 1731.84 | 49875.17 |
| pc.encode_latency_exact.interval_ms.p99 | 1797.93 | 1496.64 | 2978.96 | 613813.14 |
| pc.encode_latency_exact.per_second | 1.10 | 1.10 | 1.35 | 0.02 |
| pc.encode_latency_exact.took_ms.max | 21585.95 | 15807.65 | 24452.74 | 19390793.17 |
| pc.encode_latency_exact.took_ms.mean | 12250.52 | 10166.35 | 12871.12 | 2007448.12 |
| pc.encode_latency_exact.took_ms.p50 | 10476.69 | 9606.27 | 11477.95 | 877222.34 |
| pc.encode_latency_exact.took_ms.p95 | 20872.17 | 15331.64 | 23483.51 | 17328272.79 |
| pc.encode_latency_exact.took_ms.p99 | 21585.95 | 15807.65 | 24452.74 | 19390793.17 |
| pc.frame_rate | 60.00 | 60.00 | 60.00 | 0.00 |
| pc.frames_encoded | 46.00 | 45.00 | 51.00 | 10.33 |
| pc.frames_lost | 1454.00 | 1447.00 | 1467.00 | 103.00 |
| pc.frames_over_budget | 42.00 | 41.00 | 47.00 | 10.33 |
| pc.recorded_seconds | 25.48 | 25.48 | 25.55 | 0.00 |
| pc.samples_written | 46.00 | 45.00 | 51.00 | 10.33 |
