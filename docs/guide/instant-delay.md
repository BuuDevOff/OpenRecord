# Instant Delay — user guide

Part of the [Open Record user guide](user-guide.md). Checked against
commit `af471e9c`.

Instant Delay holds your stream back by a delay you choose, from 0 to
20 minutes. It is meant for competitive games (stream sniping, leaked
positions or voice) and live productions.

> **What the app does today.** The delay you set before going live
> applies from the next Go Live, to every channel or to each its own, and
> stays the same while the stream runs, with a leak guard in front of
> every channel.
> Changing the delay while live, returning to live, filler while the
> delay builds up and sources kept live are
> built and tested but not connected to Go Live yet. Each section below says which is which. The roadmap is
> section 17 of [`TASK.md`](../../TASK.md); the design is
> [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md).

## Settings > Instant Delay

The page says "The delays saved here apply from the next Go Live and stay
the same while the stream runs." It keeps:

- **The delay**, in whole seconds from 0 to 1200, or in minutes and
  seconds from 00:00 to 20:00 (choose the unit under "Show delays in";
  switching unit never changes the value). There are no fractions of a
  second and no unlimited delay. A slider moves by the second, and the
  "One second less" and "One second more" buttons step it. An entry is
  checked while you type: a partial entry stays as text and is not
  saved until it is valid. 0 means no delay.
- **"Ask before a large drop"** (on by default): a large drop is a
  lowering of at least 10 seconds that halves the delay or takes 5
  minutes or more away, for example 120 s to 60 s, or 10:00 to 05:00. A
  lowering of less than 10 s never asks.
- **Your presets**: up to 16, each a name of 1 to 32 characters (one
  line, unique ignoring case) and a delay within the same limits. **Set
  shortcut** records keys that apply that preset in the Production tab;
  keys another shortcut or preset has are refused.
- **Channels**: one delay for all (the one above) or one each, typed in
  seconds and saved with Enter. **Competitive Protection minimum** keeps
  the channels it covers at least that far behind. It covers every
  platform, those you host yourself included; only a custom server is
  left out and may stay at 0. Each channel's **Competitive Protection**
  switch changes that. **Allow below the minimum** lets a covered channel
  play less, and the page then warns about it in words. A change that lowers a channel's
  delay a lot asks first. While each channel has its own delay, the quick
  control does not set one for all and says why.
- **Storage**: the profile, where the delayed stream waits and how much
  room it may take. **Competitive**, the default, keeps it on disk with a
  few MB of memory. **Balanced** lets you choose: **On disk**, **On disk
  and in memory** (the newest part is read from memory; everything is
  still written) or **In memory only**, for short delays, with nothing
  written. The memory limit goes from 16 to 4096 MB, the disk limit from
  1 to 64 GB (0 for none but the free space). The page says what your
  longest delay takes at most, and warns when it does not fit: Go Live
  then refuses to start, with the reason.
- **Delay file folder**: while a delay runs, the stream waits in a file
  in this folder. The default is Open Record's cache folder; **Choose
  folder** picks another one (for example on a larger drive) and **Use
  default** goes back. The page shows the free space of that drive.

The built-in delays are Off, 15 s, 30 s, 45 s, 1 min, 1 min 30 s, 2, 3,
5, 10, 15 and 20 minutes.

## The quick control

When the app runs Instant Delay, a button beside **Go Live** says the
delay in words, with an icon as well as a colour: for example **Delay
off**, **Ready, 30 s**, **Building, 45 s left**, **Protected, 90 s**,
**Degraded** or **Not protected**. A delay that is only asked for never
reads as protected. Pressing it opens a menu with the delay now and
where it goes, how many public channels play below the minimum and how
many were suspended, the built-in **Presets** and yours, **Return to live** and
**Emergency protection**.

