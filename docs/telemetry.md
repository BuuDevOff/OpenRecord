# What the statistics hold

Everything Open Record can send about how it runs, field by field
([ADR-0369](adr/0369-telemetry-version-2.md)), and what a crash or error
report holds.

**Nothing is measured or sent before you say yes**, in every version
([ADR-0377](adr/0377-telemetry-only-after-a-yes.md)). When it first opens,
Open Record asks once, with a Yes and a No. Closing it without an answer sends
nothing, and it asks again at the next start.

A yes allows the three below, from then on. Settings > Privacy has a switch
for each, at any time. A no deletes what waited to be sent.

**An alpha or a beta opens only while the three are allowed**
([ADR-0380](adr/0380-an-alpha-needs-its-reports.md)). After a no nothing is
sent, and a page asks again in place of the app. Stable versions leave the
choice.

- [Crash and error reports](#crash-and-error-reports)

- [Performance statistics](#performance-statistics): one summary for each
  recording or stream.
- [Usage statistics](#usage-statistics): counts added up on your computer,
  sent as you use the app.
- [What is never sent](#what-is-never-sent)
- [What is not measured](#what-is-not-measured), and why.

A value that could not be measured is `null`, never zero.

## Crash and error reports

| Field | Meaning |
|---|---|
| `event` | `crash` or `error` |
| `version`, `os`, `part` | Open Record's version; `windows-10`, `windows-11` or `other`; the part of the app |
| `message`, `trace` | What failed and where in the program, without quoted texts, paths, keys and your account's name |
| `log` | The last lines of the log: the words written in the program, numbers and a few fixed words. The text of the errors, which can hold a name you typed, is taken out |

An error is something Open Record got wrong. What it expects and tells you
about is no error and is not sent: a disk that is almost full, a folder that is
not there, a device unplugged, a network gone, a window that is minimised
([ADR-0417](adr/0417-only-errors-are-reported.md)). Those are warnings: they
stay in the log, whose last lines come with a report.

Crashes go at the next start, errors as they come, twenty for each run at
most. The server keeps them for 90 days without your address.

## Levels

| Level | Adds | Read every |
|---|---|---|
| Standard | Everything below except the timeline | 5 s |
| Advanced | `timeline`: the averages of five figures, minute by minute | 5 s |
| Diagnostic | The same, every ten seconds. Goes back to Standard by itself after 24 hours | 1 s |

A timeline holds 720 points at most. Past that, points are averaged two by
two and stand for twice the time.

## Performance statistics

A summary covers one recording or stream, or the part of it that kept the
same encoder settings. It needs 30 seconds and three readings. Pauses and
the sleep of the computer do not count.

### Header

| Field | Type | Meaning |
|---|---|---|
| `event` | `performance` | |
| `schema` | `2` | Version of this format |
| `id` | 32 hexadecimal digits | Drawn at random for this summary alone, so that one sent twice is counted once. The server does not show it, and two summaries never share one |
| `level` | `standard`, `advanced`, `diagnostic` | |
| `app.version` | SemVer | |
| `app.arch` | `x86_64`, `aarch64`, `other` | |
| `app.startup_ms` | whole or null | From the start of the program until it is ready to open its window, for this run |

### `system`

| Field | Type | Origin | Cost |
|---|---|---|---|
| `os` | `windows-10`, `windows-11`, `other` | `RtlGetVersion` | once a session |
| `build` | whole or null | The same | once |
| `power` | `mains`, `battery` or null | `GetSystemPowerStatus` | once |
| `remote` | boolean or null | `GetSystemMetrics(SM_REMOTESESSION)` | once |
| `displays` | whole or null | `GetSystemMetrics(SM_CMONITORS)` | once |
| `refresh_hz` | whole or null | The fastest display, `EnumDisplaySettingsW` | once |

### `hardware`

| Field | Type | Origin | Cost |
|---|---|---|---|
| `cpu` | name or null | `cpuid` | once |
| `cores` | whole or null | `GetLogicalProcessorInformationEx` | once |
| `threads` | whole or null | Standard library | once |
| `memory_gib` | whole or null | Installed memory, rounded | once |
| `gpu`, `gpu_memory_gib`, `gpus`, `driver` | name, whole, whole, version, or null | DXGI, the first card. It may not be the one that encodes when `gpus` is above 1 | once |

### `session`

| Field | Type | Meaning |
|---|---|---|
| `seconds` | whole | Time measured |
| `samples`, `sample_seconds` | whole | Readings, and the time between two |
| `record`, `stream` | boolean | What it was |
| `ended` | `stopped`, `changed`, `split`, `closed` | Stopped; the encoder settings changed; past 12 hours; Open Record was closed |
| `encodes` | whole | Videos encoded at once, at most |
| `destinations` | whole | Live destinations at once, at most |

### `video`

The settings asked of the first video encoded, the program's when it is.

| Field | Type |
|---|---|
| `encoder` | `nvenc`, `windows-hardware`, `windows-software`, `rav1e`, `other` |
| `codec` | `h264`, `hevc`, `av1`, `vp8`, `vp9` |
| `width`, `height`, `fps` | number |
| `bitrate_kbps` | whole, or null for a constant quality |
| `rate_control` | `cbr`, `vbr`, `cq`, `cqp` |
| `preset` | `fastest`, `fast`, `balanced`, `quality`, `slowest` |
| `latency` | `zero`, `low`, `balanced`, `quality` |
| `keyframe_frames`, `b_frames` | whole |
| `pixel_format` | `nv12`, `p010`, `other` |
| `card_refused` | Why the graphics card's encoder, tried first, is not used: `not_listed`, `no_device`, `activate`, `device`, `settings`, `types`, `frames`, `rate_change`, `later`. Null when a card encodes, or when none was tried. From 0.9.0-alpha.5 |

### `scene`

Counts at the end of the session, or null. Never a name, a text or a path.

| Field | Meaning |
|---|---|
| `scenes`, `items`, `hidden`, `filters` | Scenes of the collection; items, hidden items and filters of the scene on air |
| `sources` | How many sources of each kind the collection has: `display`, `window`, `camera`, `image`, `video`, `browser`, `text`, `color`, `other` |

### `features`

| Field | Type | Meaning |
|---|---|---|
| `clips` | boolean or null | The clip buffer was on |
| `delay_seconds` | whole or null | The Instant Delay asked for, 0 for none |
| `plugins` | whole or null | Plugins installed |

### `counts`

Whole numbers over the session, or null.

| Field | Meaning | Origin |
|---|---|---|
| `frames_encoded` | Pictures every encoder took | Encode loop |
| `frames_repeated` | Pictures given twice because nothing new came: normal for a still screen | Canvas pacer |
| `frames_superseded` | Pictures given up for another one of the same instant: normal for a source faster than the video | Canvas pacer |
| `frames_late` | Pictures that came after their instant | Canvas pacer |
| `slots_skipped` | Instants left without a picture | Canvas pacer |
| `compositions_failed` | Pictures the canvas could not compose or hand over | Program canvas |
| `encoder_skipped` | Pictures a busy encoder did not take | Encode loop |
| `encoder_over_budget` | Pictures that took longer to encode than they last | Encode loop |
| `stutters` | Gaps between two encoded pictures over one and a half times what a picture lasts | Encode loop |
| `long_stutters` | The same, over four times | Encode loop |
| `keyframes`, `keyframe_bytes`, `video_bytes` | What came out of the encoders | Encode loop |
| `audio_gap_blocks` | Blocks of 10 ms a source did not deliver, over all sources | Audio engine |
| `audio_overrun_frames` | Audio frames dropped because a buffer was full | Audio engine |
| `audio_late_blocks` | Blocks mixed after their deadline | Audio engine |
| `stream_frames_dropped`, `stream_bytes` | Over all destinations | Stream outputs |
| `page_faults` | Memory pages brought in, from the disk or not | `GetProcessMemoryInfo` |

These are read from counters the app keeps anyway: a few memory reads for
each sample. The bytes, the keyframes and the gaps between pictures were
added for this: a few additions for each picture, on the encoder's own
thread, published under a lock it already took.

### `metrics`

Each figure is null, or an object with named statistics:

```json
"cpu": {
  "unit": "percent_total",
  "min": 0.8, "avg": 3.1, "p50": 2.9, "p90": 4.0, "p95": 4.7,
  "p99": 5.6, "p999": null, "max": 5.8, "sd": 0.7, "samples": 318
}
```

A percentile is null when too few samples were read to place it: 2 for the
median, 10, 20, 100 and 1000 for the others. `min`, `max` and `sd` are null
for the figures timed for each picture (the `ms` ones except `stream_queue`),
which are counted in ranges of time: each percentile is the upper bound of
its range, and null past the last one, 250 ms, or 60 pictures for
`frame_interval`.

| Field | Unit | Meaning | Origin |
|---|---|---|---|
| `cpu` | `percent_total` | Open Record's share of all the logical cores together. Times the threads, it is the percent of one core | `GetProcessTimes` |
| `system_cpu` | `percent_total` | The whole computer | `GetSystemTimes` |
| `memory` | `mib` | Memory Open Record committed | `PrivateUsage` |
| `resident` | `mib` | Physical memory it holds, shared pages included | `WorkingSetSize` |
| `system_memory` | `percent` | Physical memory in use on the computer | `GlobalMemoryStatusEx` |
| `gpu`, `system_gpu` | `percent` | The busiest engine of the card, for Open Record and for the computer | PDH `GPU Engine` |
| `gpu_3d`, `gpu_copy`, `gpu_encode`, `gpu_decode` | `percent` | Open Record's share of that engine | PDH |
| `video_memory` | `mib` | Video memory Open Record uses; null on integrated cards | DXGI |
| `handles` | `count` | System objects held open | `GetProcessHandleCount` |
| `fps` | `fps` | Pictures encoded each second by the first video, one value for each sample | Encode loop |
| `video_bitrate` | `kbps` | What all the encoders put out | Encode loop |
| `upload` | `kbps` | What the destinations are sent, protocol included, TLS excluded | Stream outputs |
| `stream_queue` | `ms` | The longest queue waiting for a destination | Stream outputs |
| `compose` | `ms` | Processor time from polling the sources to handing over the picture. Not time on the graphics card | Program canvas |
| `capture_to_output` | `ms` | From a capture to the first composed picture with it | Program canvas |
| `capture_to_preview` | `ms` | From a capture to the preview picture with it, before the screen shows it | Preview |
| `encode` | `ms` | From giving a picture to the encoder to its packet, reordering included | Encode loop |
| `frame_interval` | `ms` | Between two pictures given to the encoder. The 99th percentile gives the "1 % low" | Encode loop |
| `audio_sync` | `ms` | How far the sound the computer plays is from the picture it goes with, before the encoders, one value for each new picture of a display or a window. Null without such a picture or such a sound. The offset you set, a microphone's delay and what a screen or a platform adds are not in it. From 0.9.0-alpha.5 | Program canvas and audio engine |

One reading takes milliseconds on a thread of its own, as the counters of
the graphics card cover every process. None waits for the video, the sound
or the interface.

### `trends`

For `memory`, `resident`, `video_memory` and `handles`: `unit`, `first`,
`last`, and `per_hour`, the slope of the straight line through the samples.
The first five minutes are left out, and `per_hour` is null under twenty
minutes after them. A slope can come from a heavier scene as well as from a
leak.

### `streams`

One entry for each destination, 16 at most: `protocol` (`rtmp`, `rtmps`,
`srt`, `whip`), `platform`, its category only (`gaming`, `social`, `video`,
`regional`, `professional`, `self-hosted`, `other`), and `bytes`,
`frames`, `frames_dropped`, `congestions`, `reconnects`, `failed`. Never an
address, a key or a channel.

### `timeline`

Null at the Standard level. Otherwise `every_seconds`, and the averages of
`cpu`, `gpu`, `memory`, `video_memory` and `fps` over each such period, null
where nothing was read.

### `cost`

What measuring took: `cpu_ms`, processor time of the measuring thread, and
`samples_missed`, readings that came more than a period late.

Measured on one computer on 2026-12-27, at 1080p60 with NVENC: about 0.025 % of
one processor core, and one summary of 5,256 bytes for each recording
([progress log](progress.md)).

## Usage statistics

Open Record adds these up in a file on your computer, sends the totals when
something was done, once a minute at most, then starts again at zero
([ADR-0381](adr/0381-usage-totals-as-they-happen.md)). They also go during a
recording or a stream: a few hundred bytes. With nothing done, the time open is
sent once an hour. Without a connection they add up until there is one. Version
0.1.0-alpha.3 sent them once a week.

| Field | Meaning |
|---|---|
| `event`, `schema`, `id`, `app`, `system.os` | As above, with `usage` and `1`, and without `startup_ms` |
| `days` | Days the totals cover, 1 to 366 |
| `counts.starts` | Times Open Record was started. Not a number of people |
| `counts.first_starts` | 1 when the totals include the first start on this computer |
| `counts.updates` | Starts with another version than the one before |
| `counts.unexpected_ends` | Times it did not end normally: a crash, a forced end or a power cut |
| `counts.recordings`, `counts.streams`, `counts.clips` | Recordings and streams started, clips saved |
| `counts.multistreams`, `counts.multi_encodes`, `counts.delayed_streams` | Streams to several destinations, sessions with several videos at once, streams with an Instant Delay |
| `minutes.open`, `minutes.recording`, `minutes.streaming` | |
| `settings.language`, `settings.theme` | `system`, `en`, `fr`; `system`, `dark`, `light` |

## What is never sent

Your name, e-mail address, system account or computer name; a serial number,
a hardware identifier, a MAC address, an advertising identifier or anything
made to follow one computer; a path, a file name, a window title, the list
of what runs, the name of a game; what is recorded, a picture, a sound, a
chat message; a stream key, a password, a token, a server's address; the
name of a scene, a source, a device, a plugin or a channel, or a text you
typed.

The server sees the network address of the connection, as any server does. It
does not keep it with the reports and the statistics.

## What is not measured

| Asked for | Why not |
|---|---|
| Time on the graphics card for each stage | The timers exist, but reading them back costs time on the card. Tests only |
| Temperature, power, clock, throttling | Needs the maker's library or administrator rights |
| Frozen or black pictures | Needs pictures read back from the card |
| Processor time of each thread | Needs a walk of the system's threads. The app does not know their roles |
| Memory of each buffer, texture and canvas | Nothing counts it. Would need every allocation tracked |
| Allocation failures, evictions, device losses while recording | Reported as errors, not counted |
| Speed and kind of the memory, kind of the disk | Says more about one computer than about the app |
| Round trip, jitter and loss | Known for SRT only, and not carried out of the connection yet |
| Latency up to the viewer | The app cannot see it |
| Hidden or minimised preview, interface freezes | Not counted yet |
| Linux and macOS: graphics card, engines, video memory | No reader yet; the fields are null |
