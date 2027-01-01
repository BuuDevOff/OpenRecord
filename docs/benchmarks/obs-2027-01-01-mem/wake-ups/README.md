# Wake-ups while recording, without a window

One headless recording of 20 s with sound (`many_recordings…` with
`OPENRECORD_STOP_RUNS=1 OPENRECORD_STOP_RECORDS_MS=20000`; WARP, software
H.264, seven tracks), read from outside over 12 s of it: context switches
a second of the process and of the taps and mixer threads, and processor
time. Four builds, five runs each, alternated, the owner's programs open.
Medians (lowest to highest):

| Build | Process, switches/s | Taps thread | Mixer thread | Processor, ms/s |
|---|---|---|---|---|
| no mixer wake (before 6fc29398) | 2384 (2379–2406) | 107.2 (102.9–110.1) | 100.6 | 82 (69–128) |
| mixer wake, wait of one period (6fc29398) | 2427 (2417–2433) | 144.0 (142.1–147.7) | 100.3 | 100 (83–159) |
| the same with the stop's look at 5 ms (without e90ecac4) | 2421 (2418–2456) | 142.9 (141.2–146.5) | 100.3 | 121 (53–134) |
| mixer wake, wait of two periods (kept) | 2376 (2372–2386) | 100.4 (100.1–100.6) | 100.3 | 81 (65–143) |

The mixer's wake added 37 wake-ups a second to the taps thread: its own
wait of one period ran out just before the wake about every other block.
With a wait of two periods the thread wakes once a block, 7 a second
fewer than before the wake existed. The stop's look changes nothing while
recording: it only runs inside a stop. Processor time moves more from run
to run than between builds and says nothing here.
