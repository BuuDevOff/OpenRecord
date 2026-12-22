# ADR-0184: Sends to Aux buses, before and after the fader

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.6 (input/output buses, master bus, per-source
  monitoring, sends, routing matrix and independent tracks); ADR-0021
  (the routing model: connections with a gain, a mute and a tap point),
  ADR-0071 (effect chains on a node's pre-fader signal), ADR-0074 (the
  mixer strips), ADR-0110 (input trim), ADR-0135 and ADR-0151 (the
  patchbay), ADR-0154 (per-source monitoring).
- **Code:** `crates/domain/src/audio_routing/sends.rs` (`AuxSend`,
  `SendSettings`, `SendError`, `RoutingDocument::sends_of`,
  `send_targets`, `add_send_command`, `set_send_command`,
  `remove_send_command`);
  `crates/ui/src/views/production/mixer/rows/sends.rs` (the sends of a
  strip);
  `link_label` in `crates/ui/src/views/production/mixer/patchbay/paint.rs`;
  `crates/audio/tests/sends.rs` and `crates/audio/tests/sends_no_alloc.rs`.
- **Supersedes / superseded by:** none.

## Context

TASK.md 6.6 asks for sends. The routing model of ADR-0021 can already
express them: a connection has its own gain, its own mute and a tap
point that reads its source before or after the fader, and the engine
renders both taps. What was missing is everything around that:

- nothing named a send, so a strip could not list its sends, and
  nothing checked that a send entered an Aux bus;
- the mixer strips drew no send, and the patchbay drew a pre-fader link
  exactly like a post-fader one, so the tap point of a link could not be
  seen;
- no test showed, on rendered audio, that a pre-fader send ignores the
  fader and a post-fader send follows it.

## Decision

### 1. A send is a connection into an Aux bus

A send is not a kind of its own. It is a `Connection` whose `to` is a
bus of kind `Aux`:

- its gain is the **send level** (linear, `0..=MAX_GAIN`, +24 dB);
- its mute silences **that send alone**;
- its tap point puts it **before the fader** (`PreFader`) or **after
  it** (`PostFader`);
- its channel map, if it has one, is kept by every send edit.

The document format does not change: `audio-routing.json` already
stores every connection with its gain, mute and tap. A routing file
written before this ADR has its sends already, as connections into Aux
buses.

`RoutingDocument::sends_of(node)` lists a node's sends in connection
order; `send_targets(node)` lists the Aux buses it may still send to.
`add_send_command` checks the new send with the patchbay's own
`check_connect`, so a send that would close a feedback loop, double a
connection, overflow the routing or bring a new validation issue is
refused with that reason before it reaches the routing.
`set_send_command` changes level, mute and tap in one command (or
returns `None` when nothing changes) and refuses a level out of range or
a connection that is not a send.

### 2. Where each tap reads

As the engine already renders it (ADR-0021, ADR-0071, ADR-0110); every
row but the effect chain is pinned by the tests below on rendered audio:

| Stage of the source node | Pre-fader send | Post-fader send |
| --- | --- | --- |
| Input trim | follows it | follows it |
| Effect chain (from ADR-0071, not retested here) | hears it | hears it |
| Fader | ignores it | follows it |
| Mute of the source | ignores it | silent while muted |
| Pan (stereo nodes) | ignores it | follows it |
| Send level and send mute | follows them | follows them |

An input in *monitor only* mode (ADR-0154) reaches the monitoring bus
and nothing else; its sends stay in the document but are left out of
the plan, since an Aux bus may feed a recording or a stream. They come
back when the mode does.

### 3. Edits through the routing service

The routing service needs no new method. A send's level goes through
`AudioRoutingService::set_connection_gain` with an `EditGesture`, so the
edits of one level drag or one held key on the same send make one undo
step, as a fader's do; a change of its mute or tap goes through
`edit_with` and `RoutingDocument::set_send_command`, one undo step of
its own. A refused send (`SendError`) changes nothing; the strip shows
its reason.

A level, a send mute and a source's fader or mute change parameters
only: the engine ramps to them without a new graph. Moving a send
across the fader changes the connection's tap, which the engine treats
as a new connection: a new graph, swapped in at a block boundary with
the cross-fade of ADR-0021.

### 4. Drawn in the strip and the patchbay

- **Strip.** Under the pan, a strip shows one line per send: a
  "Pre"/"Post" button, a level bar on the fader's scale, filled in the
  Aux bus's colour up to the level with the bus's name over it (the
  fader's keys, a press or a drag along it, a double click back to
  0 dB), and a mute button. Each is a Tab stop with a spoken name
  ("Level of the send from Mic to Reverb", its value in decibels). Two
  lines show at once and more scroll, so sends never take more than
  34 px from the fader. A strip without sends draws nothing more. Its
  texts are built when the routing is read, never while drawing.
