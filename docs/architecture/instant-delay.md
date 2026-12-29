# Instant Delay Engine — specification

Status: **built in the app up to § 9**, as the "as built" parts say.
Decision record:
[ADR-0089](../adr/0089-dynamic-stream-delay-and-shared-encoded-packet-storage.md)
(accepted). Tasks: `TASK.md` section 17. Owner request of 2026-12-21.

Instant Delay lets a streamer add, raise, lower or remove a broadcast
delay during a live stream, without restarting the stream, the RTMP
connections, the encoder or the app. It targets competitive games
(stream sniping, leaked positions and voice) and live productions.

Every figure in this document marked as a budget or target is a goal to
measure, not a result. Nothing here has been measured.

## 1. Product rules

### 1.1 The limit

| Rule | Value |
|---|---|
| Minimum | 0 s (off) |
| Maximum | **1200 s = 20 minutes**, a final product decision |
| Step | 1 second |
| Not allowed | negative values, fractions of a second, milliseconds, an unlimited mode |

The limit applies in every layer: the domain value, the services, the
UI, configuration and preference files, shortcuts, presets, and any
future API, Stream Deck integration or plugin. Public and saved values
are whole seconds. Inside the pipeline, timestamps keep the media
clock's full precision; the limit is never a reason to round them.

The limit is on the delay Open Record adds. Network latency and the
platforms' own latency (ingest, transcoding, player buffers) come on
top and are shown separately. Storage margins (whole GOPs, queues)
never let the configured delay exceed 1200 s.

### 1.2 Entry in seconds or minutes

Two synchronized entry modes:

- **Seconds:** a whole number from 0 to 1200.
- **Minutes and seconds (MM:SS):** minutes 0 to 20, seconds 0 to 59,
  and 20 minutes only with 00 seconds (20:00 is the maximum).

| Seconds | MM:SS |
|---|---|
| 0 | 00:00 |
| 1 | 00:01 |
| 15 | 00:15 |
| 30 | 00:30 |
| 45 | 00:45 |
| 60 | 01:00 |
| 90 | 01:30 |
| 120 | 02:00 |
| 180 | 03:00 |
| 300 | 05:00 |
| 600 | 10:00 |
| 900 | 15:00 |
| 1199 | 19:59 |
| 1200 | 20:00 |

Switching mode never changes the value. The control offers a unit
switch, direct entry, a slider by the second, step buttons, keyboard
use, immediate validation (a partial entry while typing is kept as
text and not applied until it is valid), the preferred unit saved, and
an Apply step that can be made automatic.

### 1.3 Presets

Built in: OFF, 15 s, 30 s, 45 s, 1 min, 1 min 30 s, 2 min, 3 min,
5 min, 10 min, 15 min, 20 min, Custom. User presets can be added,
renamed and bound to a shortcut; each holds whole seconds within the
limit.

### 1.4 Terms

| Term | Meaning |
|---|---|
| Target delay | The delay the user asked for. |
| Built delay | How far behind capture the output currently is. |
| Effective delay | The built delay at the last splice, between the target and the target plus one GOP. |
| Building | The phase in which filler plays and the built delay grows toward the target. |
| Protection requested | The user turned protection on with a delay. |
| Protection active | Every packet leaving for a protected destination satisfies the leak guard (§ 6). |
| Output latency | Built delay plus Open Record's own queues. |
| Network and platform latency | Outside Open Record; estimated or unknown, never added to the target. |

The UI never shows protection as active while it is only requested.

## 2. What exists and what is reused

Read in the code on `main` at `26141b7`, 2026-12-21.

| Component | Where | Reuse |
|---|---|---|
| `EncodedPacket` (shared `Bytes`, pts/dts, keyframe flag) | `crates/application/src/ports/encoding.rs` | stored as is, plus store metadata; the frozen port does not change |
| Codec configuration per session | `VideoEncoder::codec_config`, `ProgramVideo` | kept per epoch in the store |
| Program pipeline and fan-out thread | `services/program_output.rs` (ADR-0072, ADR-0075) | the store is fed from the fan-out with a non-blocking hand-off |
| Lanes, congestion policy, workers | `services/streaming.rs`, `streaming/queue.rs`, `streaming/worker.rs` (ADR-0023) | unchanged for delay 0; a cursor feeds a delayed lane |
| RTMP connection, rebasing, sequence headers | `crates/streaming/src/connection.rs` | unchanged; the output timeline keeps its DTS monotonic |
| `Timestamp`, `FrameRate`, `MediaClock` | `crates/media-core/src/time.rs` | exact offsets for splices; capture times from the app-wide clock |
| Encoded-packet rebasing | `RecordBranch::rebased` | precedent for the output timeline |
| Pause timeline | `services/pause.rs` | precedent for cutting spans (it works on raw frames, not packets) |
| Disk space guard, monitor, emergency reserve | `services/disk_space_*`, `ports/emergency_reserve.rs` (ADR-0084) | space check before activation and while running, once wired (8.4b) |
| Atomic preference writes, format 7 | `crates/storage/src/preferences.rs` | delay settings and presets (a format bump) |
| Global hotkeys port | `ports/global_hotkeys.rs` (ADR-0065) | shortcuts, once an OS adapter exists |
| Telemetry metrics | `crates/telemetry/src/metrics.rs`, `media.rs` | delay and I/O metrics |
| Transport bar | `crates/ui/src/views/production/transport.rs` | the quick control |
| Settings: Recovery page ("Replay buffer, disk reserve and recovery journal") | `crates/ui/src/views/settings` | storage settings next to the replay buffer |

Not built on that day, and in the app since: the replay buffer (8.3,
ADR-0121), global hotkeys on Windows (ADR-0248), per-destination audio
mixes in the stream (9.4b, ADR-0152), Record and Go Live on one encoder
(9.6c, ADR-0090), SRT and WHIP (9.2c, ADR-0312).

## 3. Architecture

### 3.1 Overview

```mermaid
flowchart LR
    CAP[Capture] --> CAN[Canvas and GPU composition]
    CAN --> ENC[Encode loop]
    AUD[Audio engine and streaming mix] --> AENC[AAC encoder]
    ENC --> FAN[Fan-out thread]
    AENC --> FAN
    FAN -->|delay 0| LANE0[Lane: private server]
    FAN -->|blocking, bounded| REC[Recording muxer]
    FAN -->|try_send| HAND[Bounded hand-off]
    HAND --> WR[Store writer thread]
    WR --> STORE[(Shared encoded packet store)]
    STORE --> SCH[Delay scheduler thread]
    SCH --> GUARD[Leak guard]
    GUARD --> LANE1[Lane: Twitch]
    GUARD --> LANE2[Lane: YouTube]
    STORE --> RB[Replay buffer cursor]
    LANE0 --> NET[RTMP workers]
    LANE1 --> NET
    LANE2 --> NET
```

### 3.2 Packet flow

```mermaid
sequenceDiagram
    participant F as Fan-out
    participant H as Hand-off queue
    participant W as Store writer
    participant S as Store
    participant C as Scheduler cursor
    participant G as Leak guard
    participant L as Lane
    F->>H: try_send(packet, capture time)
    Note over F,H: never waits, and a full queue is recorded as a gap
    H->>W: packet
    W->>S: append record (epoch, times, flags, payload, checksum)
    loop every release time
        C->>S: read next record
        C->>C: map to output timeline
        C->>G: packet, capture time
        G->>L: forward when capture time + delay <= now
    end
```

### 3.3 Circular storage

```mermaid
flowchart LR
    subgraph RING[Preallocated ring file]
        B0[Block 0] --> B1[Block 1] --> B2[Block 2] --> B3[...] --> BN[Block N]
        BN -.wraps.-> B0
    end
    W[Writer position] --> B2
    OLD[Oldest retained block] --> B0
    IDX[RAM: keyframe index and block index] --- RING
```

