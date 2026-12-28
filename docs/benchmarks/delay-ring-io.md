# Delay ring file I/O on Windows: cached, unbuffered, I/O thread, overlapped, low priority

`TASK.md` 17.3b, ADR-0242. Measured on 2026-12-22 with the
`delay_ring_io` example of `openrecord-tests`. Every figure below comes
from the raw results in
[`delay-ring-io-2026-12-22/`](delay-ring-io-2026-12-22/) (one JSON line
per trial). Nothing here is compared with other software.

## Machine and conditions

- AMD Ryzen 7 7800X3D (8 cores, 16 threads), 64 GB, Windows 11 Pro
  10.0.26300, rustc 1.100.1, release build.
- **NVMe disk** (runs A, B, C, E, F): Crucial T700 2 TB (CT2000T700SSD3,
  PCIe NVMe), NTFS, 4 KiB clusters, 512-byte logical and 4 KiB physical
  sectors. It holds the system volume, the per-user cache folder (the
  ring's default folder) and the repository.
- **Hard disk** (run D): Seagate ST4000DM004 4 TB (SATA, 5400 rpm),
  NTFS, a data volume.
- Files were written in a folder the harness made under the session's
  temporary folder (NVMe) or at the root of the hard disk's volume
  (`<volume>\delay-ring-io-<pid>`), and the folder was deleted with
  everything in it at the end of each run; nothing was left on either
  volume (checked after the runs).
- **The machine was not idle.** Up to 23 other lanes were building and
  testing in the same checkout. Each trial records the number of
  `rustc` processes when it started (0 to 6) and the mean system CPU
  over the trial (24 % to 89 %). Other agents' builds were the
  bottleneck for the frame-time figures: the `none` variant, which
  touches no file at all, has trials with 30 to 75 late frames and a
  p99 lateness of 26 ms. The disk was shared with those builds too. Runs
  C and E each overlapped with this lane's own `cargo test` and
  `cargo clippy` runs for a few minutes. Read every time below as an upper figure for this
  machine under load, and the variance as mostly the load's.
- Built from `v1/waves` near `46ebd916` in the shared checkout, so other
  lanes' uncommitted edits were in the build; the harness itself is the
  committed `0f603ee5` but for lint-only renames made after the runs.

## Method

The harness writes a ring file the way `RingFile` does (ADR-0223):
1 MiB blocks (a 64-byte header, then payload), each sealed block written
whole at `slot × 1 MiB` with one positioned write from a sector-aligned
buffer, slot `block % blocks`, on a file given its length first. A
simulated stream feeds it at 60 frames per second: a 2-second GOP whose
keyframe is a tenth of the GOP, one 160 kbit/s audio packet per frame,
64 bytes of record header per packet, each packet copied into the open
block as the store copies out of encoder arenas.

Beside the writer, three threads run on the same 60 Hz clock:

- a **cursor** reading what the writer stored a fixed delay earlier, one
  whole-block read each time it reaches the next block, as `RingFile`
  reads into its cache;
- an **idle 60 Hz loop** with no work, whose lateness stands for the
  frame times of the app or a game (a proxy: no app or game ran);
- with `--compete`, a **competing reader** streaming a 1 GiB file from
  the same disk around the cache, 1 MiB at a time, as fast as it can (a
  game loading data).

Variants: `none` (no file: the blocks are dropped; the floor), `cached`
(through the system cache), `unbuffered` (`FILE_FLAG_NO_BUFFERING`),
`+thread` (an I/O thread writes the blocks; the writer hands them over
with a pool of four buffers), `+overlapped` (the writer starts the write
of a block on a handle opened with `FILE_FLAG_OVERLAPPED`, goes on with
the same pool of four buffers and looks at each frame which writes ended)
and `+low` (the file's handle gets `IoPriorityHintLow` through
`SetFileInformationByHandle`). Each trial
runs in a new process; variants alternate in order from trial to trial;
two seconds pass between trials. The system file cache is
`PERFORMANCE_INFORMATION::SystemCache` (standby list plus the cache's
working set), sampled every 200 ms; its growth is the peak minus the
value before the file was made, and again one second after the file was
deleted. Percentiles use the nearest-rank rule. Tables give the median
of the trials and, in brackets, the lowest and highest trial.

"Writer frame work" is the time the writer spent on one frame: the copy
and, without an I/O thread, the block writes. In the app the writer is
the packet store's own thread, fed by a non-blocking hand-off from the
fan-out (ADR-0212, 17.2a): a slow block write delays the store's writer
and, under the store's lock, a cursor's seek, never the program
pipeline, unless it outlasts the hand-off's 2 MiB pool (0.34 s of a
50 Mbit/s stream, 2.8 s of 6 Mbit/s), which then records a gap.