Before you go live, choosing a preset there sets the delay for the next
Go Live, after a check that the delay file folder has room for it. The
shortcuts of [Hotkeys](user/hotkeys.md#the-production-tab) do the same
from the keyboard.

## What the app does today

- **The delay is read at Go Live.** With a delay set, Go Live first
  checks that the delay file folder has room for the stream (against the
  disk space levels of Settings > Recording) and refuses in words,
  before any channel connects, when it has not.
- **Everything in the stream is held back together.** The video and the
  streamed audio are stored and sent the same delay later, to every
  channel. Each channel connects at once but stays silent until the
  delay has built up, plus up to one keyframe interval; nothing plays in
  the meantime. The control reads **Protected** only once every channel
  is sending delayed content.
- **The leak guard.** Every packet is checked just before it goes to a
  channel, against the clock the capture is stamped on and separately
  from the part that schedules packets, so a scheduling mistake cannot
  send something early: such a packet is refused, not sent.
- **Faults never fall back to live.** When the guard refuses a packet,
  the encoder restarts behind the delay, or the stored content cannot be
  read, that channel is suspended until the stream stops and the control
  says so. No flashback or slate plays in its place in this build, and
  there is no step back to live.
- **Fixed while live.** While the stream runs, a change of the delay,
  **Return to live** and **Emergency protection** are refused, with the
  reason in words. To change the delay, end the stream, change it, and
  go live again.
- **The temporary file stays private.** The delayed content is kept in a
  file in the delay file folder, never in the recordings folder. It is
  made when the stream starts, sized for the stream's own bitrate, and
  deleted when the stream stops; a file left by a crash is removed at the
  next start. Its path is not written to the logs. It is not encrypted.
- **Your local recording records live.** It is not delayed.
- When the stream runs above the bitrate the file was sized for, the
  oldest content is pushed out and the control reads **Degraded**.

Not checked against a real platform for this guide: the tests send to a
local server.

## What the protection cannot cover

- **What was already sent.** Anything sent before you turned the
  protection on is already public. Turning the delay on during a match
  does not hide what viewers saw a minute earlier.
- **A delay you lower.** Once lowering is wired, lowering the delay or
  returning to live makes viewers see content sooner. The skipped part
  is not shown, but everything after it reaches viewers with the new,
  shorter delay.
- **Destinations at 0.** A destination you keep at 0 (for example a
  private server) gets everything live.
- **The platform's own latency.** Network, ingest, transcoding and
  player buffers come on top of the delay and are outside Open Record:
  viewers are usually further behind than the delay, never less, but
  Open Record cannot measure or remove that part.
- **Anything outside the stream's audio and video.** Instant Delay holds
  back the packets of the stream only. What you type in a platform's
  chat, a title or category you change, a clip or a post you make, your
  voice in a call with other players, and a plugin that sends data on
  its own are not delayed.

## Built, not in the app yet

These rules are what the built code does in its tests; none of them
acts on a stream in this build.

- **Changing the delay while live.** Raising the delay would apply at
  once, with filler while the longer delay builds up: a Replay Loop of
  content viewers have already seen, or the emergency slate (a dark grey
  picture with a pause sign and silent audio). Lowering would apply only
  on your command, asking first for a large drop if the setting is on.
- **Fallback content.** When the delayed content cannot be used, a
  destination would play, in this order: the delayed content if it is
  still valid, an allowed flashback, the emergency slate, and only then
  be suspended.
- **Sources kept live.** A microphone, music or alerts kept live while
  the rest is delayed, chosen as inputs or as a bus, after a privacy
  warning that lists every input heard without the delay, microphones
  first; never in the Competitive profile; only what the destination
  already carries. The delayed sound stays exactly in time with the
  delayed picture; the live sources are as recent as the output allows.
  It costs one audio decode and one encode per destination: about 0.7 %
  to 1.1 % of one CPU core in a benchmark on one desktop machine
  (ADR-0243), not measured elsewhere.
- The choices when you stop with delayed content still pending (stop
  now, finish the delayed stream, save the rest as a clip), a low
  free-space warning on screen, and the replay buffer on the same store.

## Where this is checked

Each rule above comes from the code and its tests: the delay value
(`crates/domain/src/stream/delay.rs`), the settings
(`crates/application/src/ports/preferences/delay.rs`, ADR-0225), the
delay wired into Go Live (ADR-0258, `apps/desktop/src/instant_delay.rs`),
the controller (ADR-0230), the leak guard, fallback and slate (ADR-0224,
wired in front of the Go Live lanes by `31e29ed0`),
the ring file (ADR-0223), its folder (ADR-0242), the quick control and
its shortcuts (ADR-0236) and sources kept live (ADR-0243). The decision
records list what each test covers and what is not verified.
