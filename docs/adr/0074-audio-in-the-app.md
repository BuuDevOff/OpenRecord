# ADR-0074: Audio in the app

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1k (recording with sound from the app) and
  6.1r (Smart Recovery of every audio track). Code in
  `apps/desktop/src/sound.rs` (the engine's lifetime, the reasons for
  no sound), `apps/desktop/src/recording/launch.rs` (the launcher that
  records the picture and the routed tracks),
  `apps/desktop/src/recording/windows.rs` (the Windows picture),
  `apps/desktop/src/main.rs` (start and exit order),
  `crates/application/src/ports/recorder.rs` (`RecorderStatus::Recording`
  `note`, `LaunchedRecording::note`) and `crates/recovery/src/walk.rs`
  (audio durations from the edit list). Tests in `apps/desktop/src/sound.rs`,
  `apps/desktop/src/recording/sound_tests.rs`,
  `crates/recovery/tests/multitrack.rs` and `crates/recovery/src/walk/tests.rs`.
  Builds on [ADR-0019](0019-real-time-audio-engine-and-threading.md)
  (the engine and its threads),
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (the routing
  document and its plan),
  [ADR-0022](0022-multitrack-audio-encoding-and-output.md) (AAC tracks
  next to the video, priming and edit lists),
  [ADR-0025](0025-startup-recovery-scanner-and-repair.md) (Smart
  Recovery) and
  [ADR-0053](0053-h264-and-hevc-next-to-audio-in-fragmented-mp4.md)
  (H.264 and HEVC next to audio in fragmented MP4). The mixer strips
  (`TASK.md` 6.5 and the solo and meters of 6.1q) are in
  `crates/ui/src/views/production/mixer/`, with the gestures of
  `AudioRoutingService::set_strip` and `AppAudio::meters`; they build on
  [ADR-0040](0040-headless-ui-test-harness.md) (headless tests) and
  [ADR-0041](0041-workspace-layout-and-its-persistence.md) (the mixer's dock).
- **Supersedes / superseded by:** none

## Context

The audio engine, the routing document, the AAC encoder and the
multitrack writer all existed and were tested on their own, and
`Recording::start_with_audio` already joined them in the pipeline
tests. The program itself did not use any of it: Record wrote the
picture only, and the routing panel edited a document no engine ran.

Bringing audio into the program raises questions none of those
decisions answer:

- when the engine starts and stops, on which thread, and what Record
  does while it is still starting;
- which devices are opened when the user has never touched the
  routing, given that opening a microphone without being asked is a
  privacy problem, and system audio is what a recording of the screen
  is expected to hold;
- what happens when there is no engine, no AAC encoder, or the tracks
  fail to open: whether the recording starts at all, and how the user
  learns that it has no sound;
- the order in which the recording and the engine stop at exit, since
  the recording reads from the engine;
- whether Smart Recovery keeps the audio tracks of a recording with
  sound, which so far it had only been tested on with video.

## Decision

### The engine's lifetime

The composition root (`main`) starts the engine once, at start-up,
after the routing service opened `audio-routing.json`, and stops it
once, at exit. It is never restarted while the program runs.

- Starting opens devices and can block for a while, so it runs on a
  thread of its own (`openrecord-audio-start`), never on the UI thread.
  The program does not wait for it: the window opens at once.
- The engine and every recording share one `MediaClock` instance. The
  system clock's epoch is per instance, so two instances would put the
  audio and the picture on different time lines.
- Windows uses the WASAPI backend with MMCSS threads and the default
  engine configuration (30 ms latency). Other platforms have no device
  backend yet: the program runs with no sound, for the reason
  "no audio on this system".
- The engine runs the routing the routing service applied: the saved
  document when it loaded and validated, otherwise the default
  document. Once attached, the routing service keeps the engine in step
  with every later edit (ADR-0021). If the engine refuses the plan, it
  is shut down and recordings have no sound.

### Default sources

The default routing records six stereo tracks. Its only source is
Desktop Audio: WASAPI loopback of the default render endpoint, through
Master to Track 1. It has no microphone. A microphone, or another
endpoint, is opened only when the user's own routing adds it. A capture
endpoint is never opened by the default document, by the tests, or by
anything else the program does on its own.

### What a recording holds

Record asks the launcher for a recording. The launcher builds the
picture side as before (display capture, NVENC or rav1e, the GPU or CPU
converter), and the sound side from the engine:

- the tracks the routing records (`routes.recording`, 1 to 32 tracks),
  in their order and with their names, read from the engine's taps;
- AAC-LC encoded by Media Foundation, the only AAC encoder registered
  today (`windows.mf.aac`);
- written next to the video in the fragmented MP4 by the multitrack
  writer (ADR-0022, ADR-0053): video track first, then one track per
  recorded track, every track starting at media time 0 with the
  picture and cut to the picture's first and last frame to the sample.

When the engine is still starting, the launcher waits for it up to 5 s
(Record runs on the background executor, so the window does not
freeze). A name already taken is reported before that wait, so the
recorder moves to its next name at once. The video frame count of a
stopped recording counts video packets only, not the audio packets the
muxer also wrote.

### Failure modes

A recording never fails to start because of sound. When the sound side
cannot be built, the recording starts with the picture only, and the
status line shows one sentence in place of the file name, saying why:

| Reason | Sentence |
| --- | --- |
| No device backend on this platform | Recording without sound: no audio on this system. |
| The engine failed to start | Recording without sound: audio did not start. |
| The engine was still starting after 5 s | Recording without sound: audio is still starting. |
| The engine was stopped (exit) | Recording without sound: audio has stopped. |
| No AAC encoder on this system, and a track recorded in AAC (ADR-0310) | Recording without sound: no AAC encoder here. |
| The routing did not give a valid plan, or the engine refused it | Recording without sound: the routing is not valid. |
| The tracks failed to open or encode at start | Recording without sound: the tracks failed. |

Each sentence fits the 58 characters of the status line. The reason is
also logged with a stable name. When the recording with tracks fails to
start, the half-made file and its journal are removed and the recording
is started again with the picture only, once.

The note travels through the application port: `LaunchedRecording`
has a `note()` (none by default) and `RecorderStatus::Recording` a
`note`, which the record control shows instead of "Recording to …".

### Exit order

After the window closed, `main` stops, in this order: the recording
still running (it reads from the engine's taps, so it must end while
the engine still runs), then the engine and with it every device
stream, then the scene store is flushed. Stopping the engine is
idempotent; a second stop does nothing.

### Smart Recovery of every audio track

The recovery scanner already walked every track of a fragmented MP4
(ADR-0025). Recordings with sound showed one defect: an AAC track
stores its encoder priming in its media and hides it with an edit
list, and the writer counts the track's duration from the edit, while
the walker counted it from media time 0. A finished recording with
sound was therefore reported as differing from its journal, by the
priming. The walker now counts an audio track's duration from the
media time of its first edit. An empty edit, a negative time, a
missing or unreadable edit list count from 0 as before; video tracks
are unchanged.

### The mixer strips

The Production mixer panel shows one strip per node of the routing: the
inputs first, then the buses (the Master first), then the tracks. A
strip has the node's name and colour, a stereo meter, a fader, the gain
in decibels, mute, solo, a clipping indicator and, on a stereo node, a
pan. A mono node shows its one channel in both bars.

- **Fader law.** The travel is linear in decibels from -60 to +24 dB
  (the routing's `MAX_GAIN`); its bottom is silence. 0 dB is exactly
  unity, so a fader put back to 0 dB is bit-exact. The pointer snaps to
  half decibels. Up and Right move one decibel to the next whole one,
  Down and Left one down, Page Up and Page Down ten to the nearest whole
  decibel, Home is 0 dB, End is silence; from silence a step up lands on
  -60 dB. A double click is 0 dB too.
- **Edits.** Every change goes through `AudioRoutingService::set_strip`
  on the background executor, since each one writes the file. A strip
  has one edit in flight; changes made meanwhile keep only the latest,
  which is sent when the first returns, so a fast drag never queues
  saves. The strip shows the change at once. A failed edit reloads the
  routing and says why in the panel.
- **Gestures and undo.** `set_strip` takes an optional `EditGesture`.
  Edits of one gesture on one node, with nothing in between, share one
  undo step: a drag, from press to release, and a held key, from the
  first press to the last repeat. Any other edit, an undo, a redo or a
  discarded draft ends the gesture. The program's undo and redo keys
  (Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z; Cmd+Z and Cmd+Shift+Z on macOS)
  undo and redo while the focus is in the mixer.
- **Solo.** The plan already solos after the fader on monitoring buses
  only (ADR-0021): a soloed node is the only thing a Monitor bus hears,
  and nothing that feeds a track, the Master or another bus changes. The
  strip's solo button is that solo; its name says so.
- **Meters.** Each strip reads the engine's meter of its node (an input
  by its source key, the Master as `MeterTarget::Master`, buses and
  tracks by id). Bars rise at once and fall 24 dB a second, from -60
  dBFS; the hold mark stays 1.5 s on the highest peak, then falls the
  same way. A reading with no new block is no news. Any clipped sample
  lights the indicator, which stays lit until it is clicked, or pressed
  with Enter or Space. Levels are kept in quarter decibels, so the panel
  redraws only when a bar, a mark or the indicator moves by one.
- **Reading at display rate.** The panel reads the meters 30 times a
  second on the UI thread, into one buffer it reuses, and only while the
  mixer is open, placed and the Production view is shown (the view's
  sampler gate): a folded or hidden mixer, Settings or a minimised
  window reads nothing and redraws nothing. The panel is its own cached
  view, so a meter that moves redraws the strips and not the
  Production view. No text is formatted for a level: the gain readout
  and the names for assistive technology are built when the strip
  changes. A read locks only the reader's own baseline in the engine's
  meters (the audio thread never waits for it) and never waits for the
  engine: before the engine runs, or while its start
  thread holds the slot, it reads nothing.
- **Keyboard and focus.** The fader, mute, solo, the clipping indicator
  and the pan are Tab stops, in that order per strip, with the focus
  ring from the keyboard. Pressing the fader or the pan with the pointer
  focuses it, so the arrow keys continue a drag.
- **No routing.** Without a routing service (no saved routing could be
  opened, or a build without audio), the panel says so and reads no
  meters.
- **Pan.** `Strip` has a pan from -1 (hard left) to 1 (hard right),
  centred by default, stored by the routing file from its version 3
  (versions 1 and 2 read as centred). The law is the balance processor's:
  the side panned away from is scaled by `1 - |pan|`, the other stays at
  unity, so a centred pan changes nothing. It applies to stereo inputs,
  buses and tracks only; a node of another layout keeps its pan without
  effect, and the plan refuses a pan on any other node. `NodePlan`
  carries it; the engine gives such a node a pan slot next to its fader,
  applies the law after the fader and ramps a change over one block like
  a gain, and a pan change alone builds no graph. The strip's control is
  a horizontal slider under the buttons, with its readout ("C", "L25",
  "R100"): the pointer and the keys store whole hundredths, the arrow
  keys move five, the Page keys a quarter to the next whole quarter, and
  Home or a double click centres it. A strip that is not stereo draws no
  pan control and keeps the row's height.

## Options considered

### Starting the engine on the UI thread

Simple, and the engine would be running before the first Record.
Rejected: opening devices blocks on the audio service for a time the
program does not control, and the window would not appear meanwhile.

### Starting the engine on the first Record

Only pays for audio when recording. Rejected: meters and the routing
panel need the engine before any recording, and the first recording
would start late or without sound.

### A microphone in the default routing

Most recording programs record the default microphone. Rejected for
the default: opening a microphone without the user asking is a privacy
problem, and on some systems it shows a recording indicator the user
did not expect. The routing panel adds one in a click.

### Refusing to record without sound

The user would never get a silent recording by surprise. Rejected: a
recording of the picture is more useful than none, and the status line
says at once that it has no sound and why.

### Keeping the note in `setup()`

The recorder's setup description could carry the reason. Rejected: it
is computed before a recording exists, while the reason depends on what
happened when this recording started (the engine may have finished
starting, or the tracks may have failed).

### Fixing the duration in the writer instead

The writer could count audio durations from media time 0. Rejected:
the duration from the edit is what a player presents and what the
journal has recorded since ADR-0022; the walker was the one out of
step.

### A meter thread that pushes to the window

A thread could read the meters and wake the window. Rejected: the
reading is cheap, the window has to redraw on its own thread anyway,
and the UI's timer stops with the view, so nothing runs while the mixer
is not shown.

### One undo step per edit

Simplest, but a drag would fill the undo history (bounded) with one
step per pointer move and push older edits out. Merging per gesture in
the service keeps every save and every engine update, and undo matches
what the user did.

### A Monitor bus in the default routing

Solo would then always do something. Rejected here: the default routing
is what recordings record, and which device the user monitors on is a
separate choice; solo with no monitoring bus changes nothing, as the
plan has always done.

## Consequences

- Every recording on Windows has the picture and the routed tracks by
  default, with Desktop Audio on Track 1.
- A recording can have no sound, but the user is told why, and the log
  says the same with a stable name.
- The engine runs for the whole session; its streams and threads are
  stopped at exit after the recording.
- Smart Recovery reports a recording with sound like one without: the
  same statuses, the same durations as the journal, every track kept up
  to the last complete fragment.
- The program does not yet show audio meters in the status line, does
  not restart an engine that stopped, and does not follow a change of
  the default render endpoint while running; these are separate tasks.
- Non-Windows builds have no sound until a device backend exists there.
- The mixer edits the running routing: every fader move is saved and
  reaches the engine as a parameter change, and is undone per gesture.
- Moving meters redraw only the mixer's strips, with the same
  allocations every frame; still meters and a hidden mixer redraw
  nothing.
- Solo needs a monitoring bus to be heard.

## Verification

- `apps/desktop/src/sound.rs`: the default routing opens loopback of
  the default render endpoint only and stops at exit; a saved routing
  is what the engine runs and recordings record; an engine that cannot
  start leaves recordings without sound; every reason fits the status
  line.
- `apps/desktop/src/recording/sound_tests.rs` (fake capture, fake
  audio devices, the real Media Foundation AAC encoder and decoder): a
  3 s recording through the recorder service, the launcher and the exit
  sequence of `main` holds the picture and the six routed tracks, each
  decodable, starting at 0 and cut to the picture to the sample, with
  only loopback streams opened and all stopped at exit; without an
  engine, and when the tracks fail, the recording has the picture and
  says why; a recording still running at exit keeps every track to
  the picture's last frame; with an engine still starting, a taken
  name is refused at once and a free one records the picture after
  5 s and says why.
- `crates/recovery/tests/multitrack.rs`: recordings with 6 and 32 audio
  tracks scan whole; one cut at 1199 offsets keeps every track of each
  complete fragment; a cut one is repaired to a byte-exact copy that
  validates.
- `crates/ui/src/views/production/mixer/tests.rs` (headless, 1440 x
  900): a strip for each input, bus and track; every control from the
  keyboard, with Tab order, the routing's stored values and undo and
  redo from the mixer; a held key and a drag are one undo step each and
  a double click is 0 dB; a fake meter source drives the bars, the hold
  marks and the clipping latch, cleared by a click and by Enter; the
  meters stop when the mixer folds; solo changes only what the Monitor
  bus hears; without a routing the panel says why; the pan of a stereo
  strip takes Tab, the keys and a press, each a step of its own, and
  reaches the engine's plan, and a mono track has no pan control. Unit
  tests of the fader law, the pan scale, the ballistics and the strip
  list sit next to the code.
- `crates/audio/tests/graph_swap.rs`: pans of an input, a bus and a
  track, moved while the engine runs and back to the centre, match the
  offline reference render block by block and build no graph; hard
  right leaves nothing on the left. `crates/application/src/ports/
  audio_engine.rs`: the plan refuses a pan out of range, not a number,
  on a mono track or on a processor.
- `crates/application/src/services/audio_routing.rs`: the edits of one
  gesture are one undo step and are all saved and planned; any other
  edit ends a gesture; an edit of a missing node changes nothing.
- `tests/tests/ui_mixer_meters.rs` (a counting allocator): over 120
  ticks of moving meters each render of the strips allocates the same,
  and still meters render nothing.
- `apps/desktop/src/sound.rs`: the mixer's meters are empty before the
  engine runs and the engine's afterwards, and a strip edit reaches the
  running engine as one parameter update.
- `crates/audio-codecs/src/mf.rs`: probing the AAC encoder on a thread
  in no apartment leaves it free to become single-threaded. The app
  probes on its main thread before the window toolkit starts; until
  `2643f56` the probe kept that thread in the MTA, `OleInitialize`
  failed with `RPC_E_CHANGED_MODE` (0x80010106) and the release build
  aborted before showing a window. The test fails with that code
  without the fix.
- Run once on Windows 11 (release build, before that fix), to find the
  abort: the engine started on WASAPI with a 30 ms latency and opened
  loopback of the default render endpoint at 48 kHz, 2 channels; the
  window did not open. Not run since the fix.
- Not verified here: the real WASAPI devices beyond that start, a
  recording with sound from the app's window, and builds for other
  platforms.