## How to rerun

```text
cargo build --release -p openrecord-tests --example delay_ring_io
delay_ring_io matrix --folder DIR --trials 5 --variants none,cached,unbuffered,unbuffered+thread,cached+thread
delay_ring_io matrix --folder DIR --trials 5 --compete --variants cached,unbuffered,unbuffered+low,unbuffered+thread+low
delay_ring_io matrix --folder DIR --trials 5 --mbps 800 --ring-mib 2048 --delay 5 --variants none,cached,unbuffered
delay_ring_io matrix --folder DIR --trials 3 --mbps 800 --ring-mib 8192 --seconds 90 --delay 5 --variants cached,unbuffered
delay_ring_io matrix --folder D:\ --trials 3 --variants cached,unbuffered,unbuffered+thread,cached+thread
delay_ring_io matrix --folder DIR --trials 5 --variants unbuffered,unbuffered+thread,unbuffered+overlapped,cached+overlapped
```

`--out FILE` writes the JSON lines to a file; the table goes to the
error output. Defaults: 30 s per trial, 100 Mbit/s, a 256 MiB ring, a
10 s delay.

## A. NVMe, 100 Mbit/s, 256 MiB ring, 10 s delay, 5 trials

[`a-nvme-100mbps.jsonl`](delay-ring-io-2026-12-22/a-nvme-100mbps.jsonl)

| metric | none | cached | unbuffered | unbuffered+thread | cached+thread |
|---|---|---|---|---|---|
| block write p50 (µs), later laps | - | 322 [320–353] | 3413 [193–6966] | 2301 [1821–4804] | 309 [272–346] |
| block write p99 (µs), later laps | - | 623 [562–1265] | 8892 [6892–17331] | 8845 [3122–15613] | 528 [456–631] |
| block write max (µs), later laps | - | 639 [602–11841] | 16378 [8632–54516] | 8896 [3266–16772] | 576 [572–701] |
| block write p99 (µs), first lap | - | 613 [519–2468] | 8734 [1335–23328] | 20278 [6460–25696] | 619 [488–742] |
| writer frame work p50 (µs) | 13 [12–13] | 14 [12–15] | 13 [12–14] | 13 [12–14] | 14 [14–16] |
| writer frame work p99 (µs) | 92 [42–115] | 615 [438–891] | 6819 [2085–16344] | 77 [41–174] | 112 [67–223] |
| writer frame work p99.9 (µs) | 186 [147–6804] | 1423 [1309–6698] | 17366 [6905–42210] | 196 [183–3522] | 356 [287–1655] |
| writer frame work max (µs) | 333 [201–13740] | 1890 [1374–2840113] | 42011 [14800–54531] | 462 [364–4666] | 481 [383–4394] |
| writer frames over 16.7 ms | 2 [0–75] | 45 [0–177] | 3 [0–19] | 0 [0–101] | 0 [0–1] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] | 0 [0–0] | 0 [0–0] | 0 [0–0] |
| idle 60 Hz loop late p99 (µs) | 3997 [595–26529] | 8563 [663–24420] | 683 [597–1403] | 827 [613–30276] | 798 [692–3941] |
| idle 60 Hz loop late p99.9 (µs) | 19598 [3049–46806] | 27590 [2227–35885] | 3250 [976–13186] | 2022 [769–41883] | 3536 [2053–18338] |
| idle 60 Hz loop late max (µs) | 26340 [3480–50289] | 33810 [4154–38829] | 4956 [2124–21177] | 9948 [792–46943] | 7631 [3166–19384] |
| cursor block read p50 (µs) | - | 232 [210–276] | 344 [194–354] | 316 [194–369] | 239 [228–262] |
| cursor block read p99 (µs) | - | 692 [439–4701] | 5758 [4030–17425] | 13141 [6848–19550] | 990 [852–1081] |
| system cache peak growth (MiB) | 619 [130–1327] | 853 [536–1615] | 1958 [297–2297] | 1112 [20–4327] | 931 [535–2282] |
| system cache growth after delete (MiB) | 226 [-863–336] | 160 [-5585–694] | 889 [284–1983] | 115 [-2192–3198] | 405 [-3304–502] |
| system CPU mean (%) | 51 [50–68] | 55 [44–80] | 46 [38–54] | 46 [34–74] | 53 [49–68] |