Each block (about 1 MiB, sector aligned) holds records with inline
headers and a checksum. The writer advances; a block is reused only
when no cursor needs it and it is older than the retention. A cursor
that would read an overwritten block learns it from the block's
sequence number and goes to the fallback; it never reads stale data as
if it were current.

### 3.4 Replay buffer on the same store

```mermaid
flowchart LR
    STORE[(Shared store)] --> D1[Cursor: Twitch at now - 120 s]
    STORE --> D2[Cursor: YouTube at now - 90 s]
    STORE --> RB[Replay buffer: last 15 s]
    RB -->|save| CLIP[Clip writer, off the streaming threads]
    STORE --> SKIP[Skipped span saved as clip]
```

The replay buffer (8.3) is a reader: "save the last N seconds" takes a
snapshot of positions from the keyframe at or before now − N and writes
a file through the muxing port. With no delay active, the replay buffer
alone keeps the store awake with a RAM window only.

As built (17.2d, ADR-0121's revision): the replay buffer is a cursor of
a store whose RAM medium is its memory cap, and reads its window with
`PacketStore::keyframe_at_or_before`, `PacketStore::keyframe_from` and
`Cursor::skip`; the window code needs only a `PacketStore`, an epoch
and a floor position. On the program's pipeline that store is the one the
delay uses (`ReplayBuffer::begin_shared`): the replay holds it awake in
memory of its cap's size, the delay's storage replaces that memory while a
delay runs, long enough for both, and no packet is stored twice. The
recorded audio tracks the stream does not carry are stored after the
stream's, only while the replay holds the store.

### 3.5 Independent readers

```mermaid
flowchart TB
    W[Writer: newest record] --- P0
    P0[now] --> P1[now - 60 s: TikTok cursor]
    P1 --> P2[now - 90 s: YouTube cursor]
    P2 --> P3[now - 120 s: Twitch and Kick share a position]
    P3 --> P4[retention limit: largest delay + GOP margin]
```

Cursors at the same position share their read-ahead. Retention follows
the slowest active cursor and never exceeds 1200 s of content plus the
margin. A cursor that falls behind retention (a stalled destination)
cannot pin blocks: it is told it was overrun and goes to the fallback.

### 3.6 Concurrency boundaries

```mermaid
flowchart LR
    subgraph RT[Real-time, never blocked by the store]
        CAPT[Capture] --> CANV[Canvas] --> ENCT[Encode] --> FANT[Fan-out]
        AE[Audio engine]
    end
    subgraph IO[Store threads]
        WRT[Writer: blocking file I/O, low I/O priority]
        SCHT[Scheduler: timed waits, one for all cursors]
    end
    subgraph NETT[Existing]
        LW[Lane workers]
    end
    FANT -->|try_send, bounded| WRT
    SCHT -->|bounded lane queue| LW
    UI[UI and commands] -->|one-slot mailbox| SCHT
```

| Thread | Exists | Blocks on | Must never block |
|---|---|---|---|
| Fan-out | yes | the recording's bounded send (today) | on the store: `try_send` only |
| Store writer | new, only while active | file writes | the fan-out |
| Delay scheduler | new, only while active | timed waits, read-ahead | the lanes (bounded push, existing policy) |
| Lane workers | yes | sockets | unchanged |

### 3.7 Layers

| Part | Layer | Crate |
|---|---|---|
| `StreamDelay` (0..=1200 s), MM:SS parsing, presets, state types | Domain | `openrecord-domain` |
| Controller, scheduler, cursors, output timeline, leak guard, fallback | Application service | `openrecord-application` |
| Packet store port | Application port (new) | `openrecord-application` |
| Ring file adapter and platform I/O | Adapter | `openrecord-storage` |
| Metrics | Adapter | `openrecord-telemetry` |
| Quick control, Settings, presets, shortcuts | UI | `openrecord-ui` |
| Wiring, folder, disk space monitor | Composition root | `openrecord-desktop` |

No layer rule of ADR-0002 changes, and `xtask check-architecture` must
keep passing. The frozen ports (`encoding.rs`, `muxing.rs`,
`program.rs`) are not changed by this design.

## 4. Store model

### 4.1 Record

| Field | Type (indicative) | Why |
|---|---|---|
| epoch | u32 | encoder session and codec configuration |
| track | u8 | video or audio track index |
| flags | u8 | keyframe |
| pts, dts | i64 ticks + u32 time base | the packet's own timestamps |
| capture time | i64 ns, media clock | the leak guard and the delay |
| length | u32 | payload size |
| checksum | u32 (CRC-32) | detects a torn or corrupt record |
| payload | bytes | copied once from the packet |

The epoch table keeps each epoch's codec configuration (avcC, hvcC or
av1C, AudioSpecificConfig) and frame rate.

### 4.2 Sizing

`storage_bytes = total_bitrate_bits_per_second × delay_seconds / 8`

Video alone, decimal units (1 MB = 10⁶ bytes):

| Bitrate | 1 min | 5 min | 10 min | 20 min |
|---|---|---|---|---|
| 4 Mbit/s | 30 MB | 150 MB | 300 MB | 600 MB |
| 6 Mbit/s | 45 MB | 225 MB | 450 MB | 900 MB |
| 8 Mbit/s | 60 MB | 300 MB | 600 MB | 1.2 GB |
| 12 Mbit/s | 90 MB | 450 MB | 900 MB | 1.8 GB |
| 20 Mbit/s | 150 MB | 750 MB | 1.5 GB | 3 GB |
| 30 Mbit/s | 225 MB | 1.125 GB | 2.25 GB | 4.5 GB |
| 50 Mbit/s | 375 MB | 1.875 GB | 3.75 GB | 7.5 GB |

Add: the audio track (160 kbit/s is 24 MB in 20 min), record headers
(about 40 bytes per packet: about 4 MB in 20 min at 30 fps with audio),
whole GOPs of margin at each end (2 × 2 s at the profile's maximum
rate), and block padding. VBR profiles are sized from their maximum
rate and buffer size, never their average. Retention is the largest
active delay, so a 24 h stream with a 20 min delay keeps 20 minutes.

The UI shows before activation: space needed, space free on the chosen
volume, estimated write and read rates, estimated data written per hour
(6 Mbit/s writes 2.7 GB per hour of streaming), and the memory budget.

### 4.3 Memory model

Process memory is counted as private bytes. The OS file cache, mapped
views, and memory held by consumers (packets still in lane queues) are
reported separately.

The 16 MiB competitive budget, checked against bitrates:

| Part | Budget | Holds | Holds at 50 Mbit/s? |
|---|---|---|---|
| Write blocks | 4 MiB | 4 × 1 MiB blocks: about 5 s at 6 Mbit/s | 0.67 s; enough for sequential writes if the disk keeps up, not for a slow disk |
| Read-ahead | 4 MiB | 2 cursors × 2 MiB | one keyframe can be over 1 MiB; still fits |
| Prefetch for splices | 2 MiB | the next keyframe for a splice | a 50 Mbit/s keyframe may need more |
| Indexes | 1 MiB | 600 keyframe entries and 7,500 block entries (20 min at 50 Mbit/s) | yes |
| Hand-off queue | 4 MiB | about 2.5 s at 6 Mbit/s with seven audio tracks | 0.6 s: a disk stall longer than that makes a gap |
| Metadata | 1 MiB | epochs, cursor state | yes |
| Margin | none left | | |

