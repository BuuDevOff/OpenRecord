# Instant Delay — user guide

Part of the [Open Record user guide](user-guide.md).

Instant Delay holds your stream back by a delay you choose, from 0 to
20 minutes. It is meant for competitive games (stream sniping, leaked
positions or voice) and live productions.

> **What the app does today.** A delay set before going live applies from
> the first frame, to every channel or to each its own, and the panel
> beside Go Live raises it, lowers it or returns to live while the stream runs,
> on the same connections. A leak guard stands in front of every delayed
> channel. What is still missing is listed at the end. The roadmap is
> section 17 of [`TASK.md`](../../TASK.md); the design is
> [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md).

![The delay menu of an earlier version, beside Go Live in the Production tab: the panel described below has replaced it](../assets/screenshots/instant-delay.png)

## Settings > Instant Delay

The delays saved here apply from the next Go Live; while the stream runs,
the panel beside Go Live changes the delay. The page keeps:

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
- **How a lower delay is reached**: at once, by skipping ahead, or little
  by little; and whether what a skip jumps over is saved as a clip in the
  recordings folder. The panel has the same two switches while a stream
  is delayed.
- **When the delayed stream cannot be used** (a lost or damaged part, a
  full disk, a new encoder session): fill with what viewers saw already or
  a pause picture until it can go on, or stop the channel until the stream
  ends. It never goes live by itself.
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
  delay a lot asks first. The delay panel in Production changes them too,
  while the stream runs as well; one chosen there for all the channels ends
  the separate delays.
- **Storage**: the profile, where the delayed stream waits and how much
  room it may take. **Competitive**, the default, keeps it on disk with a
  few MB of memory. **Balanced** lets you choose: **On disk**, **On disk
  and in memory** (the newest part is read from memory; everything is
  still written) or **In memory only**, for short delays, with nothing
  written. The memory limit goes from 16 to 4096 MB, the disk limit from
  1 to 64 GB (0 for none but the free space). The page says what your
  longest delay takes at most, and warns when it does not fit: Go Live
  then refuses to start, with the reason.
- **Performance mode**, on by default, writes the file of the delay straight
  to the disk and leaves the system cache free. Off, the file goes through
  the cache: it is written and read back sooner, but the cache can grow by
  the size of the file. It is used by the next delay, and by clips kept on
  the disk. A drive that refuses direct writes uses the cache. Recordings do
  not change.
- **While the delay builds and when it shrinks**: what your viewers see
  beside the delayed stream. The profile above decides what is offered.
  - **Competitive** replays the last moments your viewers saw. The delay
    itself keeps only a few seconds more than its own length: turn the
    replay buffer on to have moments to replay when you turn a delay on or
    raise it. Without any, a plain picture with a pause sign plays.
  - **Balanced** also lets you show a **picture or video** (its first
    30 seconds, in a loop) or a **scene** (10 seconds of it, in a loop,
    without sound), and choose how often the same moment may be replayed.
    These leave without delay, so choose nothing private; a scene is shown
    without its displays, windows, cameras and capture cards.
  - **Cinematic** can also write **REPLAY** on replays, play them in slow
    motion (0.75x to 0.25x) and lower a delay by playing faster (1.05x to
    2x) instead of dropping frames, with the sound at its own pitch. It
    needs Windows and an H.264 stream, a second encoder session and
    processor time while it plays: one to two cores at 1080p60 with the
    software encoder. When the computer cannot keep up, or without these,
    the stream plays at its own speed.
  - **Jump over what you marked** skips marked moments first when a delay
    goes down little by little.
- **Sources kept live**, in the Balanced and Cinematic profiles: a switch
  for each input and each bus, and one for each channel that hears them. Turning one on
  asks first, with the name of everything viewers would hear at once,
  microphones first. If the audio routing changes afterwards so that the
  same choice would let something else through, everything is delayed until
  you answer again. The choice is read when the stream's sound starts.
- **Delay file folder**: while a delay runs, the stream waits in a file
  in this folder. The default is Open Record's cache folder; **Choose
  folder** picks another one (for example on a larger drive) and **Use
  default** goes back. The page shows the free space of that drive.

The built-in delays are Off, 15 s, 30 s, 45 s, 1 min, 1 min 30 s, 2, 3,
5, 10, 15 and 20 minutes.