## B. NVMe, the same stream with a competing reader, 5 trials

[`b-nvme-compete.jsonl`](delay-ring-io-2026-12-22/b-nvme-compete.jsonl)

| metric | cached | unbuffered | unbuffered+low | unbuffered+thread+low |
|---|---|---|---|---|
| block write p50 (µs), later laps | 345 [274–353] | 3698 [1435–9280] | 87643 [1929–138120] | 111215 [61068–157036] |
| block write p99 (µs), later laps | 682 [453–1865] | 15879 [6202–49978] | 593791 [507496–785305] | 811425 [528743–949178] |
| block write max (µs), later laps | 731 [455–2234] | 30851 [6369–162656] | 769909 [510756–1526106] | 1004549 [671553–1516482] |
| block write p99 (µs), first lap | 955 [695–7336] | 15690 [12094–23112] | 847803 [665252–1018498] | 1352884 [793874–1521922] |
| writer frame work p50 (µs) | 14 [11–17] | 15 [12–16] | 9 [8–10] | 11 [9–12] |
| writer frame work p99 (µs) | 826 [482–1216] | 11196 [5034–25393] | 475864 [410073–652251] | 663588 [571218–1050107] |
| writer frame work p99.9 (µs) | 1695 [1109–10644] | 34660 [15890–81984] | 1092011 [769926–1426122] | 1523265 [1166790–2965038] |
| writer frame work max (µs) | 2004 [1113–10961] | 78058 [41568–206940] | 1526117 [868502–2026052] | 2035806 [1516454–4961740] |
| writer frames over 16.7 ms | 11 [0–305] | 10 [4–64] | 1775 [1633–1800] | 1619 [1394–1791] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] | 0 [0–0] | 331 [290–355] |
| idle 60 Hz loop late p99 (µs) | 11907 [785–42110] | 1766 [906–5920] | 13972 [726–25169] | 2893 [600–19507] |
| idle 60 Hz loop late p99.9 (µs) | 49206 [870–66521] | 11880 [1968–20535] | 23106 [1145–41836] | 11357 [658–33015] |
| idle 60 Hz loop late max (µs) | 62907 [930–72826] | 15447 [2078–21751] | 26629 [1294–50973] | 12016 [854–43647] |
| cursor block read p50 (µs) | 262 [207–272] | 455 [428–465] | 136163 [44285–173593] | 144020 [125555–146743] |
| cursor block read p99 (µs) | 776 [437–4854] | 8850 [2658–25030] | 777449 [713030–1027693] | 1029975 [972090–2048442] |
| system cache peak growth (MiB) | 1052 [863–2373] | 1477 [79–1987] | 1180 [659–2270] | 1270 [542–2302] |
| system cache growth after delete (MiB) | 142 [-322–890] | 358 [-727–1844] | 438 [95–1043] | -257 [-4819–1413] |
| competing reader (MB/s) | 4180 [3403–4665] | 4033 [3616–4284] | 4244 [3373–4549] | 4171 [3751–4806] |
| competing read p99 (µs) | 946 [640–1549] | 1225 [1092–1346] | 1217 [628–2029] | 1115 [556–1884] |
| system CPU mean (%) | 65 [24–83] | 52 [27–79] | 55 [32–61] | 52 [26–66] |