Conclusion: **16 MiB is plausible for one profile up to about
20 Mbit/s with one or two distinct cursor positions, in SSD-first
mode.** It is not compatible with RAM-only beyond about 10 to 15 s at
6 Mbit/s, nor with 50 Mbit/s against a disk that stalls for seconds,
nor with many divergent cursors. The app computes the needed budget
from the profile and the cursors and says when it exceeds 32 MiB,
before activation. A per-packet RAM index is rejected: at 60 fps with
audio, 20 minutes is about 128,000 packets, over 3 MB at 24 bytes each.

### 4.4 Storage modes

| Mode | For | Process memory | Disk |
|---|---|---|---|
| RAM only | delays of a few seconds, or a user-chosen cap outside Competitive | grows with the delay | none |
| SSD first | Competitive, any delay | bounded (§ 4.3) | ring file |
| Hybrid | Balanced; replay buffer next to a delay | bounded RAM window plus the file | ring file |

Platform I/O is chosen by benchmark, not up front: on Windows
overlapped I/O or a dedicated thread with unbuffered writes
(`FILE_FLAG_NO_BUFFERING`, sector-aligned blocks) and a low I/O
priority hint; on Linux io_uring or a thread with `O_DIRECT`; on macOS
a thread with `F_NOCACHE`. Each is measured for frame times and system
cache growth. The ring file is preallocated (with the disk space
monitor's check), deleted at stop, and removed at the next start if a
crash left it.

As built (17.10b, ADR-0302): the Instant Delay page of Settings chooses
the profile (Competitive or Balanced), the mode outside Competitive, a
memory budget and a largest file, and shows what the longest delay would
take at the highest rate the encoder settings allow. The app's storage
follows them at the check and at the start; a delay over a budget is
refused in words.

## 5. Timeline and synchronization

Two time lines exist: the **capture timeline** (pts and capture time
of each stored packet) and each cursor's **output timeline**, which is
continuous and monotonic. Output timestamps are
`stored timestamp + segment offset`; the offset changes only at a
splice and is computed in exact ticks so the first output DTS of a new
segment is the previous output DTS plus one frame duration. Offsets
never accumulate rounding: they are recomputed from exact values at
each splice, so a 24 h session does not drift.

| Case | Without re-encoding | Needs audio work | Needs video work | Needs another encoder |
|---|---|---|---|---|
| Filler from stored content of the same epoch | yes | no (or silence) | no | no |
| Resume delayed content | yes, at a keyframe | no | no | no |
| Instant Skip | yes, at a keyframe | no | no | no |
| GOP-tail catch-up | yes | drop matching AAC frames | no | no |
| Splice across epochs | only if the platform accepts new sequence headers | no | no | no, otherwise slate |
| Time-stretched catch-up, slow motion | no | decode, stretch with pitch correction, encode | decode, retime or interpolate, encode | yes |
| REPLAY marker on the picture | no | no | composition | yes |

Rules:

- Video splices only at stored keyframes; with no B-frames (today's
  setting) every frame after a keyframe depends only on earlier ones.
  If a profile enables B-frames, PTS − DTS is kept and splices stay at
  closed-GOP keyframes; open GOPs are not spliced.
- Audio splices at AAC frame boundaries (1024 samples, 21.33 ms at
  48 kHz), the nearest one not newer than the video splice; the
  difference is kept under one audio frame. A short fade is impossible
  without re-encoding; a splice may click, which the tests measure.
- AAC priming: the Media Foundation encoder measured 0 samples of delay
  (ADR-0022); the store keeps whatever a profile reports so splices
  stay aligned.
- Rounding of a splice always goes toward older content: the effective
  delay is never below the target.
- Frame rates tested where the pipeline supports them: 23.976, 24, 25,
  29.97, 30, 50, 59.94, 60 and 120 fps; 44.1 and 48 kHz audio; H.264
  and HEVC through NVENC, AV1 through rav1e (custom servers only over
  RTMP today).

### 5.1 Output timeline and splice rules as built (17.4a, 17.4b)

Code: `crates/application/src/services/delay_timeline` (ADR-0213).
Pure application code over an abstract packet description, so it does
not depend on how the store lays out its records. The cursor feed of
§ 5.2 runs it over the store.

**The timeline.** `OutputTimeline` serves one cursor and one
connection. It is made from a `TimelineLayout`: the epoch whose
sequence headers the connection sent, the video track's time base and
frame rate, and each audio track's time base and sample rate. The
cursor starts each segment with `splice(keyframe)` and feeds the
segment's packets to `map(packet)`, which answers `Send` with the
output PTS and DTS, `Skip` (`BeforeSplice` or `Overlap`), or an error.

- Every packet of a segment moves by one exact shift, on every track,
  so PTS − DTS and the stored A/V alignment are kept.
- The shift is a whole number of video frames, recomputed at each
  splice from exact values in one common unit (the least common
  multiple of the time bases and frame durations). The keyframe's
  output time is the nearest whole frame to one frame after the last
  video packet sent, and after every presentation time sent. A stored
  grid of frames therefore stays on one output grid, even in a time
  base where a frame is not a whole number of ticks (nanoseconds at
  60 fps), and rounding of stored ticks never adds up.
- The first segment has a shift of zero: a cursor at the head of the
  store sends the encoder's own timestamps.
- Audio of a new segment starts at the AAC frame that covers the video
  splice. Frames that end at or before the splice are skipped
  (`BeforeSplice`). Frames that would overlap audio already sent are
  skipped too (`Overlap`). The audio splice thus leaves a gap shorter
  than one AAC frame and never an overlap. The audio content switches
  within one AAC frame after the video splice. Because the old
  segment's last frame usually runs past the cut, the covering frame is
  often skipped as `Overlap`, and the new segment's first audio frame
  may start up to just under two frames after the video splice.
  When the audio sent runs more than one AAC frame past the video sent
  (an encoder that reorders frames), the shift also takes the whole
  frames that keep that bound, and the video leaves the gap. When audio
  is stored ahead of the video, the old segment's audio has gone out
  ahead of the cut, so the first audio frame may start up to two frames
  plus that lead after the splice (49.3 ms measured at 59.94 fps, 48 kHz
  and a 30 ms lead), until the cursor ends the old segment's audio at
  the cut (duty 3 below).
- Refused, with the timeline left as it was: a splice at a packet that
  is not a video keyframe, a packet or keyframe of another epoch
  (`EpochMismatch`: new sequence headers or the slate, § 8.2), a
  segment whose first video packet is not its keyframe, a packet out of
  order within its track, an unknown track, and a timestamp past 64
  bits.

**Splice rules** (`delay_timeline::splice`):

- `latest_keyframe_not_newer(keys, epoch, release_bound_ns(now, delay))`
  gives the resume point after filler, the target of an Instant Skip
  and the seek of a lane that reconnects. It picks the latest keyframe
  of the connection's epoch captured at or before `now − delay`, so the
  effective delay lies between the target and the target plus one GOP.
  It answers `OtherEpochOnly` when only another epoch qualifies and
  `NotFound` when nothing does, never a silent fallback.
- `first_keyframe_not_older` gives the keyframe where a cursor holds
  when the delay grows.
- `audio_splice_frame` gives the AAC frame that covers a video splice:
  the nearest frame start not newer than it, within one frame. It is
  compared exactly across time bases.

**Where the store plugs in.** The store of 17.2a
(`services/packet_store`) holds everything the timeline reads:

| Timeline input | From the store |
|---|---|
| `TimelinePacket` | `TimelinePacket::from_timestamps(layout, epoch.get(), track, is_keyframe, pts, dts, capture)` for each `StoredPacket` read. It refuses a timestamp in another time base than its track's, because rescaling would round. |
| `Track` | The epoch's tracks (`PacketStore::epoch_tracks`) in order, by their `TrackIndex`: the `TrackConfig::Video` track is `Track::Video`, the `TrackConfig::Audio` tracks are `Track::Audio(0)`, `Track::Audio(1)` and so on. |
| `TimelineLayout` | The connection's epoch. Video: `TrackTiming::video(base, frame_rate)` with `VideoTrackConfig::frame_rate` and the time base the epoch's video packets carry (not `timescale`, which is the muxer's). Audio: `TrackTiming::new(base, frame_samples, sample_rate)` from `AudioTrackConfig` (`TrackTiming::aac` for 1024 samples) and the packets' time base. |
| `KeyframeKey` | `KeyframeEntry::epoch` and `KeyframeEntry::capture` from the keyframe index. `PacketStore::keyframe_at_or_before(at, Some(epoch))` finds the same keyframe; the splice functions also say why there is none. |

The cursor has three duties the timeline cannot check:

1. **Feed each track in stored order.** Per track, the store's order is
   the encoder's order, which is all `map` needs. Store order across
   tracks is arrival order, and the timeline does not depend on it.
2. **Read the covering audio frame.** That frame starts before the
   keyframe, so its record may be stored before the keyframe's record.
   The cursor must read from up to one AAC frame of audio records
   before the keyframe's position, or the keyframe index must also keep
   that frame's position (to settle in 17.4c). If the cursor starts
   exactly at the keyframe's position, the segment's audio starts at
   the first audio record stored after it. The gap then depends on how
   far audio records lead video records in store order, which is not
   measured.
3. **End the old segment's audio at the cut.** After the last video
   frame it sends, the cursor sends the old segment's audio frames that
   start before that frame's presentation end, and no later ones. Those
   frames may be stored after the cut, so the cursor reads on for them
   and drops the later video.

**Verified, on a model only.** Unit tests, plus long random sessions
over a synthetic store with replays, skips, resumes at the held point,
missing frames, B-frames in closed GOPs, other time bases and origins,
and refused keyframes of an older epoch. A simulated 24 h runs at each
frame rate (23.976, 24, 25, 29.97, 30, 50, 59.94, 60 and 120 fps) with
44.1 and 48 kHz audio, about 19,500 splices each. An independent checker
asserts, for every packet sent:

- strictly increasing DTS per track;
- PTS − DTS as stored, and presentation never going back across a
  splice;
- each timestamp within 1.5 ticks of the ideal grid of whole frames:
  no drift;
- an A/V offset under one AAC frame;
- at each splice, an audio gap under one frame and no overlap.

The effective delay stays between the target and one GOP more for
random GOPs and delays from 0 to 1200 s.

Not verified:

- anything beyond the model: one frame grid per session, no timestamp
  jump inside a segment;
- B-frames and other time bases over 24 h (the 24 h runs use video in
  nanoseconds without B-frames; 10-minute random sessions cover the
  rest);
- packets from the real encoders, the real store and the cursor's read
  rule;
- audible clicks at splices;
- how platforms take a timestamp gap of up to one AAC frame in the
  audio;
- the lanes fed by a cursor (17.4c): see § 5.2.

### 5.2 Lanes fed by a cursor as built (17.4c)

Since ADR-0300 the app plays a delayed lane with the controller of § 6
and § 7 instead of this feed; the lane's handover, its seeks and the
rules below are the same.

Code: `crates/application/src/services/delay_timeline/feed.rs`
(`CursorFeed`, `FedLane`) and
`crates/application/src/services/streaming/cursor_lane.rs`
(`StreamingService::start_fed`, `CursorLane`), ADR-0231 (proposed).

- **One feed per destination.** A `CursorFeed` owns a cursor of the
  store, the connection's `OutputTimeline` and one lane. `pump(now)`
  does the work due at `now` on the caller's thread and never waits;
  the delay scheduler drives it in the app (ADR-0258): one thread for
  every feed of a delayed stream, made at Go Live when a delay is set.
- **Seek instead of asking the encoder.** `StreamingService::start_fed`
  hands the delayed destinations' lanes over before any worker starts.
  The producers' pushes leave them out, and a lane's go-live,
  reconnection and resync raise its own seek flag instead of the
  session's keyframe flag. The feed answers with the latest keyframe of
  the connection's epoch captured at or before `now − delay`, and also
  seeks at its first pump and after an overrun. With none it sends
  nothing and reports `NoKeyframe` or `OtherEpochOnly`.
- **Pace.** Each splice fixes the effective delay (`now − keyframe
  capture`, between the target and one GOP more); records leave once
  their capture time plus that delay is reached, so a splice that goes
  back sends no burst and the queue's 700 and 900 ms levels hold.
- **The cursor's duties of § 5.1.** (1) Each track is fed in stored
  order. (2) The covering audio frame: the feed reads from the keyframe
  before the splice, keeps the audio the timeline maps (the covering
  frame and later ones) and pushes it after the keyframe, because the
  lane's queue drops everything before its first keyframe; audio
  captured after the keyframe waits until due. At an epoch's first
  keyframe it reads from the keyframe before of any epoch, or the oldest
  record, and passes over the other epoch's records. (3) The
  old segment's audio is not read past the cut: every splice the feed
  makes today follows a lane that discarded its queue or a cursor that
  lost its place. Instant Skip on a live lane (17.5c) will need it.
- **What holds the feed.** A record of another epoch (`EpochEnded`,
  for the fallback of § 8.2), a gap (video skipped to the next
  keyframe), a record the timeline refuses (counted, left out).

Verified with tests: a real store and a fake lane with a strict DTS
check (`delay_timeline/feed/tests.rs`); the real lanes and workers with
a recording transport (`streaming/cursor_lane/tests.rs`); and
`StreamingService` with `RtmpTransport` to an in-process RTMP server on
loopback that drops the first connection mid-stream
(`crates/streaming/tests/delayed_lane.rs`): both connections start at
stored keyframes at least the delay old, timestamps only grow, nothing
is rejected or dropped, no congestion, no encoder keyframe request.

The scheduler thread over the same RTMP server, with the store written
by the program pipeline's tap, is checked in
`crates/streaming/tests/instant_delay_go_live.rs` (ADR-0258).

Not verified: real ingest servers and platforms, a feed under real time
on a loaded machine (the tests use a simulated media clock), several
delayed destinations on one store (17.8a).

## 6. Changing the delay

### 6.1 Activation

```mermaid
sequenceDiagram
    participant U as User
    participant C as Controller
    participant K as Cursor
    participant G as Leak guard
    participant L as Lane
    U->>C: delay 90 s
    C->>C: boundary T_a = capture time now
    C->>L: purge queued packets captured at or after T_a (option)
    C->>K: start filler at next splice, hold read position at T_a
    loop until built delay reaches 90 s
        K->>G: filler packets (Replay Loop or slate)
        G->>L: forwarded
    end
    K->>K: resume at keyframe with capture time <= now - 90 s
    K->>G: delayed packets
    G->>L: forwarded when capture time + 90 s <= now
    C->>U: protection active, effective delay 90 to 92 s
```

Building 90 s takes 90 s of filler when nothing else fills it. The
protection itself starts at once for everything captured after T_a,
within what Open Record still holds.

### 6.2 Increase

From 60 to 180 s: the cursor stops advancing at its next splice, the
output plays 120 s of filler, then the cursor resumes where it stopped.
Data already stored is reused; nothing is lost.

```mermaid
sequenceDiagram
    participant U as User
    participant K as Cursor at now - 60 s
    participant L as Lane
    U->>K: target 180 s
    K->>K: hold position P at the next keyframe
    loop 120 s of wall time
        K->>L: filler from content already broadcast
    end
    K->>L: resume at P, now 180 s behind capture
```

### 6.3 Decrease and return to live

```mermaid
flowchart TD
    REQ[Lower the delay or return to live] --> CONF{Large drop in protection?}
    CONF -->|yes| ASK[Confirmation]
    CONF -->|no| STRAT
    ASK --> STRAT{Strategy}
    STRAT -->|Instant Skip| SK[Jump to keyframe at now - new delay, rounded older]
    STRAT -->|GOP-tail catch-up| GT[Drop GOP tails until built delay = target]
    STRAT -->|Time-stretch, optional profiles| TS[Decode, speed up, encode]
    SK --> SAVE[Optional: save skipped span as clip, off the streaming threads]
    GT --> DONE[Built delay = target]
    TS --> DONE
    SAVE --> DONE
```

`catch_up_duration = delay_to_remove / (playback_speed − 1)`: removing
60 s at ×1.10 takes 600 s; at ×1.25, 240 s; at ×2, 60 s. GOP-tail
trimming gives an effective speed; dropping 10 % of each GOP is about
×1.11.

### 6.4 Changes during a transition

One-slot mailbox, latest target wins:

| Sequence | Result |
|---|---|
| 0 → 120 → 300 s | filler continues until 300 s are built |
| 300 → 60 → 180 s | one skip, to 180 s |
| 0 → 1200 → 0 s | filler stops; the output resumes at the held position or skips to live, per the return policy and its confirmation |
| on, off, on repeatedly | each command replaces the pending one; idempotent; no queue grows |

### 6.5 Changes while live, as built (17.5b to 17.5e)

Code: `crates/application/src/services/live/delay` (ADR-0300, accepted).
One controller per delayed destination runs on the scheduler's thread; the
quick control's commands reach them through their mailboxes, after the
confirmation, the free space and the plan of the destinations were
checked.

- **Taken on while live.** The lanes leave the producers under their
  queue's lock, the store wakes (or moves to the delay's storage when the
  replay buffer keeps it awake) and the protection starts at the media
  clock read then. What the replay buffer kept fills in. The connection
  and its times go on.
- **Storage that grows.** A raise past the ring file makes a larger one
  and the store's writer moves what is held between two packets, at the
  same positions; the first file goes with its last reader.
- **Going down.** At once or little by little, as the panel's switch says;
  what a skip jumps over is saved when the other switch is on.
- **Stopping.** End Live asks first, then plays out what waits with a
  countdown on its button; pressed again and confirmed, it cuts the stream
  at once (ADR-0413). The panel's stops play out what waits, or save it, for
  the stream or for one channel.
- **Clips.** `Delayed <date> <time>` in the recordings folder, written on
  a thread of its own from a cursor that keeps the span in the store.

### 6.6 Smart Flashback and Smart Skip as built (17.7a, 17.7c)

Code: `crates/application/src/services/delay_flashback` (ADR-0244,
proposed). Pure selection over the store's keyframe index
(`PacketStore::held_keyframes`). `director.rs` answers the controller with
it, one director per destination (§ 6.7).

- **Smart Flashback.** `choose` picks whole GOPs of the connection's
  epoch with no gap inside, all captured before the horizon
  `min(hold, max(T_a, now - D + 1))` (the leak guard's rule), none
  touching a span the user excluded, each played fewer than
  `max_plays` times, and, with the "already broadcast only" option (on
  by default), each inside one span the destination sent without a
  break (`BroadcastLedger`). The least replayed content wins, then the
  newest; a flashback lasts 1 to 30 s by default. The REPLAY marker is
  drawn on the picture only when the profile allows composition.
- **Smart Skip.** While catching up, `next_jump` and `plan` jump over
  spans the user marked (menu, matchmaking, loading, BRB): from a
  keyframe inside the mark to a later keyframe inside it, removing at
  most `lag - target`, never across another epoch. Marks come from the
  user only; nothing is analysed.
- **Bounded lists** give way in their safe direction: exclusions merge
  (more excluded), the ledger and the marks forget their oldest (less
  replayed, less skipped), the history counts a forgotten GOP as played
  to the limit.

Verified by unit tests and seeded random runs against oracles (see
ADR-0244). Nothing detects a span: the user marks them.

### 6.7 Clips, replays and content at another speed as built (17.7)

Code: `delay_flashback/director.rs`, `delay_protection/clip.rs`,
`delay_fillers.rs`, `delay_cinema` and `live/delay/fillers.rs` in
`crates/application/src/services` (ADR-0301, accepted).

- **What the user chooses** is `DelayEffectsPreferences`, on the page
  Instant Delay, bounded by the profile: Competitive replays the last
  moments and jumps over marks; Balanced adds a clip and chosen replays;
  Cinematic adds the REPLAY sign, slow motion and a faster catch-up.
- **Marks** are toggled in the panel of the quick control while a stream is
  delayed, on the media clock: one span to jump over at a time, and
  "Never replay", which holds in every profile. They are forgotten when
  the stream ends.
- **The user's clip** (a picture, 30 s of a video, 10 s of a scene without
  its captures) is encoded when the stream starts delayed, by a second
  session of the stream's encoders, on the thread
  `openrecord-delay-clips`. It fills a delay being built and stands in for
  the slate. A clip whose codec record is not the connection's is not
  played.
- **Content at another speed.** `Retimer` decodes stored packets, leaves
  pictures out or shows them again at the stream's rate, stretches the
  sound with its pitch kept (WSOLA) and encodes both with the stream's
  settings, on the thread `openrecord-delay-cinema`, at most 3 s ahead.
  Each packet made carries the newest capture time it holds, which the
  lane's guard judges. Channels in step share one run. Late, failed or cut
  by an encoder restart, it gives way to the stored packets.

Decoding is written for H.264 and AAC on Windows: other streams play their
replays and catch-ups from stored packets.

## 7. State machine

The state is three independent parts, to avoid one state per
combination: **output** (what the cursor plays), **protection**
(requested and active) and **storage health**.

```mermaid
stateDiagram-v2
    [*] --> Disabled
    Disabled --> Armed: delay set, stream not live
    Armed --> Priming: stream goes live
    Disabled --> Priming: delay set while live
    Priming --> Delayed: target built
    Delayed --> IncreasingDelay: higher target
    IncreasingDelay --> Delayed: target built
    Delayed --> DecreasingDelay: lower target, skip
    Delayed --> CatchingUp: lower target, gradual
    DecreasingDelay --> Delayed
    CatchingUp --> Delayed
    Delayed --> ReturningToLive: return to live confirmed
    ReturningToLive --> Disabled
    Delayed --> Reconnecting: connection lost
    Reconnecting --> Delayed: reconnected at stored keyframe
    Delayed --> ProtectedFallback: data unusable
    ProtectedFallback --> Delayed: data valid again
    ProtectedFallback --> Failed: no fallback left
    Failed --> Stopping
    Delayed --> Stopping: stream stops
    Stopping --> Disabled
```

| Part | States |
|---|---|
| Output | Disabled, Armed, Priming, Delayed, IncreasingDelay, DecreasingDelay, CatchingUp, ReturningToLive, Reconnecting, ProtectedFallback, Failed, Stopping |
| Protection | Off, Requested, Active, Violated (guard refused a packet) |
| Storage health | Healthy, Degraded (gaps, slow reads), Failed |

Forbidden transitions: any state to live output while protection is
Requested or Active, except by ReturningToLive after the user's
command; Failed to Delayed without new valid data; Reconnecting to a
live keyframe request. Degraded storage puts the output in
ProtectedFallback when a cursor reaches a gap; it never skips to newer
content than the delay allows.

## 8. Protection

### 8.1 Guarantee

For a protected destination with boundary T_a and delay D, every packet
with capture time ≥ T_a leaves the lane's queue no earlier than
capture time + D. The leak guard checks this on every packet, after the
scheduler, so a scheduler bug cannot break it. Applies to everything in
the stream: video (game, webcam, overlays, alerts drawn on the canvas)
and the streamed audio mix (game, microphone, voice chat, alerts).

What it cannot cover, stated in the UI and the user guide: packets
written to a socket before activation, the platform's buffers, a
lowered delay (viewers then see content sooner), destinations the user
keeps at 0, and future plugins that send data outside the program
output.

### 8.2 Failure handling

```mermaid
flowchart TD
    E[Fault: disk full, disk lost, slow read, corrupt block, worker crash, memory cap, epoch change, reconnect, missing history] --> V{Delayed data still valid?}
    V -->|yes| CONT[Continue delayed]
    V -->|no| FB{Allowed flashback available?}
    FB -->|yes| FL[Play flashback]
    FB -->|no| SL{Emergency slate ready?}
    SL -->|yes| SLATE[Play slate with silent audio]
    SL -->|no| SUS[Suspend the destination]
    CONT --> REP[Report state in the UI]
    FL --> REP
    SLATE --> REP
    SUS --> REP
```

Never: a silent return to live. The emergency slate is pre-encoded when
the stream profile is set (not during the live), with the live codec
configuration; whether its sequence header must be sent is ADR-0089's
open question 2.

### 8.3 Privacy of temporary data

```mermaid
flowchart LR
    LIVE[Content captured] --> RING[(Ring file, user folder)]
    RING -->|stop| DEL[Deleted]
    RING -->|crash| NEXT[Removed at next start]
    RING -->|skip, optional| CLIP[Clip saved only if the user asked]
```

The ring file holds the stream's media; it is not part of recordings,
logs or crash reports. Encryption with a session key is an open
question.

### 8.4 Protection as built (17.6a, 17.6b, 17.6c)

Code: `crates/application/src/services/delay_protection` (ADR-0224,
proposed). Pure application code; nothing is wired to a lane, the
controller or the composition root yet.

- **Leak guard.** `LeakGuard` keeps its own boundary and delay. A
  packet passes only as a `Cleared` value, which nothing else can make,
  so a lane that takes `Cleared<EncodedPacket>` cannot get an unchecked
  packet. Content captured before the boundary passes; content captured
  at or after it passes once `capture <= now - D`; a `now - D` past 64
  bits refuses. The slate passes by a `SyntheticMark` that only a
  prepared slate hands out. Raising applies at the command and keeps
  the boundary; lowering takes the user's confirmation, and 0 turns
  protection off. A Replay Loop of content captured after the boundary
  and less than the new delay ago is refused during a raise, and the
  slate fills in (ADR-0224, decision 3).
- **Fallback.** `decide` gives `ContinueDelayed`, `PlayFlashback`,
  `PlaySlate` or `Suspend`, in the order of § 8.2, and has no live
  variant. A slate whose sequence header differs from the connection's
  plays only if new sequence headers mid-connection are allowed (off
  until 17.1a). `Fault` names the faults of § 8.2 and 17.6d and maps the
  store, splice, timeline and guard errors onto them.
- **Slate.** A dark grey picture with a light pause sign, no text,
  encoded for one GOP of the live settings (at most 600 frames) through
  the live video encoder, and silent AAC frames covering it through the
  live audio encoder. `EmergencySlate::state_for` says whether they
  match a connection. Encoders that take GPU frames are refused by name.

Verified: unit tests and seeded random runs of the guard against an
independent oracle; every fallback input against § 8.2; the slate
looped through the output timeline; a rav1e slate parsed back with the
same configuration bytes as a live session; the Media Foundation silent
frames decoded back as silence with the live `AudioSpecificConfig`;
faults injected into a real store (a gap, a removed disk, a failed
write, a corrupt record, an overrun, a profile change, a reconnect with
no stored keyframe), each falling to the slate or suspending the
destination with nothing sent early.

As built (17.6d, `crates/storage/src/delay_ring/tests/faults.rs`): the
same faults and the rest of 17.6d injected along the whole path, a
ring file over a disk that fails on demand, the store fed through its
real hand-off, the controller behind the leak guard and a second
destination fed by a cursor: a full hand-off, a full disk, a removed
disk, slow reads, reads slower than the stream, a corrupt block, a
writer that stops, the store hook's writer thread crashing, a delay
the memory cap cannot hold, a profile change and a reconnect with no
keyframe of the connection's epoch. Each follows the order above with
a flashback allowed, with only the slate, and with neither (the
destination suspended, the output failed). Two gaps were closed on the
way: a gap the store refuses too is kept by the hand-off and written
before any later packet, so a full disk never leaves an unmarked hole;
and a protected controller that has played everything stored falls
back once the next content is 2 s overdue
(`ControllerSettings::stall`), where it went silent before while still
reporting a delayed output. A damaged ring block reads as a failed
medium (the medium port has one failure kind), so it falls back for
good rather than resuming at the next keyframe; a stuck block write
also holds a reader of the open block, which only the RAM window in
front of the ring avoids.

Not verified: the privacy tests of § 14.6 at a loopback receiver,
NVENC and Media Foundation H.264 slates, a real full or removed drive
(the faults are injected below the ring file), and a reader thread
that dies (in release builds a panic aborts the app).

As wired in Go Live (ADR-0282, then ADR-0300): every delayed lane sits
behind a leak guard of its own (`StreamLane`), which follows the
controller's changes of the protection and reads the media clock and the
store's capture time itself. A stream that starts delayed is guarded from
before anything stored; one delayed while it runs, from the command. The
controller takes the order of § 8.2: content the viewers saw that the
protection lets out, then the slate, then nothing, and never the present.
Verified at a loopback RTMP server: time-marked frames through a dropped
connection, an encoder restart, a damaged record and every change of the
delay, none earlier than the delay in force and none of a new
configuration.

The slate is encoded when a stream is first delayed, on a thread of its
own, by encoders opened with the running pipeline's settings, its picture
brought to the encoder by the program's own converter. A lane plays it
only when its codec configuration records are the connection's. Verified
with rav1e and Media Foundation AAC; not with NVENC.

## 9. Multistream

```mermaid
flowchart LR
    STORE[(Store: H.264 + AAC profile)] --> TW[Twitch cursor 120 s]
    STORE --> YT[YouTube cursor 90 s]
    STORE --> KI[Kick cursor 120 s]
    STORE --> TT[TikTok cursor 60 s]
    FAN[Fan-out] --> PRIV[Private RTMP server, 0 s]
    FAN --> REC[Local recording, 0 s]
```

One store per compatible encoded profile; today all destinations share
one. Each destination has a delay and a cursor; a global mode sets one
delay for all. Competitive Protection sets a minimum delay for public
destinations and warns when one is below it. A slow or failed
destination keeps today's isolation (its own lane and worker) and can
never block the store, the other cursors, the encoder or the audio; a
cursor that falls behind retention is overrun and goes to its fallback.
A destination enabled while protection is on starts behind its cursor
at a stored keyframe, never at live.

As built (17.8, ADR-0235): `services/delay_multistream` holds the plan
(`DelayPlan`: one delay for all or one per destination, and a
Competitive Protection minimum that raises public destinations unless
the user allowed one below it, which is then warned about; the
catalog's platforms and unknown ids are public, the custom server is
not), `post_changes` (every destination's mailbox or none when a large
drop needs a confirmation) and `DelayedDestinations` (one store per
profile, one cursor feed per destination, each pumped on its own; a
removed destination gives its retention back, one added while live
starts at a stored keyframe at least its delay old).

As wired in Go Live (ADR-0282, proposed): the plan is saved with the
preferences (format 24); Go Live resolves it over the destinations it starts, hands only those
above 0 to cursors and lets the others stream live, makes each lane's
feed once the first stored keyframe is its own delay old, and sizes the
storage for the longest delay. The relay is public and plays the
longest delay asked. A plan that delays none of the starting channels
leaves each on its own canvas. The Channels section of the Instant Delay
page sets the plan and warns in words; the panel of the quick control counts
the public channels below the minimum and the suspended ones. The user can
say for each channel whether the minimum covers it (ADR-0314).

As built (17.12a, ADR-0420, proposed): `InstantDelayControl::set_channel`
changes the delay of one channel, before a stream (`live/delay/next.rs`) and
while it runs (`live/delay/change/channel.rs`). Then only that channel is
resolved again, and only its controller is told or its lane taken over; the
storage is made longer first when it needs to be. The first separate delay
seeds every channel with the one it is asked, in the same save
(`plan::with_own_delay`). A command for all ends the separate delays.

As built (17.12b, ADR-0420, proposed): the panel of the quick control
(`crates/ui/src/views/production/delay_control/`) sets the delay of all the
channels with `command`, or of the one chosen with `set_channel`, before and
during a stream. It reads `channels` on the background executor when it opens,
after each command and every few seconds while it is open, and overlays what
`destinations` says of the running stream. Commands leave one after the other,
in the order they were made. The question before a large drop names the channel
and the delay `would_play` gives.

## 10. Audio

Default: everything delayed, because the stream carries one AAC mix
stored with the video. Options for later profiles, each behind a
privacy warning and off in Competitive:

| Option | Needs | Cost |
|---|---|---|
| Microphone kept live | a live mic mix, decoded delayed mix, mixed, re-encoded | one AAC decode and encode, about 1 % of a core (to measure) |
| Music or alerts kept live | same, per source | same |
| A delay per audio bus | buses encoded separately, mixed after the delay | more tracks, decode and encode |
| A routing per destination | per-destination mixes (9.4b) | one encode per mix |

As built (17.9a, ADR-0235): `check_stored_audio` refuses a connection
that carries an audio track its epoch does not store with the video.
Audio stored before a keyframe but captured after it waits behind the
keyframe until it is due. Measured over two tracks, at eight frame rates
with 44.1 and 48 kHz: no packet before its capture time plus the delay,
and within a segment an A/V offset of at most one audio tick. Over one
RTMP connection whose delay is taken on, raised, lowered and let go, the
server's messages keep the sound within 1 ms of the picture it was
captured with, splices included
(`crates/streaming/tests/instant_delay_changes.rs`).

### 10.1 Sources kept live as built (17.9b)

Code: `crates/application/src/services/delay_live_audio` and the port
`crates/application/src/ports/live_audio.rs` (ADR-0243, proposed).
Wired since ADR-0302: the engine's plan is split for each channel that
keeps sources live, a delayed channel publishes the delayed part, and
`KeptLane` mixes the live part in between the output timeline and the
streaming lane, over delayed content only.

- **Plan.** Inputs, or buses (every input reaching them), for every
  delayed destination or some; refused in Competitive and without an
  acknowledged warning listing exactly the inputs resolved now. A
  destination keeps live only chosen inputs its own mix carries (muted
  routes count), is not split at 0, and gets a `LivePermit`.
- **Mixing lane** (`GuardedLane<LiveMixLane<L>>`): each cleared frame of
  the delayed part (the mix without the kept inputs, stored) is decoded,
  the live part (the kept inputs only) added from the live sample being
  captured when the segment began to play minus a margin, and the sum
  encoded on the stored timestamps; priming packets are dropped, each
  splice flushes the segment and opens new codecs, an encoder fault
  refuses the packet (fallback, never live).
- **Cost** (`crates/audio-codecs/tests/bench_live_mix.rs`, Media
  Foundation AAC, stereo, 160 kbit/s, one shared machine): 0.72 % to
  1.08 % of one core per split destination over three runs.

Verified by offline audio tests over fake codecs, sample by sample,
including behind a real leak guard; the engine's two mixes, rendered and
added up (`crates/audio/tests/live_split.rs`); and Media Foundation's
codecs behind the lane, up to a streaming lane
(`tests/tests/instant_delay_live_audio.rs`). Not verified: a kept source
through a connection to a receiver, a real device or a platform.

## 11. Profiles

| | Competitive | Balanced | Cinematic |
|---|---|---|---|
| Storage | SSD first | Hybrid | Hybrid |
| Filler | Replay Loop, slate | + Smart Flashback, Custom Media, BRB scene | + slow motion, highlights |
| Decrease | Instant Skip, GOP-tail catch-up | + adaptive read-ahead | + time-stretch with pitch correction |
| Extra encoder or GPU work | none | none by default | allowed |
| Memory target | 8–16 MiB, at most 32 MiB | user cap | user cap |

Cinematic features run only when chosen; with them off, the engine's
cost is the Competitive cost. With no delay and no replay buffer, the
engine is dormant: no thread, no memory, no file.

## 12. User interface

- **Quick control** in the transport bar, next to Go Live: one button
  with the current and target delay, time left to build, the protection
  state in words ("Protected, 1 min 30 s", "Building, 45 s left",
  "Delay per channel", "Degraded", "Delay off") and an icon as well as a
  colour. It opens a panel (ADR-0420): a field, a slider that gives most of
  its room to the short delays, five common delays, all channels or one,
  Return to live, Emergency protection, and the rest folded under More. No
  permanent panel over the preview. A press and the release of the slider
  send at once; what the keyboard chooses waits for Enter.
- **Settings:** a page beside the Recovery page's replay buffer
  settings: global or per-destination delay, unit, storage mode and
  folder, RAM and disk budgets with the size estimate, filler,
  emergency media, return policy, audio options, profile, failure
  behaviour.
- **Shortcuts:** last delay on, off, increase, decrease, apply a
  preset, emergency protection, return to live. In-app first; global
  shortcuts need the global hotkeys OS adapter.
- A configurable confirmation before a large drop in protection.
- Uses the existing tokens, focus ring, tooltips and the slider and
  text field components.

## 13. Stopping a stream with delayed content

| Choice | Behaviour |
|---|---|
| Stop immediately | output stops; delayed content is dropped |
| Finish delayed stream | capture stops; the output plays out the remaining delay with a countdown, cancellable |
| Save remaining content | the remaining span is saved as a local clip |
| Emergency stop | everything stops at once, before any other operation |

Per destination, with an estimate of what remains and a configurable
confirmation. Today `stop_drain` is 2 s; "Finish delayed stream" needs
its own stop path. The ring file is deleted afterwards.

## 14. Tests and acceptance

### 14.1 Limits and units

Accept 0, 1, 15, 60, 90, 300, 600, 900, 1199 and 1200 s. Refuse 1201,
negative values, fractions, numeric overflow, 20:01 and anything above
20:00. Seconds to MM:SS and back for every value of § 1.2; switching
unit keeps the value.

### 14.2 Unit tests

Capacity computation; block and keyframe indexes; wrap-around;
independent cursors; eviction and overrun; output timeline offsets;
effective delay; keyframe choice (never newer); state machine,
including the sequences of § 6.4; mailbox (bounded, latest wins);
error paths; memory budget accounting.

### 14.3 Integration tests

Activation while live; increase; decrease; return to live; 0 → 1200 s
and 1200 → 0 s (with a shortened clock in tests); Replay Loop; empty
history; scene change; streaming and recording together; multistream
with different delays; network saturation; reconnect; disk full; store
failure; fast repeated changes; stop with content pending. Over
loopback RTMP receivers, as the existing streaming tests do.

### 14.4 Synchronization

The frame rates and sample rates of § 5, with and without B-frames
where the encoder supports them; output DTS monotonic; A/V offset at
each splice under one audio frame; no cumulative drift over a
simulated 24 h.

### 14.5 Robustness

2 h, 8 h and 24 h sessions; 20 minutes of delay held for 24 h;
hundreds of changes; many ring wraps; no memory growth; peak-bitrate
bursts within the budget; low disk space.

### 14.6 Privacy

Test media carries a visible and an audible time marker. A receiver
decodes the output and checks that no marker newer than the allowed
boundary arrives early, under every fault of § 8.2, on reconnects,
configuration changes and newly enabled destinations.

## 15. Benchmark protocol

Goal: isolate the cost of Instant Delay from capture, encoding and
streaming.

Scenarios: B1 game alone; B2 game and streaming; B3 to B8 streaming
with 15 s, 30 s, 120 s, 5 min, 10 min and 20 min of delay; B9 repeated
on and off; B10 multistream with different delays; B11 recording and
Instant Delay; B12 replay buffer and Instant Delay; B13 a full disk
during play.

Measures: average FPS, 1 % and 0.1 % lows, frame time p50, p95, p99,
p99.9 and spikes, CPU, GPU, private bytes, resident memory, VRAM,
allocations per second, SSD throughput and I/O latency, command
response time, dropped frames, A/V drift, input latency where
measurable, use after hours, time to build the delay, gap between
target and effective delay.

Method: the same game benchmark sequence (built-in benchmark or a
replayed demo), fixed resolution and settings, background apps closed;
at least 5 runs per scenario in alternating order; report median and
spread (interquartile range) and run-to-run variance; CPU normalised to
logical cores; system and process figures kept apart; OS, driver,
hardware, Open Record commit and settings recorded with raw results in
`bench-results/`, as `docs/benchmarks.md` requires. Machines: modest,
mid-range and high end; NVIDIA, AMD, Intel and software encoding; SATA
and NVMe SSDs; game and ring file on the same disk and on different
disks; low-RAM machines; Windows first, then Linux and macOS.

Budgets to confirm or revise (Competitive, feature alone):

| Resource | Target | Maximum |
|---|---|---|
| Extra RAM | 8–16 MiB | 32 MiB |
| Extra VRAM | 0 MiB | 8 MiB |
| Extra CPU | < 0.2 % | 0.5 % |
| Extra GPU | 0 % | 0.5 % |
| Extra encoder sessions | 0 | 0 |
| Extra threads | 1 | 2 |
| Average FPS loss | < 0.1 % | 0.5 % |
| 1 % low loss | < 0.5 % | 1 % |
| Hot-path allocations once warm | 0 | 0 |

A 0.1 % FPS difference is below the run-to-run noise of most game
benchmarks; the protocol reports whether a difference is distinguishable
from noise rather than claiming it.

## 16. Dependencies, conflicts and risks

Dependencies: 9.6c and the rate control of a stream that shares a
recording's encoder (sizing needs a bounded bitrate); 8.4b (disk space
monitor in the app); 8.3 (built on the store, not before it); 9.4b for
per-destination profiles and mixes; the global hotkeys OS adapter for
global shortcuts; a preferences format bump.