## The delay panel

A button beside **Go Live** says the delay in words, with an icon as well as a
colour: for example **Delay off**, **Delay, 1 min**, **Delay per channel**,
**Building, 45 s left**, **Protected, 1 min 30 s**, **Degraded** or **Not
protected**. A delay that is only asked for never reads as protected. Pressing
the button opens a panel above it.

- **The delay**: press **Off**, **15 s**, **30 s**, **60 s** or **300 s**, move
  the slider, or type whole seconds from 0 to 1200. A press applies at once.
  The slider applies where you release it, and the field when you press Enter.
- **Apply to**: **All channels**, or **One channel at a time** to choose one in
  the list. Each channel shows its platform and the delay it plays. Choosing a
  channel only shows it: nothing changes until you choose a delay. The first
  delay you give to one channel leaves the others at the delay they have.
- **Return to live** takes the delay off every channel.
- **Emergency protection** holds everything back, as described below.
- **More** has your presets, for the channels chosen under **Apply to**. While
  a stream is delayed it also has the marks, how a lower delay is reached, and
  the ways to finish.

The panel says in words what the delay does, which channels play below the
minimum and which were suspended. A large drop is asked about there, and a
delay that cannot be applied says why there too. Without a channel, the panel
offers to add one, and the delay for all of them can already be set.

With the keyboard, Tab goes from one part to the next. The arrow keys choose a
delay on the slider or among the five buttons, and Enter applies it. Escape
puts back the delay in force, then closes the panel.

Under **More**, the marks say what you play now: **Menu**, **Matchmaking**,
**Loading** or **Away** until you press it again, for the delay to jump over,
and **Never replay** for moments that must not come back in a replay.