With the low priority hint, the cursor found blocks the writer had not
written yet although it read 10 s behind: 472 and 71 reads in two of
the ten trials, none without the hint.

## C. NVMe, 800 Mbit/s, 2 GiB ring, 5 s delay, 5 trials

[`c-nvme-cache.jsonl`](delay-ring-io-2026-12-22/c-nvme-cache.jsonl).
The rate is far above any stream; it is there to write about 3 GB in
30 s, so that the cache's growth could stand out from other processes.
It did not: `none` grows as much as the others.

| metric | none | cached | unbuffered |
|---|---|---|---|
| block write p50 (µs), later laps | - | 392 [369–422] | 1905 [953–2128] |
| block write p99 (µs), later laps | - | 684 [602–786] | 9720 [3441–22444] |
| block write max (µs), later laps | - | 937 [795–1259] | 34362 [5566–127256] |
| block write p99 (µs), first lap | - | 642 [554–803] | 9687 [4421–21945] |
| writer frame work p50 (µs) | 60 [57–61] | 504 [489–589] | 3373 [1920–3781] |
| writer frame work p99 (µs) | 164 [135–481] | 1293 [1058–1866] | 24629 [9711–41085] |
| writer frame work p99.9 (µs) | 492 [444–5145] | 5495 [5252–6357] | 125497 [44438–320880] |
| writer frame work max (µs) | 634 [445–9858] | 6115 [5419–9302] | 132871 [54295–400606] |
| writer frames over 16.7 ms | 0 [0–124] | 0 [0–1] | 105 [28–532] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] | 0 [0–0] |
| idle 60 Hz loop late p99 (µs) | 614 [595–30178] | 844 [625–1320] | 3945 [597–10128] |
| idle 60 Hz loop late p99.9 (µs) | 2812 [664–41178] | 2127 [1130–12155] | 16499 [690–31035] |
| idle 60 Hz loop late max (µs) | 5171 [687–42403] | 2428 [1209–18019] | 22577 [836–36731] |
| cursor block read p50 (µs) | - | 195 [180–252] | 355 [173–391] |
| cursor block read p99 (µs) | - | 522 [519–696] | 9289 [3419–22483] |
| system cache peak growth (MiB) | 1500 [1363–2898] | 2432 [1125–4823] | 1706 [34–2327] |
| system cache growth after delete (MiB) | 846 [468–2902] | 344 [-1244–2003] | 564 [-3020–2156] |
| system CPU mean (%) | 40 [37–63] | 32 [28–49] | 39 [29–57] |

## E. NVMe, 800 Mbit/s, 8 GiB ring, 90 s, 3 trials

[`e-nvme-cache-8gib.jsonl`](delay-ring-io-2026-12-22/e-nvme-cache-8gib.jsonl).
About 9 GB written, so that a ring the size of a 20-minute delay at
50 Mbit/s shows above the noise.

