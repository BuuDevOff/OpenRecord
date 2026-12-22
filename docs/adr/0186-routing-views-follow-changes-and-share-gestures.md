# ADR-0186: Routing views follow each other's changes and share gesture numbers

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1a (the routing matrix), 6.1y (the patchbay),
  6.5 (mixer strips with monitoring); ADR-0021 (the routing service, its
  undo history), ADR-0074 (the mixer strips), ADR-0109 (meters and the
  stale rule), ADR-0151 (the patchbay in the mixer dock), ADR-0153
  (Simple and Advanced modes), ADR-0154 (per-source monitoring),
  ADR-0184 (sends to Aux buses).
- **Code:** `crates/application/src/services/audio_routing/changes.rs`
  (`RoutingWatch`, `AudioRoutingService::watch`, `revision`,
  `new_gesture`, `edit_with_gesture`),
  `crates/application/src/services/audio_routing/heard.rs` and
  `crates/application/src/services/audio_plan/heard.rs`
  (`heard_on_monitor`); in the UI, `views/routing_matrix/mod.rs`,
  `views/routing_modes/simple.rs`,
  `views/production/mixer/patchbay/{mod,jobs}.rs` and
  `views/production/mixer/routes.rs`.
- **Supersedes / superseded by:** none.

## Context

Four views edit the same audio routing through `AudioRoutingService`:
the mixer's strips, the patchbay, the Simple list and the routing matrix
of Settings. Each keeps its own copy of the draft. Three gaps were left
by the rounds that built them:

1. **A view did not follow edits made elsewhere while it was open.** The
   matrix read the routing when it opened, after its own changes, and
   when Settings asked it to; a fader moved in the mixer, a link drawn in
   the patchbay or an undo there left the matrix showing an old routing
   until something else made it read again.
2. **Gesture numbers were each view's own.** The service merges the
   edits of one gesture (`EditGesture`) on the same node or connection
   into one undo step. The mixer numbered its gestures from 1, the
   matrix from 1, the Simple list from 2^40: a held key in one view
   followed by a drag in another on the same node with the same number
   would have become one step, and only the Simple list's offset kept
   that from happening there. The patchbay's link gain keys (`[`, `]`)
   had no gesture at all: holding one made one undo step per repeat,
   where the matrix and the faders make one per held key.
3. **A strip did not say where its sound goes besides its fader.** The
   monitoring button of an input shows the mode the user chose, not
   whether the monitor hears it (the plan leaves the send out when the
   monitoring bus leaks into a recording, or for a loopback of the
   monitoring device; Master into the monitoring bus carries every input
   without any mode; solo replaces it all). Buses and tracks had no
   monitoring indication at all, and nothing on the strip said whether
   it sends to Aux buses.

## Decision

### 1. The service keeps a revision that views watch

`AudioRoutingService` keeps a revision, a number that grows after every
change of its state: an edit, an undo or redo, a discarded draft, a
preset, a destination's mix, the viewport. It is bumped where the state
is changed, not where an outcome is decided: the service's lock is a
guard (`Locked`) that marks the state changed when it is borrowed
mutably and moves the revision on when it is released, so an edit that
leaves the draft invalid (`Pending`), one whose store failed after the
draft moved, and any method added later are all seen. A refused command,
which never borrows the state mutably, moves nothing. A borrow that
changed nothing (an undo with nothing to undo) moves it too; a view then
reads a draft equal to its own, at the cost of one read.

`watch()` gives a `RoutingWatch`; `changed().await` resolves once the
revision moved past the one it last saw and gives the new one. Wakers
are kept in a list under their own lock and woken after the state's lock
is released; a watch looks again after registering, so a change between
its look and its registration is not lost. Many changes while a view is
busy wake it once: a key repeating thirty times a second queues one read,
not thirty. `watch`, `revision` and `new_gesture` take no lock of the
state and may be called on the UI thread; everything else still runs on
the background executor.

The routing matrix and the mixer's panel follow the routing for as long
as they live. The matrix keeps
the watching task in a field, so dropping the view stops it, and on a
change it reads the draft again unless one of its own changes, undos or
redos is on its way; then the read it makes when its queue is through
shows the other view's change too, and the change it shows before the
routing has it is never overwritten by an older draft. The mixer's
panel waits, on a change, until its own strip, trim, monitoring, effect
and name edits and its undos are through, then reads the draft and what
the monitor hears; a solo pressed on one strip therefore relights every
strip's monitoring dot, which the panel did not read again before.

### 2. The service numbers gestures

`new_gesture()` hands out numbers no other call gave, from 2^32 up, away
from the small numbers tests and older callers use. The mixer's strips
and effects editor, the matrix and the Simple list take theirs from it;
the Simple list's 2^40 offset is gone.
`edit_with_gesture(gesture, build)` applies any command under a gesture
(a new internal target, `Gestured::Edit`): edits of one gesture with
nothing in between are one undo step, whose undo is the first edit's, so
a caller keeps one gesture only for edits of the same things. The
patchbay's `[` and `]` use it: the first press takes a new gesture, a
repeat of the held key continues it, any other key or a press of the
pointer ends it; `0` (back to unity) and the link menu's reset stay one
step each. An edit made by another view between two repeats ends the
gesture in the service, as any other change does, so the repeat after
it is a step of its own.