Conflicts with the current code:

- Lanes' `go_live` and resync ask the live encoder for a keyframe; a
  delayed lane must seek the store instead (done for a lane handed over
  to a cursor, § 5.2).
- Lanes refuse backwards DTS; the output timeline must stay monotonic
  across every splice.
- The congestion thresholds (700 and 900 ms) would treat a catch-up
  burst as congestion; the scheduler releases at wall pace.
- The fan-out's blocking send to a slow recording muxer can stall the
  stream today; the store's hand-off must not add another stall.
- Codec configuration is per session; an epoch change behind a delayed
  cursor needs new sequence headers or the slate.
- `stop_drain` is 2 s; "Finish delayed stream" needs its own path.
- NVENC arenas would be pinned by stored `Bytes`; the store copies.

Main risks: platform behaviour on mid-connection sequence headers and
on long filler; disk stalls on the game's disk hurting frame times; OS
file cache growth with cached I/O; the 16 MiB budget at high bitrates;
audio clicks at splices; user trust if the protection state is ever
shown wrongly.

## 17. First version and later

First usable version: the delay value and its entry (17.1b), the store
with SSD-first storage on Windows (17.2a to 17.2c, 17.3a, 17.3b,
17.3e), the output timeline and RTMP integration (17.4), activation,
increase, Instant Skip, return to live and stop choices (17.5), the
leak guard, fallback and slate (17.6), per-destination delays and
Competitive Protection (17.8), the quick control, Settings and presets
(17.10a to 17.10c), and the benchmarks on Windows (17.11a).