| metric | cached | unbuffered |
|---|---|---|
| block write p50 (µs), later laps | 370 [342–396] | 2230 [2017–11096] |
| block write p99 (µs), later laps | 589 [557–712] | 14790 [5532–28705] |
| block write max (µs), later laps | 827 [652–1064] | 28262 [6498–142278] |
| block write p99 (µs), first lap | 732 [651–739] | 14443 [11320–14988] |
| writer frame work p50 (µs) | 518 [492–536] | 3444 [2073–4393] |
| writer frame work p99 (µs) | 4447 [4199–4678] | 31889 [27664–48876] |
| writer frame work p99.9 (µs) | 8100 [7643–18866] | 102226 [93220–155653] |
| writer frame work max (µs) | 20646 [19950–571160] | 191623 [170150–264526] |
| writer frames over 16.7 ms | 62 [54–135] | 486 [256–1039] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] |
| idle 60 Hz loop late p99 (µs) | 16493 [16113–17285] | 18228 [12240–21882] |
| idle 60 Hz loop late p99.9 (µs) | 28178 [28024–28866] | 29931 [24603–33551] |
| idle 60 Hz loop late max (µs) | 34577 [31001–37132] | 32256 [31773–48542] |
| cursor block read p50 (µs) | 199 [168–200] | 349 [304–437] |
| cursor block read p99 (µs) | 585 [497–652] | 13188 [8781–15318] |
| system cache peak growth (MiB) | 8294 [3951–9229] | 2397 [234–3242] |
| system cache growth after delete (MiB) | -690 [-5576–328] | -26 [-173–3587] |
| system CPU mean (%) | 43 [35–43] | 50 [32–51] |

Per trial, the cache grew by 3951, 8294 and 9229 MiB with `cached`
and by 2397, 3242 and 234 MiB with `unbuffered`. One second after the
file was deleted, the cached trials stood at -5576, -690 and 328 MiB
from where they started: the ring's pages went with the file. The run C
baseline without any file grew 1363 to 2898 MiB in 30 s.

## D. Hard disk, 100 Mbit/s, 256 MiB ring, 10 s delay, 3 trials

[`d-hdd-100mbps.jsonl`](delay-ring-io-2026-12-22/d-hdd-100mbps.jsonl)

| metric | cached | unbuffered | unbuffered+thread | cached+thread |
|---|---|---|---|---|
| block write p50 (µs), later laps | 330 [296–375] | 6610 [6436–7116] | 6525 [6423–7058] | 343 [279–350] |
| block write p99 (µs), later laps | 541 [497–983] | 38206 [12197–49602] | 21915 [19372–48738] | 637 [590–906] |
| block write max (µs), later laps | 616 [543–2088] | 71148 [61821–179458] | 65465 [54526–73595] | 639 [607–1454] |
| block write p99 (µs), first lap | 566 [487–2500] | 69865 [65457–121700] | 75727 [64563–88827] | 624 [606–644] |
| writer frame work p50 (µs) | 13 [10–15] | 14 [12–15] | 14 [11–14] | 15 [14–15] |
| writer frame work p99 (µs) | 554 [440–976] | 29516 [28106–34004] | 128 [52–162] | 310 [127–397] |
| writer frame work p99.9 (µs) | 1385 [1097–5354] | 141409 [110749–182872] | 396 [174–87938] | 2726 [723–2906] |
| writer frame work max (µs) | 1702 [1251–7189] | 270506 [162667–469916] | 1709 [344–234204] | 3535 [979–6904] |
| writer frames over 16.7 ms | 12 [1–184] | 97 [72–138] | 0 [0–26] | 26 [1–59] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] | 0 [0–6] | 0 [0–0] |
| idle 60 Hz loop late p99 (µs) | 11701 [609–32173] | 638 [596–919] | 1675 [598–2070] | 18724 [749–27759] |
| idle 60 Hz loop late p99.9 (µs) | 23126 [15478–42677] | 3799 [1505–4032] | 7924 [920–12286] | 35224 [6301–39116] |
| idle 60 Hz loop late max (µs) | 32871 [20118–43289] | 4843 [1676–7386] | 12341 [1814–17961] | 35650 [7056–54777] |
| cursor block read p50 (µs) | 225 [187–238] | 3176 [3130–3179] | 3152 [2747–3158] | 244 [240–249] |
| cursor block read p99 (µs) | 552 [445–1467] | 87922 [70069–118233] | 97360 [74616–133562] | 999 [868–1414] |
| system cache peak growth (MiB) | 344 [-8–1613] | 500 [321–550] | 895 [249–1360] | 1703 [-75–2821] |
| system cache growth after delete (MiB) | -44 [-181–708] | 144 [-879–494] | -276 [-394–1412] | 1459 [-3301–2399] |
| system CPU mean (%) | 58 [25–89] | 59 [39–72] | 54 [32–58] | 63 [47–79] |

