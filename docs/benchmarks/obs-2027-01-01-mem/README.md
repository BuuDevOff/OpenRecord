# System memory, launch and stop: what was read on 2027-01-01

Raw data and method of the work reported in [report.md](report.md). Same
computer as [obs-2026-12-31](../obs-2026-12-31/README.md): GeForce RTX
3090 Ti, Windows 11, the clip on a 1920×1080 display at 60 Hz, gate
`--calm 11 --busy 13`.

## State of the figures

The owner's own Open Record and OBS Studio were open on the computer for
the whole session. The harness does not measure beside them, and that
gate was kept: **no pass of the comparison was made**, before or after.
What is here is what could be read without one:

| Folder | What | How far it can be trusted |
|---|---|---|
| `attribution/` | the committed regions of Open Record 6f49e8a5 at rest, while recording 1080p60 and after the stop (`tools/memory/inside.py snap`) | one run, made beside the owner's Open Record with the gate lifted by hand for that run: good for what the memory *is*, not a figure to compare or publish. The window took 1042 ms that time |
| `nvenc-buffers/` | the regions of a test process holding one 1920×1080 NVENC encoder open, with two spare output buffers then one (`an_open_encoder_is_held_for_its_memory_to_be_read`, read by `tools/memory/regions.py`) | one run each, no window, nothing else in the process: the difference is three buffers against two, to the byte |
| `device-phases/` | private bytes, working set and threads of a test process as it makes a device, probes NVENC, opens and closes an encoder, drops the device; and as it makes and drops a second and a third device (`phases.rs.txt` is the first of the three temporary tests, not in the tree) | one run each, no window, read from outside once a second, lowest value of each step |
| `handles/` | the handles of the headless test process by type through a run, lowest of each fifth, with the stop's stages and the threads the handles point at (`tools/memory/handles.py`): before (100 and 400 recordings, without sound, with no recording), with Media Foundation kept, and after both fixes (200 and 400) | one run each; counts, not times |
| `heap-headless/` | what the heap gained between the eleventh recording and the hundredth, and what one recording adds, by call site (`--features heap-sites`, `tools/memory/heap_sites.py`) | one run, before the hub's fix |
| `headless-stops/` | a hundred recordings with sound stopped in one process, no window, WARP and Microsoft's software H.264 (`many_recordings_with_sound_stop_whole_and_leave_the_memory_flat`): two runs while the computer was busy, then after, before, after, before | it ranks before and after; it is not the NVENC path and not a calm computer, so it is not the figure of the target |
| `tap-rings/` | third round, no window: one headless recording a run with the routing a profile starts with or the six-track one, read for 12 s by `tools/memory/thread_cost.py` (wakes and cycles of each thread, private bytes, working set). `runs.jsonl.txt`: before (G) and after (I) the two rings of ADR-0484; `threads-starting-routing.txt`: every thread, three runs; `frame-one-allocation.txt`: the taps thread before and after a5f81d9c; `tip-against-start.txt`: the sound threads at 770290f0 and at a5f81d9c; `stops-start-and-tip.txt`: a hundred stops each, both routings; `stops-each-start-its-own-moment.txt`: the same with a wait before each recording (tried, not kept); `loaded-sixty.txt`: sixty recordings with every core busy; `resting-mix-*.txt`: with and without the mix a stream would carry (a probe, not committed) |

## What to run once the computer is free

The builds are made from the commits named in the report. Nothing else is
needed than the harness of `tools/bench/compare` (its `launch`, `solo`,
`cycles` and `soak` steps) and, for what it lacks, `tools/memory`:

```text
# where the memory is, with the code of each block of the heap
python tools/memory/inside.py --work W --openrecord HEAP.exe --clip CLIP --display D --slots=S snap
python tools/memory/heap_sites.py HEAP.exe W/heap.recording.txt --diff W/heap.rest.txt
# where a start goes
python tools/memory/inside.py --work W --openrecord NEW.exe ... launch 5
# each change alone, six passes, then the ten passes beside OBS and the base
python tools/bench/compare/compare.py --work W --openrecord NEW.exe --against OLD.exe ... --runs 6 launch table
python tools/bench/compare/compare.py --work W --openrecord NEW.exe --against BASE.exe --obs OBS ... launch solo table
# a hundred recordings, and the growth run (two hours by default; ten minutes: --soak-seconds 600)
python tools/bench/compare/compare.py --work W --openrecord NEW.exe --obs OBS ... --runs 1 cycles soak table
```

`HEAP.exe` is `cargo build --release -p openrecord-desktop --features
heap-sites` with `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` and
`CARGO_PROFILE_RELEASE_STRIP=none`.