- **Patchbay.** A link that reads its source before the fader is
  labelled "Pre" (with its gain when not at 0 dB, "Pre -6.0 dB") at the
  middle of its curve; a post-fader link keeps only its gain, as
  before. Sends are added in the patchbay by drawing a link into an Aux
  bus, and removed there.

## Options considered

### A list of sends on each strip in the document

A `sends: Vec<Send>` on inputs, buses and tracks, apart from the
connections.

- Pros: matches the console metaphor directly.
- Cons: a second way to say "this node feeds that bus", which validation,
  the plan builder, presets, the patchbay and the routing matrix would
  each have to reconcile with the connections; a document format change.
  Rejected.

### A Send node kind between the source and the Aux bus

- Pros: a send could carry its own effects and meter.
- Cons: two connections and a node per send, a format change, and a
  graph that grows with every send. A connection already has the level,
  mute and tap a send needs. Rejected.

### Sends to any bus, not only Aux buses

- Pros: more general.
- Cons: a "send" to the Master or a Monitor bus is an ordinary route,
  already drawn and edited as a link; calling every connection a send
  would put every route of the strip in its send blocks. The patchbay
  still draws any link, pre- or post-fader. Kept to Aux buses.

## Consequences

- The section 6 parent item gains sends with tests on rendered audio;
  it still needs real device paths for monitoring (6.10b) before it can
  be ticked.
- Additive changes only: the domain items listed above. No port, no
  service method, no error variant, no format change and no new
  dependency.
- Known limits:
  - the strip has no button to add or remove a send: that is done in
    the patchbay, by drawing or deleting a link into an Aux bus;
  - the patchbay has no menu entry or key yet to move a link before or
    after the fader; the strip's "Pre"/"Post" button does it for sends,
    and `link_tap_command` exists in the domain for the patchbay to use;
  - the patchbay's "Pre" label is written only at a zoom where titles
    are drawn, as the gain labels are;
  - the level's readout is spoken, not drawn: the strip is too narrow
    for the bus's name and a readout side by side;
  - nothing of this was looked at on screen.

## Verification

Windows 11 Pro 10.0.26300, rustc 1.100.1.

- `cargo test -p openrecord-audio --test sends`: 6 passed. A microphone
  (660 Hz, 0.4) sends to Aux "Pre" before its fader and Aux "Post"
  after it; the routing is edited through domain commands and
  `build_plan` while the offline engine runs, and each comparison is
  made a block after the one-block ramp. At faders 0.5, 0.25, 0.1, 0 and
  2.0, muted, and panned hard left, the Pre bus is the microphone's
  signal bit for bit; the Post bus is the signal times the fader (and
  the pan) within 1e-6, and all zero while muted. As printed:
  "fader 0.25: mic peak 0.4000, pre peak 0.4000, post peak 0.1000",
  "fader 0: … post peak 0.0000", "fader 2: … post peak 0.8000". A send's
  level (0.5, 2.0) and mute act on that send alone; moving each send
  across the fader swaps what it follows; a trim of 0.5 halves both;
  in the block where the fader ramps from unity to silence, the Pre bus
  is bit-exact and the Post bus never exceeds the signal and ends
  silent. Monitored only, the microphone leaves both Aux buses silent
  while the monitoring bus carries it bit for bit; back to off, both
  sends carry it bit for bit again.
- `cargo test -p openrecord-audio --test sends_no_alloc`: "send edits:
  500, armed blocks: 1500, graph swaps: 300, parameter updates: 200,
  allocations: 0, deallocations: 0".
- `cargo test -p openrecord-domain sends`: the send model (listing,
  targets, refusals for a non-Aux bus, a duplicate, a loop and a level
  out of range, one undoable command with the channel map kept,
  removal).
- `cargo test -p openrecord-ui mixer::rows::sends` and
  `patchbay::paint`: headless GPUI at 1440 x 900; the strip draws both
  sends with their bus and tap, a press and two key repeats on a level
  are one undo step at -3 dB and reach the engine plan, the tap and
  mute buttons change their send alone (three presses, three undo
  steps), a press half way along the bar sets -18 dB, three sends take
  34 px (two lines) and the fader keeps the rest; the patchbay label of
  each tap and gain.

### Not verified

- Nothing was looked at on screen; the strip's height with several
  sends in a short dock is not checked by eye.
- No real device, no threaded mixer: every audio test uses the
  manually driven engine over simulated devices.