## F. NVMe, overlapped writes, 100 Mbit/s, 256 MiB ring, 10 s delay, 5 trials

[`f-nvme-overlapped.jsonl`](delay-ring-io-2026-12-22/f-nvme-overlapped.jsonl).
Run on 2026-12-23, after the others, on the same machine and NVMe disk,
with a debug build of the harness and a machine far busier than in runs
A to E (2 to 20 `rustc` processes, mean system CPU 64 % to 100 %): compare
its columns with each other, not with the other runs.

| metric | unbuffered | unbuffered+thread | unbuffered+overlapped | cached+overlapped |
|---|---|---|---|---|
| block write p50 (µs), later laps | 4252 [3174–6773] | 3799 [569–7041] | 16606 [16492–16724] | 404 [358–425] |
| block write p99 (µs), later laps | 10218 [4863–19864] | 8927 [4279–23799] | 17096 [16963–33335] | 2224 [1296–8356] |
| block write max (µs), later laps | 20096 [13277–21976] | 9237 [4590–25310] | 33385 [17288–36372] | 3548 [1575–66204] |
| block write p99 (µs), first lap | 16655 [7356–28871] | 7462 [6260–28454] | 17151 [5604–25520] | 3412 [2170–56788] |
| overlapped write call p99 (µs), later laps | - | - | 671 [216–3367] | 2223 [1295–8354] |
| writer frame work p50 (µs) | 16 [15–18] | 16 [15–18] | 18 [16–20] | 17 [13–19] |
| writer frame work p99 (µs) | 9394 [6678–16279] | 1006 [260–1255] | 10882 [3036–13991] | 1717 [1668–2438] |
| writer frame work p99.9 (µs) | 22682 [11201–36755] | 3311 [2139–5853] | 31811 [8719–262680] | 6277 [5630–87645] |
| writer frame work max (µs) | 36598 [15752–104957] | 6287 [3783–10027] | 56843 [25490–537515] | 10633 [6501–103940] |
| writer frames over 16.7 ms | 24 [0–137] | 17 [2–98] | 20 [8–73] | 29 [5–1401] |
| writer stalls on buffers | 0 [0–0] | 0 [0–0] | 0 [0–0] | 0 [0–0] |
| idle 60 Hz loop late p99 (µs) | 10779 [1181–39705] | 16917 [12056–28389] | 20833 [15668–26991] | 19837 [11495–23726] |
| idle 60 Hz loop late p99.9 (µs) | 38411 [5707–52750] | 42689 [31556–59730] | 33902 [23020–40006] | 26594 [23472–37877] |
| idle 60 Hz loop late max (µs) | 45874 [6000–55076] | 47317 [36106–76394] | 34610 [26396–40788] | 39061 [26028–51246] |
| cursor block read p50 (µs) | 397 [372–424] | 386 [370–402] | 395 [382–629] | 303 [278–348] |
| cursor block read p99 (µs) | 8540 [3817–28580] | 9668 [5368–14875] | 5201 [2291–27056] | 3598 [2240–8124] |
| system cache peak growth (MiB) | 752 [340–1111] | 746 [380–1047] | 154 [-276–1727] | 1090 [-1008–2072] |
| system cache growth after delete (MiB) | 865 [347–1140] | 468 [-660–1047] | -1653 [-3651–1789] | 24 [-3863–1845] |
| system CPU mean (%) | 92 [64–100] | 97 [81–100] | 100 [93–100] | 95 [94–100] |