Later: Smart Flashback, Custom Media, BRB scene and Smart Skip (17.7a
to 17.7c), slow motion and time-stretch (17.7d), live audio exceptions
(17.9b), hybrid storage (17.3d), Linux and macOS I/O (17.3c), global
shortcuts (17.10d), and the long-session and cross-platform validation
(17.11b, 17.11c).

Of the later list, the app has all but
what is left of the validation (17.11b, 17.11c): see
[the user guide](../guide/instant-delay.md), ADR-0301 and ADR-0302.

Long sessions (17.11b, as built): `crates/storage/tests/delay_long_session.rs`
runs 2, 8 and 24 hours at a 20-minute delay through the real store, a
ring file made by activation in a temporary folder and the controller
behind the leak guard, on a simulated clock, with about 240 delay
changes each and 5, 20 and 61 ring wraps. Measured: no packet early,
no fault, every payload whole, a lag spread of 0 ns within every
delayed segment (no drift), the effective delay within one GOP of the
target in the first hour as in the last, and the bytes the session
holds growing by at most 480 bytes after the first hour (about 5.5 MiB
held, 5 MiB of them the ring's blocks). The real-time variant is
ignored by default (`OPENRECORD_DELAY_SOAK_HOURS`, see the file) and
was not run. The memory figure counts the heap of the session's
thread, not the process or the system file cache, and the stream is a
synthetic one of about 70 kbit/s with headers: real bit rates, real
encoders and a real lane over hours stay to measure.

## 18. The open questions of ADR-0089, as built

What the code does today for each question, and where it was decided. The
owner confirmed questions 1, 4, 5 and 7 as built on 2026-12-28.

| # | Question | As built | Decided in |
|---|---|---|---|
| 1 | New sequence headers in the middle of a connection | Never sent: another encoder session behind the delay plays the fallback (§ 8.2) until the stream stops. No platform was tried. | the owner, 2026-12-28; ADR-0224, ADR-0282 |
| 2 | The slate's sequence headers | The slate is encoded with the live encoder's settings and plays only when its codec records equal the connection's. True of rav1e and AAC; not checked with NVENC. | ADR-0224, ADR-0300 |
| 3 | Unbuffered or cached I/O | Unbuffered on Windows, from the benchmark; cached on Linux and macOS, not measured. | ADR-0242 |
| 4 | Encryption of the ring file | None. The file is readable by its owner, deleted at stop, and removed at the next start after a crash. | the owner, 2026-12-28; ADR-0223 left it open |
| 5 | Purging the lane's queue at activation | Not purged: the producers are cut off before the boundary is read, so everything queued was captured before the command. | the owner, 2026-12-28; ADR-0300 |
| 6 | Share of each group dropped by a gradual decrease | 10 %, from 1 to 50 % in the code; no setting in the interface, and no viewer test. | ADR-0230 |
| 7 | Sound of a Replay Loop | The sound it was broadcast with; the slate is silent. | the owner, 2026-12-28; ADR-0230 |
| 8 | Which destinations are public | Every platform of the catalog; a self-hosted server is exempt. | ADR-0235 |
