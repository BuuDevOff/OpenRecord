# ADR-0302: The delay's profile, storage and budgets, and a shortcut for each preset

- **Status:** Proposed
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.10b, 17.10c; ADR-0089 (Instant Delay),
  ADR-0160 (changeable shortcuts), ADR-0223 (ring file and hybrid
  medium), ADR-0225 (delay settings and presets), ADR-0236 (quick
  control and delay shortcuts), ADR-0242 (ring folder), ADR-0258
  (Instant Delay in Go Live). Specification:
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
  `crates/ui/src/views/production/hotkeys/custom.rs`.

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

**Two profiles are offered.** Cinematic (spec § 11) is Balanced with room
for slow motion and time-stretch, which no build has; offering it would
offer a choice that does nothing. The port and the file know it, the
page shows it as Balanced and keeps it until the user chooses.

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

**Preferences format 25.** `delay_policy`, null until the user changes
it, and `keys` in each preset of `instant_delay`. Version 24 reads both
as null.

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

Not verified: the page and the shortcuts in the shipped window, a real
screen reader, and the cost of a large window or of memory mode under a
real stream.