Before you go live, a delay chosen there is for the next Go Live, after a check
that the delay file folder has room for it. While the stream runs it changes the
stream, as the next section says. The shortcuts of
[Hotkeys](user/hotkeys.md#the-production-tab) do the same from the keyboard, for
all the channels.

**Emergency protection** holds everything back from the moment you press
it, whatever the delay: nothing captured later leaves, however old it gets,
until you choose a delay or return to live. The stream and its connections
go on; viewers see what they saw already again, or a pause picture. A
channel that streams live is held back too. When you then choose a delay,
the stream resumes at what is that old and skips the rest, so what happened
just before is shown only if it is older than the delay you choose. The
button says **Emergency: held back** meanwhile. When each channel has its
own delay, the one you choose here ends the hold too: a channel set to more
keeps its own.
A channel you stop and start again meanwhile stays held back too. Pressed
while the stream plays out what waits, it ends the stream at once, and what
waited is not shown. On a stream without a delay it needs room for the delay
you saved, or for 30 seconds when that does not fit.

## Changing the delay while live

The connections, the encoder and the stream go on through every change.

- **Turning it on or raising it** protects at once what is captured from
  then on. While the longer delay builds up, viewers see again what they
  have already seen, when the replay buffer or the stream still holds some
  old enough, or a dark grey picture with a pause sign and no sound. Then
  the stream goes on where it stopped: nothing is lost. Without either,
  the channel stays silent and its platform may close it; Open Record
  connects it again.
- **Lowering it** skips ahead at once. With **Little by little**, under
  **More** in the panel, the end of each group of frames is dropped instead until the delay
  is reached, and the control says about how long that takes. A delay you
  choose on the way, still shorter than the one the stream is at, is
  reached the same way. With **Save
  what is skipped**, what a skip jumps over is written to the recordings
  folder as `Delayed <date> <time>`.
- **Return to live** takes the delay off, the same two ways. The stream
  stays up to one keyframe interval behind.
- A **large drop** asks first when the setting says so, a return to live
  included.
- A longer delay needs a larger file: it is made first, and the change is
  refused in words when the disk has no room. When the drive refuses the
  file only once it is made, the control reads **Degraded: no storage**:
  the longer delay cannot build. Choose it again to make another file, or
  go back to the delay you had.
- **One channel** changes on its own, from the panel: the others keep the
  delay they play, and nothing is reconnected. A channel that is not in the
  stream cannot change until the stream ends. With a relay, all the channels
  have the same delay.
- **All channels**, **Return to live** and the shortcuts change every
  channel, and end the separate delays.
- A stream whose channels stream other canvases, or an encode of their
  own, cannot be delayed once it runs.

## Ending a delayed stream

- **End Live** asks first. Once confirmed, everything captured before is sent,
  the button counting down ("Ends in 0:42"), and the stream ends by itself.
  Channels at 0 stop at once.
- **End Live again** during the countdown asks whether to cut now. What viewers
  have not seen is then dropped.
- **Play what waits, then stop**, under **More** in the panel, does the same as **End Live**
  without asking.
- **Stop now and save what waits** ends it at once and writes the rest to
  the recordings folder.
- With several delayed channels, **More** has the last two for each of
  them.

## What the app does today

- **The delay is read at Go Live.** With a delay set, Go Live first
  checks that the delay file folder has room for the stream (against the
  disk space levels of Settings > Recording) and refuses in words,
  before any channel connects, when it has not.
- **Everything in the stream is held back together.** The video and the
  streamed audio are stored and sent the same delay later, to every
  channel, except the sources you keep live. Each channel connects at once.
  Until the delay has built up, plus up to one keyframe interval, it shows
  what you chose to show, or the grey picture with the pause sign, or
  nothing when that picture could not be made. The control reads
  **Protected** only once every channel is sending delayed content, and
  **Partly protected** while a channel you keep at 0 streams live beside
  them; the panel says how many do.
- **A source kept live** is mixed into the delayed sound as it is
  captured, 50 ms behind at most plus the encoder's own time, and only over
  the delayed stream: while something else fills in, or a lower delay is
  reached by playing faster, it is not heard. A compressor on a bus works
  on the delayed and the live part apart, so the sum may differ slightly
  from your mix. A channel that takes on a delay
  while it streams, and one streamed in Opus over WHIP, delays every
  source. It costs one audio decode and one encode per channel: about 0.7 %
  to 1.1 % of one CPU core in a benchmark on one desktop machine
  (ADR-0243), not measured elsewhere.
- **The leak guard.** Every packet is checked just before it goes to a
  channel, against the clock the capture is stamped on and separately
  from the part that schedules packets, so a scheduling mistake cannot
  send something early: such a packet is refused, not sent.
- **Faults never fall back to live.** When the encoder restarts behind
  the delay, a stored block is damaged or the content stops arriving,
  viewers see again what they have already seen, then what you chose to
  show or the grey picture, until the content is good again; when nothing
  can play, the channel is suspended until the stream stops. If you chose
  to stop the channel instead, it gets nothing more at the first such
  fault. The control says **Degraded** or that it is suspended, and there
  is no step back to live.
- **The temporary file stays private.** The delayed content is kept in a
  file in the delay file folder, never in the recordings folder. It is
  made when the stream starts, sized for the stream's own bitrate, and
  deleted when the stream stops; a file left by a crash is removed at the
  next start. Its path is not written to the logs. It is not encrypted.
- **Your local recording records live.** It is not delayed.
- When the stream runs above the bitrate the file was sized for, the
  oldest content is pushed out and the control reads **Degraded**.

Used on a real stream to YouTube, on one computer (2026-12-28). Other
platforms were not tried: the automated tests send to a local server.

## What the protection cannot cover

- **What was already sent.** Anything sent before you turned the
  protection on is already public. Turning the delay on during a match
  does not hide what viewers saw a minute earlier.
- **Sources you keep live.** Viewers hear them as they happen: a voice
  that names a position gives it away.
- **A delay you lower.** Lowering the delay or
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

## Not in the app

- A low free-space warning on screen while the delay runs.

## Where this is checked

Each rule above comes from the code and its tests: the delay value
(`crates/domain/src/stream/delay.rs`), the settings
(`crates/application/src/ports/preferences/delay.rs`, ADR-0225), the
delay wired into Go Live (ADR-0258, `apps/desktop/src/instant_delay.rs`),
the controller (ADR-0230), its changes while live and the ways a stream
ends (ADR-0300), the leak guard, fallback and slate (ADR-0224),
the ring file (ADR-0223), its folder (ADR-0242), the quick control and
its shortcuts (ADR-0236) and sources kept live (ADR-0243, ADR-0302). The
decision records list what each test covers and what is not verified.
