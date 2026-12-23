# ADR-0302: The delay's profile, storage and budgets, and a shortcut for each preset

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.9b, 17.10b to 17.10d; ADR-0089 (Instant Delay),
  ADR-0160 (changeable shortcuts), ADR-0223 (ring file and hybrid
  medium), ADR-0225 (delay settings and presets), ADR-0236 (quick
  control and delay shortcuts), ADR-0242 (ring folder), ADR-0258
  (Instant Delay in Go Live), ADR-0243 (sources kept live), ADR-0300
  (the delay changed while the stream runs). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 4.2 to § 4.4, § 11 and § 12.
- **Code:** `crates/application/src/ports/preferences/delay_policy.rs`
  (`DelayPolicyPreferences`), `UserDelayPreset::keys` in
  `ports/preferences/delay.rs`, `StorageEstimate` in
  `ports/packet_store.rs`, `InstantDelayControl::estimate`,
  `crates/storage/src/preferences/delay_policy.rs` (format 25),
  `RingStorage` in `apps/desktop/src/instant_delay.rs`,
  `crates/ui/src/views/settings/delay/storage.rs` and
  `delay/preset_keys.rs`, `ShortcutTable::with_presets` in
  `crates/ui/src/views/production/hotkeys/custom.rs`; for the sources
  kept live, `services/audio_plan/live_split.rs`,
  `services/audio_routing/kept_live.rs`,
  `services/delay_live_audio/{kept_lane,tap_feed}.rs`,
  `crates/audio-codecs/src/live_mix.rs`, `apps/desktop/src/kept_live.rs`
  and `delay/kept_live.rs` of the settings.

## Context

The app kept the delayed stream one way: a ring file with 5 MiB of
memory. The hybrid medium of ADR-0223 and the memory medium existed and
nothing could choose them, no limit but the free space held the file,
and the page did not say what a delay costs before Go Live. The user's
presets were reached one after the other: one shortcut applied the next
of them, none of them a given one.

## Decision

**A policy kept with the preferences.** `DelayPolicyPreferences` holds
the profile, where the content waits (`Disk`, `Hybrid`, `Memory`), the
memory budget (16 to 4096 MiB, 256 by default) and the largest file (1
to 64 GiB, or none). The Competitive profile, the default, keeps the
content on the disk whatever the storage says
(`DelayPolicyPreferences::effective_storage`); the choice is kept for
when the profile changes back. The port decides that, so the storage,
the page and the estimate agree. Without a saved policy the app does
what it did before.

**The storage follows it.** `RingStorage` reads the policy at each check
and at each start. *Disk* is the ring file of ADR-0223. *Hybrid* adds a
window of the newest content in memory: the budget less the ring's own
blocks, and never more than the file holds. *Memory* makes no file and
needs no folder or free space; the content, sized as the file would be,
must fit the budget. A delay over either budget is refused in words,
which name the budget and never a path, when the delay is set and before
Go Live connects.

**The estimate is the storage's own.** `DelayStorage::estimate` and
`InstantDelayControl::estimate`, both defaulted, give the bytes on disk
and in memory, what is written per second and per hour, and whether the
budgets hold it, without reading the disk. The rate is the highest the
saved encoder settings let a stream reach, at most the 12 Mbit/s of
ADR-0258, so the figure is an upper bound and the page says "at most".
The page shows it for the longest delay a channel could play, with a
warning when Go Live would refuse it; the free space is in the folder
section below.

**The three profiles of spec § 11 are offered.** Competitive and Balanced
came with this policy; Cinematic, which is Balanced with content decoded
and encoded again, is offered since ADR-0301 made it do something.

**A shortcut per preset, kept with the preset.** `UserDelayPreset::keys`
is a keystroke in GPUI syntax or none, so it follows a rename and goes
with a delete. On the Instant Delay page, Set shortcut records the next
keys, as the Hotkeys page does. They meet the rules of every new
shortcut of the Production tab, and `ShortcutTable` holds both kinds, so
neither a preset nor a shortcut of the tab may take the other's keys.
When a saved preset's keys meet a shortcut of the tab all the same (every
shortcut reset to its defaults), the tab wins, and the page says the
preset's shortcut does nothing. Each is bound to `ApplyDelayPreset`,
which carries the delay in seconds rather than the preset's place, so a
binding never applies another preset after a delete. It works in the
Production tab, not in the background: "the next preset" may work there
already.

**How a delay goes down, and what a fault does.** The policy also keeps
whether a lower delay is reached little by little and whether what a skip
jumps over is saved (the two switches of the quick control, ADR-0300,
which were forgotten at each start), and what a channel does when its
delayed content cannot be used: fill with what viewers saw or the pause
picture until it can go on, the default, or stop until the stream ends.
Neither ever goes live.

