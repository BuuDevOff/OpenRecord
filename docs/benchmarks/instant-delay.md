# Instant Delay: how to run B1 to B13

`TASK.md` 17.11a, S-09 of [`../benchmarks.md`](../benchmarks.md), scenarios
of [`../architecture/instant-delay.md`](../architecture/instant-delay.md)
§ 15. **None of this has been run.** It needs a game, a person at an idle
machine and the release app; the budgets of § 15 stay targets until then.

## What the machine needs

- The release build of one commit, written down with the results.
- A game with a built-in benchmark, or a demo that replays the same
  sequence. The same settings in every run; no frame cap; V-Sync off.
- PresentMon (Intel's, from its GitHub releases) for frame times. The
  owner installs it; nothing in the repository does.
- FFmpeg, for the receivers. They stay on this machine:

  ```text
  ffmpeg -hide_banner -listen 1 -i rtmp://127.0.0.1:19351/live/bench -c copy -f null -
  ffmpeg -hide_banner -listen 1 -i rtmp://127.0.0.1:19352/live/bench -c copy -f null -
  ```

- In the app: one **Custom server** channel per receiver
  (`rtmp://127.0.0.1:19351/live`, key `bench`), display capture of the
  game, 1920×1080 at 60 fps, 6000 kb/s, a 2 s keyframe interval, one
  sound source. Settings > Instant Delay > Storage on **Competitive**.
- Everything else closed. Write down the Windows build, the GPU and its
  driver, the processor, the memory, the drive the delay file folder is on
  and the drive the game is on, and the encoder the Output page names.

## The scenarios

A run is a 30 s warm-up, then 300 s measured, then the stop. In B3 to B8
the measured part starts when the quick control reads **Protected**, so a
run of B8 lasts over 25 minutes.

| ID | Do this |
|----|---------|
| B1 | The game alone; Open Record closed |
| B2 | Go live to one receiver with no delay |
| B3 to B8 | As B2, with the delay at 15, 30, 120, 300, 600 and 1200 s |
| B9 | As B5; every 10 s turn the delay off, then on, from the quick control |
| B10 | Two receivers, **One delay each**: 30 s and 600 s |
| B11 | As B5, recording at the same time |
| B12 | As B5, with the replay buffer on |
| B13 | As B5, with the delay file folder on a small partition; fill it with `fsutil file createnew` while live |

Five runs of each, alternated (B2, B5, B8, B2, ...) rather than one
scenario after the other, so that a machine warming up does not favour
one. A run whose system CPU outside the game and Open Record goes above
5 % is redone.

## What to record

Process counters, once a second, while the measured part runs:

```text
typeperf "\Process(openrecord)\% Processor Time" "\Process(openrecord)\Private Bytes" "\Process(openrecord)\Working Set" "\Process(openrecord)\Thread Count" "\Process(openrecord)\IO Write Bytes/sec" "\Process(openrecord)\IO Read Bytes/sec" "\Memory\System Cache Resident Bytes" "\Processor(_Total)\% Processor Time" "\GPU Engine(*)\Utilization Percentage" "\GPU Process Memory(*)\Dedicated Usage" "\PhysicalDisk(_Total)\Avg. Disk sec/Write" -si 1 -sc 300 -f CSV -o B5-run1.csv
```

Frame times of the game (PresentMon 2.x; check its `--help`, the options
change between versions; the name of the executable in place of
`game.exe`):

```text
PresentMon.exe --process_name game.exe --timed 300 --output_file B5-run1-frames.csv
```

And by hand: the seconds from Go Live to **Protected**, the delay the
quick control reads against the one asked, the frames each receiver
counted, and for B9 and B13 what the control said.

"% Processor Time" of a process is a percent of one core: divide by the
number of logical processors before comparing it with the budgets.

## Where it goes

`bench-results/instant-delay/<machine>/<commit>/`, one CSV pair per run
named as above, and `conditions.md` with the list of the first section.
Then a table in `docs/benchmarks.md`: for each scenario the median and
the interquartile range of the runs, and the difference from B2 for each
row of the budget table of § 15. A difference smaller than the spread of
B2's own runs is reported as not distinguishable from noise, not as zero.
Each budget is then confirmed, or changed to what was measured with the
reason.

## Measured apart, without a game

These are component figures from tests on one shared machine. They do not
answer a row above.

- The ring file's reads and writes with a 60 Hz frame-time proxy:
  [`delay-ring-io.md`](delay-ring-io.md).
- Decoding, mixing and encoding a track that keeps a source live:
  0.72 % to 1.08 % of one core per destination (ADR-0243).
- Hand-over and delivery times of a 1080p60 stream at 12 Mbit/s with a
  stalled destination beside: printed by
  `cargo test --release -p openrecord-storage --test delay_isolation -- --nocapture`.
- Memory held over 2, 8 and 24 simulated hours at 20 minutes: about
  5.5 MiB, `crates/storage/tests/delay_long_session.rs`.
