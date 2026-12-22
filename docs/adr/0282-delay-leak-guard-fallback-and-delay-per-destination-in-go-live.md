# ADR-0282: The leak guard, the fallback order and a delay per destination in Go Live

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.6a, 17.6b, 17.8a, 17.8b, 17.8c, 17.10b;
  ADR-0089 (proposed), ADR-0224 (leak guard, fallback and slate),
  ADR-0231 (lanes fed by a cursor), ADR-0235 (a delay per destination
  and Competitive Protection), ADR-0258 (Instant Delay wired into Go
  Live). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 8.1, § 8.2, § 9 and § 12.
- **Code:** `crates/application/src/services/live/delay/protected.rs`
  (`ProtectedLane`), `live/delay/pumps.rs` (`DelayPumps`,
  `PlannedLane`), `live/delay/plan.rs`, `live/delay.rs`
  (`InstantDelay`), `LiveService::start_stream` in
  `crates/application/src/services/live.rs`,
  `FedLane::push_captured` in `services/delay_timeline/feed.rs`,
  `DelayPlanPreferences` in `ports/preferences/delay_plan.rs`,
  `InstantDelayControl::destinations` in `ports/instant_delay.rs`,
  `crates/storage/src/preferences/delay_plan.rs` (format 24),
  `crates/ui/src/views/settings/delay/destinations.rs`,
  `crates/ui/src/views/production/delay_control.rs`.

## Context

ADR-0258 put Instant Delay in Go Live: one delay for every destination,
read from the saved target, each destination fed by a `CursorFeed`
pumped by a scheduler thread. Three parts of the design were built and
tested apart but not on that path. The leak guard of ADR-0224 sat only
in front of the controller's lane, which the app does not run; the
feeds pushed straight to the streaming lanes, so the delay rested on the
scheduler's arithmetic alone. The fallback order of spec § 8.2 was a
pure function nothing called: a feed that met a new encoder session or
a failed store only logged and waited. The plan of ADR-0235 (one delay
each, Competitive Protection) had no preferences, no Go Live and no
Settings behind it.

## Decision

**A leak guard in front of every delayed lane.** `DelayPumps::new` wraps
each lane in a `ProtectedLane` before any feed exists, so no caller can
hand a feed an unguarded lane. The guard keeps its own
`ActiveProtection`: the lane's delay, and a boundary at the earliest
time, because nothing of a delayed stream ever went out live, so no
content counts as already public. It reads the media clock itself when a
packet arrives and never takes the scheduler's `now`: a scheduler that
runs ahead, or a feed that releases early, cannot move it. The feed
hands every packet over through a new `FedLane::push_captured`, which
carries the capture time; its default forwards to `push`, so existing
lanes are unchanged. A bare `push` proves nothing and is refused.

**The fail-closed order on that path.** A guard refusal, a new epoch
behind the delay (`FeedState::EpochEnded`, the connection's sequence
headers no longer describe what is stored) and an error of the store's
medium go through `fallback::decide`. On this path neither a flashback
nor the slate is prepared (`FLASHBACK`, `SLATE` in `protected.rs`), so
the order ends in suspending the destination: its lane gets nothing
more until the stream stops, and its readout says it failed. A gap, an
overrun or a damaged record are not faults of the order: the feed seeks
a stored keyframe again and the delayed data stays valid. There is no
way back to live.

**A delay per destination.** The settings gain `DelayPlanPreferences`
(defaulted `PreferencesStore` methods, preferences format 24): one
delay for all (the saved target) or one each, the Competitive
Protection minimum, and per destination its delay and whether it may
play below the minimum. At Go Live, `InstantDelay::resolve` makes a
`DelayPlan` of the destinations being started and resolves it: a public
destination below the minimum is raised to it unless the user allowed
it, and is then warned about; in the synchronized mode a raise moves
every destination, to stay in step (ADR-0235). Exposure follows the
platform: only the custom server is exempt; a destination whose target
could not be read counts as public; the relay counts as public and
plays the longest delay asked. Only destinations with a delay above 0
are handed to cursors; the others stream live through the producers.
Whether the stream is delayed at all, and so whether every destination
streams the program canvas rather than its own (ADR-0276), is decided
from that resolved plan: a minimum only exempt destinations meet, or a
delay saved for a channel not starting, delays nothing.
`DelayPumps` makes each lane's feed once the stream's first stored
keyframe is that lane's delay old, keeps the longest delay of content in
the store until every lane is fed, and sizes and checks the storage for
the longest delay.

