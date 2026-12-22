# Instant Delay — user guide

Instant Delay holds your stream back by a delay you choose, from 0 to
20 minutes, and lets you raise, lower or remove it while you are live,
without restarting the stream. It is meant for competitive games
(stream sniping, leaked positions or voice) and live productions.

> **Not in the app yet.** This build keeps your Instant Delay settings
> but does not delay the stream: Settings > Instant Delay says so at the
> top of the page. The parts that do the delaying (the packet store, its
> ring file, the delay controller, the leak guard, the emergency slate,
> the live audio mix) exist as tested code but are not connected to Go
> Live. Each section below says what you can use today and what is
> built but not wired. The roadmap is section 17 of
> [`TASK.md`](../../TASK.md); the design is
> [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md).

## What you can use today

**Settings > Instant Delay** keeps:

- **The delay**, in whole seconds from 0 to 1200, or in minutes and
  seconds from 00:00 to 20:00 (choose the unit under "Show delays in";
  switching unit never changes the value). There are no fractions of a
  second and no unlimited delay. A slider moves by the second, and the
  "One second less" and "One second more" buttons step it. An entry is
  checked while you type: a partial entry stays as text and is not
  saved until it is valid.
- **"Ask before a large drop"** (on by default): a large drop is a
  lowering of at least 10 seconds that halves the delay or takes 5
  minutes or more away, for example 120 s to 60 s, or 10:00 to 05:00. A
  lowering of less than 10 s never asks.
- **Your presets**: up to 16, each a name of 1 to 32 characters (one
  line, unique ignoring case) and a delay within the same limits.

The built-in delays of the design are Off, 15 s, 30 s, 45 s, 1 min,
1 min 30 s, 2, 3, 5, 10, 15 and 20 minutes.

## What the protection covers, once wired

These rules are what the built code does in its tests; none of them
acts on a stream in this build.

- **Everything in the stream is held back together.** The video (game,
  webcam, overlays, alerts drawn on the canvas) and the streamed audio
  (game, microphone, voice chat, alerts) are stored and sent the same
  delay later: the streamed audio mix is stored with the video and read
  back with it.
- **The protection starts when you turn it on.** Content captured from
  that moment on leaves no earlier than its capture time plus the delay.
  A leak guard checks every packet just before it goes to the
  connection, separately from the part that schedules packets, so a
  scheduling mistake cannot send something early: such a packet is
  refused, not sent.
- **Raising the delay applies at once.** While the longer delay builds
  up, the stream plays filler: a Replay Loop of content viewers have
  already seen, or, when there is none that the guard allows, the
  emergency slate. Nothing captured after the raise leaves before the
  new delay.
- **Lowering the delay is always your act.** It applies only on your
  command, and asks first for a large drop if the setting is on. Setting
  0 turns the protection off.
- **Faults never fall back to live.** When the delayed content cannot be
  used (a full or removed disk, a corrupt block, a lost history after a
  reconnect, a change of the stream's encoder settings), the destination
  plays, in this order: the delayed content if it is still valid, an
  allowed flashback, the emergency slate (a dark grey picture with a
  pause sign and silent audio, prepared with the stream's own encoder
  settings), or it is suspended. There is no step back to live.
- **The temporary file stays private.** In the disk mode the delayed
  content is kept in a ring file in Open Record's cache folder, never in
  the recordings folder. It is deleted when the delay stops, a file left
  by a crash is removed at the next start, and its path is not written
  to logs. It is not encrypted.

## What the protection cannot cover

- **What was already sent.** Anything sent before you turned the
  protection on, or before you raised the delay, is already public.
  Turning the delay on during a match does not hide what viewers saw a
  minute earlier.
- **A delay you lower.** Lowering the delay, or returning to live, makes
  viewers see content sooner. The skipped part is not shown, but
  everything after it reaches viewers with the new, shorter delay.
- **Destinations at 0.** A destination you keep at 0 (for example a
  private server) gets everything live. Your local recording always
  records live; it is not delayed.
- **The platform's own latency.** Network, ingest, transcoding and
  player buffers come on top of the delay and are outside Open Record:
  viewers are usually further behind than the delay, never less, but
  Open Record cannot measure or remove that part.
- **Anything outside the stream's audio and video.** Instant Delay holds
  back the packets of the stream only. What you type in a platform's
  chat, a title or category you change, a clip or a post you make, your
  voice in a call with other players, and a plugin that sends data on
  its own are not delayed.
- **Sources you keep live.** If you choose to keep a source live (see
  below), viewers hear it as it happens.

## Sources kept live (built, not wired)

By default every source is delayed with the video. The built code lets a
source be kept live instead: a microphone, music or alerts, chosen as
inputs or as a bus (every input mixed into that bus), for every delayed
destination or only some. It is not in the app yet: there is no setting
for it, and the audio engine does not make the two mixes it needs. How
it works once wired:

- **A privacy warning comes first.** It lists every input that would be
  heard without the delay, microphones first. Nothing is kept live until
  you accept it, and a bus that gained an input since needs a new
  warning.
- **Never in the Competitive profile.** That profile keeps every source
  delayed.
- **Only what the destination already carries.** Keeping a source live
  never adds it to a destination's mix; a destination at 0 is not
  changed (everything is live there already).
- **How it sounds.** The destination's mix without the kept sources is
  delayed with the video; the kept sources are added live, and the sum
  is encoded again. The delayed sound stays exactly in time with the
  delayed picture; the live sources are as recent as the output allows,
  behind real time only by the small margin the audio engine needs to
  deliver them. During the emergency slate the live sources are not
  sent.
- **Cost.** One audio decode and one encode per destination that keeps
  a source live: about 0.7 % to 1.1 % of one CPU core in a benchmark on
  one desktop machine (ADR-0243). Not measured elsewhere.

## Not in the app yet

- The quick control next to Go Live (current and target delay, time
  left to build, the protection state in words, Return to live, the
  presets) and the shortcuts.
- Per-destination delays in the app, and Competitive Protection (a
  minimum delay for public destinations, with a warning for each one
  left below it).
- The choices when you stop with delayed content still pending (stop
  now, finish the delayed stream, save the rest as a clip).
- The replay buffer on the same store.

## Where this is checked

Each rule above comes from the code and its tests: the delay value
(`crates/domain/src/stream/delay.rs`), the settings
(`crates/application/src/ports/preferences/delay.rs`, ADR-0225), the
controller (ADR-0230), the leak guard, fallback and slate (ADR-0224), the
ring file (ADR-0223) and sources kept live (ADR-0243). The decision
records list what each test covers and what is not verified.