### 3. A strip's routing at a glance

Each strip gets one line under its buttons, with no Tab stop: the number
of Aux buses its sends carry sound to ("2 aux"; a muted send, and every
send of an input monitored only, whose routes the plan drops, do not
count), and a dot lit in the accent colour when the monitoring bus hears
the node. A screen reader reads the line as one group: "Mic: sends to 2
Aux buses; heard on the monitor". The sends themselves are edited in
their own blocks under the pan and in the patchbay (ADR-0184); the mode
from the input's monitoring button (ADR-0154).

What the monitor hears is read from the plan, not re-derived in the
view: `audio_plan::heard::heard_on_monitor` builds the plan of the
applied routing and lists every node that reaches the routes' monitoring
bus through connections that carry its signal: unmuted, and not reading
the post-fader signal of a muted node, the node itself included, so a
muted strip is not heard through its post-fader routes (the plan's own
check for doubled sends, `already_reaches`, leaves the input's mute
aside, since the send it decides on would be silenced too). The bus
itself is left out;
`AudioRoutingService::heard_on_monitor` gives it for the applied routing
and the mixer reads it in the same background read as the draft.

## Consequences

- The routing matrix shows what the routing holds whatever view changed
  it, without being asked to read again.
- No two views' gestures can merge into one undo step; a held link gain
  key in the patchbay is one undo step, as in the matrix and on a fader.
- The revision and its watches are additive: no existing item of a port
  changed, and the service's other methods keep their signatures.
- A borrow of the state that changed nothing still wakes watchers: one
  needless read each time, never a wrong one.
- `heard_on_monitor` builds a plan per read, off the UI thread; its cost
  was not measured.

### Not done yet

- The patchbay and the Simple list do not watch the revision yet; they
  read the routing when they are shown and after their own edits.
- The routing line sits in the column beside the fader; at the mixer's
  smallest height that column was already taller than the fader, and
  the line adds one caption line to it.
- Not looked at on screen; the strings are English only.

## Verification

- `changes.rs`: a watch wakes once for three edits and not for reads,
  then sees the last revision; an edit, an undo, a redo, a discarded
  draft and a saved preset each move the revision, a refused command
  does not; a change made before the await is not lost; gesture numbers
  never repeat and start above 2^32; edits of one gesture are one undo
  step and edits without one are a step each.
- `audio_plan/heard.rs`: nothing is heard without a monitoring bus or a
  route into it; a monitored input, monitor only or monitor and output,
  is heard through its send; Master into the monitoring bus makes
  Desktop Audio, the microphone and Master heard; a muted Master leaves
  nothing heard, a muted microphone is not heard through Master but is
  through a pre-fader route of its own, a muted monitored input is not
  heard; solo leaves only the soloed node.
  `audio_routing/heard.rs`: the service's answer follows a mode and its
  undo.
- `views/routing_matrix/tests.rs` (headless GPUI, 1440 x 900): an edit
  made through the service shows with no reload asked and the cursor
  kept on its crosspoint; an edit made elsewhere while the matrix's own
  connection is still on its way keeps both, in the routing and on the
  grid; an edit made elsewhere between two repeats of a held gain key
  gives three undo steps, and the matrix follows each undo made
  elsewhere.
- `views/production/mixer/patchbay/tests.rs` (headless GPUI, 1200 x
  800): a press and four repeats of `]` are one undo step, a second hold
  another. In the matrix, the keys reach `gain_key` with the event's
  `is_held`; its footer's gain buttons are clicks, one step each, which
  a pointer cannot repeat.
- `views/production/mixer/routes.rs`: the count of sends that carry
  sound, a muted send and an input monitored only, Master's track route
  not counted, and what a screen reader says.
  `views/production/mixer/tests.rs` (headless GPUI, 1440 x 900): with
  Desktop Audio and Track 1 into the monitoring bus and a send to an Aux
  bus, Desktop Audio's line reads one send and lit, Master's lit through
  Track 1, the Aux bus and the monitoring bus out; the line is drawn
  under the clipping indicator; soloing the Aux bus lights it and
  Desktop Audio through it and puts Master out. A solo pressed on a
  strip from the keyboard puts Master's dot out with no reload asked,
  and an undo made through the routing, as another view would, lights it
  again.
  `tests/tests/ui_mixer_meters.rs` still allocates the same on every
  render.
- Not verified: on screen, with a screen reader, on real devices.

## Alternatives considered

- **Each view polls `draft()` on a timer.** Rejected: a read clones the
  whole document and may wait for the state's lock while an edit writes
  the disk; a timer also shows a change late or reads for nothing.
- **A channel per subscriber (`futures::channel::mpsc`).** Rejected: the
  UI crate has no `futures` dependency and no new dependency may be
  added; a bounded queue per view would also need coalescing by hand. A
  waker list over an atomic revision coalesces by construction.
- **Bump the revision in `commit` only.** Rejected: an edit that leaves
  the draft invalid, a storage error after the draft moved, a discarded
  draft and the viewport all change what a view shows without an
  `Applied` outcome.
- **Keep per-view numbering with larger offsets per view.** Rejected:
  every new view would need its own range, and nothing would check it.
- **Count every connection out of a node as a send.** Rejected: a strip
  already says where its fader goes; the line is about what leaves the
  main path (Aux sends) and what the user hears.