With overlapped writes the block write time runs until the writer sees
that the write ended, which it looks for once a frame, every 16.7 ms: it
is an upper figure. "Overlapped write call" is the time of the call that
starts one.

## What the figures say

- **Cached writes are copies into memory.** Through the cache a 1 MiB
  block takes about 0.3 ms (p99 0.5 to 0.7 ms) on both disks: the
  system writes it back later. Unbuffered, the same block waits for the
  disk: p50 1.9 to 3.7 ms and p99 9 to 16 ms on the NVMe disk under load,
  p50 6.6 ms and p99 38 ms on the hard disk, with single writes up to
  207 ms (NVMe, competing reader) and 466 ms (hard disk).
- **Cached is not free of stalls.** One cached trial of run A waited
  2.84 s on one first-lap block write, and one of run E 0.57 s; the
  longest unbuffered writes were 0.21 s on NVMe and 0.47 s on the hard
  disk. Cached stalls are rare (two trials of 21 had one), unbuffered
  ones are the disk's own pace.
- **The cache holds the ring.** With an 8 GiB ring the system cache grew
  by about the ring's size through the cache (median 8294 MiB) and stayed
  at the noise around the cache (median 2397 MiB, as low as 234 MiB); the
  cached ring's pages went when the file was deleted. With 256 MiB and
  2 GiB rings the growth was lost in other processes' noise (`none`
  grows by 0.6 to 1.5 GiB on its own). A 20-minute delay at 50 Mbit/s is
  a 7.5 GB ring: through the cache it competes with a game's own cached
  files for the whole session.
- **Reads.** A cursor 5 to 10 s behind reads through the cache in about
  0.2 ms (p99 0.5 to 0.8 ms); around it, p50 0.35 to 0.46 ms and p99 5.8 to 13 ms
  on NVMe, p50 3.2 ms and p99 88 ms on the hard disk. A cursor near live
  is served by the RAM window (ADR-0223 § 4) without touching the disk.
- **An I/O thread** takes the block write off the writer: frame work p99
  falls from 6.8 ms to 0.08 ms unbuffered on NVMe (from 29.5 ms to
  0.13 ms on the hard disk). The block writes themselves take as long.
- **Overlapped writes** (run F) free the writer only once the ring has
  been written once: on later laps the call that starts an unbuffered
  write takes about 0.07 ms (p99 0.7 ms), but on the first lap, where each
  block extends the file's written part, the writer finds the write
  already ended when the call returns (block write p50 5.8 ms, well
  under the 16.7 ms between two looks): the system did it inside the call.
  Over the run the writer's frame work p99 is no better than with blocking
  writes (10.9 ms against 9.4 ms), where the I/O thread's is 1.0 ms. The
  first lap is the whole time a delay is being built. Through the cache an
  overlapped write is a copy done inside the call (0.4 ms).
- **Low I/O priority** (an unbuffered handle with a competing reader;
  not measured cached nor without a competitor): block writes p50 88 to
  111 ms and p99 0.59 to 0.81 s, reads p99 0.78 to 1.03 s, the cursor
  ahead of the writer in two trials, and the competing reader gained
  nothing measurable (4033 MB/s against 4244 MB/s, within the spread).
- **The idle 60 Hz loop** could not tell the variants apart: its
  lateness followed the machine's load (compare `none`).

## Choice