**Emergency protection (17.10d).** A command of its own to every
controller (`TargetCommand::hold_back`): it fills from the tick that takes
it and does not resume, however old the held content gets, until the next
target. The leak guard keeps the delay in force underneath. A channel that
streams live is taken over first, at the saved delay or 30 s, without
changing the settings; once a delay runs, what it stores in is enough and
no disk is waited for. A catch-up at a higher speed (ADR-0301) ends where
it plays. With a delay per channel, the delay the user sets ends the hold
for all of them, and a channel set to more keeps its own. The next target resumes at the content that is that
old, never before where the output held, so the span held back is skipped.
A stop that would play out what waits stops at once instead. The readout's
states stay as they are (`ProtectedFallback`), and
`InstantDelayControl::holds_back` tells the quick control to say so.

**Sources kept live, end to end (ADR-0243).** The Instant Delay page
lists the inputs and the buses, and the channels that hear them. More kept
live is asked first, each time, with every input that would be heard at
once, microphones first; the answer is kept with the inputs it was given
for, by identifier and name, so a bus that gained an input or a routing
that was replaced delays everything until the user answers again. When a
program's sound is planned, the app resolves the choice over the enabled
channels that have a delay, has the engine split their mixes, and adds the
delayed part of each as a stream track.

- *The split is made on the engine's plan*, not on the routing: the buses,
  tracks, processors and effect chains a kept input goes through are copied
  once without it and once with it alone, as nodes of their own. A linear
  mix adds up to the original; an effect that is not linear works on each
  part. A compressor keyed by a delayed source keeps its key in the delayed
  part only: a live level that moved with it would tell when it plays.
- *A delayed channel publishes the delayed part*, and a channel that
  streams live its whole mix, whatever the choice. A delay asked while the
  stream runs takes over a channel that publishes its whole mix: all of it
  is delayed.
- *The mix sits behind the guard and the output timeline*, in front of the
  streaming lane. Only delayed content gets the live part: over a Replay
  Loop or the pause picture nothing live is heard, so holding everything
  back holds the kept sources back too.
- *The live part is read 50 ms behind the output.* ADR-0243 asked for one
  or two engine blocks; an AAC frame is mixed whole, so with 20 ms the end
  of every frame was still missing, which the first run with real codecs
  showed.
- *When anything refuses* (no codec on this system, no room for a track or
  a tap, another configuration record than the connection announces) the
  channel goes on with the delayed part alone: a kept source is then not
  heard, and nothing is heard early.

**Preferences formats 25 and 28.** `delay_policy`, null until the user changes
it, and `keys` in each preset of `instant_delay`. Version 24 reads both
as null. Version 28 adds `delay_live` and, in the policy, `gradual`,
`save_skipped` and `failure`.

## Consequences

- A user with a slow or worn drive may keep a short delay in memory; one
  who wants the game's disk left alone may too.
- Memory mode holds the whole content in the process: a crash loses it,
  as it loses the ring file at the next start.
- The estimate is at the highest rate, not at the stream's: a stream at
  2.5 Mbit/s takes less than the page says. Go Live sizes the file for
  the stream's own rate.

## Options considered

- **Clamping a delay to the budget:** a delay shorter than asked protects
  less than the user thinks. Refused, with the reason.
- **Preset shortcuts among the changed shortcuts of ADR-0160:** those are
  keyed by a fixed action; a preset is renamed and deleted. Refused.
- **One action per place in the list:** deleting the first preset would
  move every shortcut to the next preset. Refused.

## Verification

- `ports/preferences/delay_policy.rs`, `delay.rs`: the bounds, the
  Competitive rule, the shortcut kept through a rename and gone with a
  delete.
- `crates/storage/src/preferences/delay_policy.rs`,
  `crates/storage/tests/upgrade.rs`: format 25 written and read, the
  version 24 fixture, values that make the file corrupt.
- `apps/desktop/src/instant_delay_tests.rs`: a delay kept in memory
  starts with no file and no free space; the hybrid medium and its file,
  deleted when dropped; Competitive; both budgets refused in words that
  hold no path; the estimate of each.
- `crates/ui/src/views/settings/delay/storage/tests.rs`,
  `delay/tests.rs`, `production/hotkeys/preset_tests.rs`,
  `production/delay_control/tests.rs`: the section and the recording
  from the keyboard in a test window, the estimate in English and
  French, the rules, and the shortcut that reaches the delay until it is
  taken away.

- Emergency protection: `delay_controller/tests/emergency.rs` (delayed,
  live, before the start, through a fault and a finish) and
  `live/delay_tests.rs`.
- Sources kept live: `audio_plan/live_split/tests.rs` (what each part
  hears, over buses, own mixes, two channels and a sidechain),
  `crates/audio/tests/live_split.rs` (the engine renders both parts, which
  add up to the mix within 1e-6 while the streaming mix and the recorded
  track stay bit for bit), `tests/tests/instant_delay_live_audio.rs`
  (Media Foundation's AAC: each tone at its own time, nothing live over a
  filler), `live/delay_tests.rs` (Go Live publishes the delayed part only
  while delayed), `apps/desktop/src/kept_live_tests.rs` (the choice
  resolved, the split shared and let go of) and
  `delay/kept_live/tests.rs` (the warning answered from the keyboard).

Not verified: a kept source heard at a platform, on a real device, or over
hours; the page and the shortcuts in the shipped window, a real
screen reader, and the cost of a large window or of memory mode under a
real stream.