**What the interface reads.** `InstantDelayControl::destinations`, a
defaulted method, reports each destination of the running stream: its
delay, how far behind it plays (or how much is built), its output state
(`Failed` when suspended, `Disabled` when live) and the minimum it plays
below, if any; the plan is shown only once the stream runs. While each
destination has its own delay, the quick control does not set one delay
for all and says why.

The Instant Delay page of Settings gains a Channels section: one delay
for all or one each, the minimum in seconds, and per channel whether it
is public, its delay and a switch that allows it below the minimum, with
a warning in words for each public channel below it. A change that makes
a large drop in a channel's delay asks first when the page asks before
one. The settings of channels removed since are dropped when the section
reads, as destination numbers can be given again. The quick control's
menu says how many public channels of the running stream play below the
minimum and how many were suspended.

## Consequences

- Nothing a cursor reads reaches a destination unless the guard, on its
  own clock, finds it at least that destination's delay old.
- A destination whose delayed data cannot be used goes silent rather
  than live; the platform then sees no data and may drop the
  connection. The emergency slate would keep it fed; it is not prepared
  on this path (17.6c).
- Each channel's Competitive Protection switch overrides its platform's
  exposure since ADR-0314: a self-hosted platform only friends watch can
  be left out, a custom server covered.
- With no plan saved, Go Live behaves as in ADR-0258.
- A delay field of the Channels section is saved on Enter.
- A suspended destination stays silent until the stream stops; there is
  no way to resume it while live.

## Alternatives considered

- **The guard inside `CursorFeed`.** The feed would check its own
  release with its own `now`: a bug in the feed would move both. A lane
  wrapper with its own clock reading is independent of the feed and the
  scheduler.
- **Suspending on every fault.** A gap or an overrun is recovered by the
  feed at the next stored keyframe without sending anything early;
  suspending there would drop destinations for faults that leave the
  delayed data valid.
- **Every destination in the plan fed by a cursor, at 0 too.** A cursor
  at 0 protects nothing and adds the store's latency to a live
  destination; the producers keep feeding it instead.

## Verification

- `live/delay/protected/tests.rs`: the guard passes content exactly the
  delay old on its own clock and refuses one nanosecond younger; no
  content counts as already public; a bare push is refused; every fault
  ends in a suspended lane that withholds everything after.
- `live/delay/pumps/tests.rs`: a scheduler ten seconds ahead of the clock
  sends nothing and suspends the lane; a scheduler in step is never
  refused; a new encoder session suspends the lane with nothing of it
  sent; a store that fails suspends the lane for good, even once it
  answers again; two lanes at 2 s and 5 s over one store, each never
  earlier than its own delay.
- `crates/streaming/tests/instant_delay_guard.rs`: a delayed Go Live over
  loopback RTMP through a dropped connection and an encoder restart;
  every frame's mark read back at the server was captured at least the
  delay before the clock then, each connection starts at a keyframe and
  nothing of the new configuration arrives.
- `live/delay/plan.rs` and `live/delay_tests.rs`: the plan's rules, and
  Go Live on the fake pipeline with a public channel raised to the
  minimum next to a custom server that streams live, and with one delay
  each and a warned destination. `live/canvases/tests.rs`: a minimum
  that delays no starting channel leaves each on its own canvas.
- `crates/ui/src/views/settings/delay/destinations/tests.rs` and
  `views/production/delay_control/tests.rs`: the warnings in English and
  French, the section saving the minimum, a channel's delay and the
  switch, a refused entry saving nothing, a large drop asked first, the
  settings of a removed channel dropped, and the menu's counts.
- `apps/desktop/src/instant_delay_tests.rs`: a plan saved in the
  preferences file and read again goes through the app's composition to
  the readouts the views read.
- `crates/storage/src/preferences/delay_plan.rs` and
  `crates/storage/tests/upgrade.rs`: format 24 read and written, a
  version 23 file read without a plan, a plan that is not valid read as
  corrupt.

Not verified: a real platform's ingest and how it treats a silent
connection, NVENC or any hardware encoder, the shipped app on screen,
and a screen reader.