- **Unbuffered by default on Windows** (`RingIo::Unbuffered`), on the
  store's writer thread as before. It is the only variant whose system
  cache does not grow with the ring, which is the cost the specification
  names for Competitive mode (§ 4.3, ADR-0089 § 3); its slower writes
  fall on the store's writer, which the hand-off already keeps off the
  program pipeline. The writer's longest frame at 100 Mbit/s was 55 ms
  (A) and 207 ms (B, competing reader) on NVMe and 470 ms on the hard
  disk. The hand-off's 2 MiB covers 207 ms up to about 80 Mbit/s and
  470 ms up to about 35 Mbit/s: above that, the slowest writes can cost
  the delayed stream a gap (recorded as such by the hand-off).
  `RingIo::Cached` stays available, and is what the ring falls back to
  when a volume refuses unbuffered writes.
- **No I/O thread now.** It would shorten the store's lock hold and a
  cursor's wait at a seek, not the pipeline's; it is the first change if
  17.5's measurements show cursors waiting on block writes.
- **No overlapped I/O.** Run F: it does not keep the writer from waiting
  during the first lap, which an I/O thread does, and it needs unsafe FFI,
  which `openrecord-storage` forbids. If the writer must not wait, the I/O
  thread is the better change.
- **No low I/O priority.** It starved the ring and helped nobody here.

## Not measured

- The real `RingFile` and packet store: the harness repeats their I/O
  (the tests crate cannot depend on `openrecord-storage`); the CRC-32 of
  each block and the store's lock are not in these times. Nor is the
  store's writer reading the oldest record's header back to push it out
  (ADR-0223): unbuffered, that read goes to the disk on the writer's
  thread unless the block is still in the ring's read cache.
- Frame times of the app or of a game (the idle loop is a proxy),
  overlapped I/O on a hard disk or with a competing reader, overlapped
  reads, a low priority on a cached handle or without a
  competitor, an idle machine, other disks.

## Linux and macOS (17.3c, 2026-12-28)

The same harness, on two virtual machines of GitHub: Ubuntu (Linux
7.0.0-1024-azure, 4 processors, 15 GB, ext4) and macOS 26.7.3 (virtual Apple
M1, 3 processors, 7.5 GB, APFS). `unbuffered` is `O_DIRECT` on Linux and
`F_NOCACHE` on macOS. Raw results:
[`delay-ring-io-2026-12-28/`](delay-ring-io-2026-12-28/).

**They compare the two ways on one machine, not disks.** A virtual machine's
disk is not a computer's. On the Mac the idle 60 Hz loop was late by over
100 ms at its p99 without any file, so nothing here says what a frame time
would be there.

Medians of the trials (5 at 100 Mbit/s, 3 for the others):

| | Linux, cached | Linux, unbuffered | macOS, cached | macOS, unbuffered |
|---|---|---|---|---|
| Block write p50, 100 Mbit/s | 195 µs | 753 µs | 257 µs | 681 µs |
| Block write p99, 100 Mbit/s | 337 µs | 9,636 µs | 660 µs | 2,239 µs |
| Block write p50, disk read by another | 196 µs | 5,241 µs | 136 µs | 364 µs |
| Block read p50, 100 Mbit/s | 174 µs | 1,127 µs | 218 µs | 606 µs |
| Block write p50, 800 Mbit/s | 157 µs | 746 µs | 348 µs | 771 µs |
| Cache growth, 2 GiB file at 800 Mbit/s | 2,048 MiB | 0 MiB | 1,844 MiB | 10 MiB |

- As on Windows, going around the cache leaves it free and costs time on each
  block. The store's writer thread pays it, not the pipeline.
- At 100 Mbit/s a block fills in 84 ms, so the slowest usual write (p99) stays
  well below it on both.
- At 800 Mbit/s, far above any stream, Linux unbuffered no longer keeps up with
  each frame (p99 of the writer's work 40 ms), without ever running out of
  buffers.
- An I/O thread shortens the writer's own work here too, and changes nothing in
  the writes. Not taken, for the reasons above.

The app keeps unbuffered as the default on the three systems and lets the user
choose (ADR-0414).
