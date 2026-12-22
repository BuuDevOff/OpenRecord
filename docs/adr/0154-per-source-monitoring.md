# ADR-0154: Per-source monitoring

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.5 (mixer strips with monitoring), 6.6
  (per-source monitoring), 6.10b (feedback prevention); ADR-0021 (the
  routing model and the Monitor bus), ADR-0074 (audio in the app, solo on
  the Monitor bus), ADR-0113 (monitor buffers, latency and the feedback
  guard), ADR-0136 (monitoring kept apart from every other output).
- **Code:** `crates/domain/src/audio_routing/monitoring.rs`
  (`MonitorMode`, `monitor_feedback`, `RoutingDocument::monitor_command`),
  `Input::monitor` in `crates/domain/src/audio_routing/model.rs`;
  `crates/storage/src/audio_routing/schema.rs` (format 5);
  `apply_monitoring` in `crates/application/src/services/audio_plan.rs`;
  `AudioRoutingService::set_input_monitoring` in
  `crates/application/src/services/audio_routing/monitoring.rs`;
  `crates/ui/src/views/production/mixer/monitor.rs`;
  `crates/audio/tests/source_monitoring.rs`.
- **Supersedes / superseded by:** none. Revisits the alternative "a
  per-source monitor send" that ADR-0113 set aside.

## Context

The Monitor bus is fed by ordinary connections (ADR-0021): to hear a
microphone in headphones without recording it, a user had to draw a
connection into the Monitor bus and cut the microphone's other routes
by hand, then draw them again to record it. Broadcast tools offer this
per source, as three choices: monitoring off, monitor only (mute the
output) and monitor and output. The mixer strips had no way to set it.

ADR-0113 rejected a per-source monitor send because it would change the
document format. The format has moved on since (version 4 added the
input trim), and the three choices cannot be expressed by the existing
connections without rewriting the user's graph.

## Decision

### 1. A mode on every input, nothing else in the document

`Input::monitor` is a `MonitorMode`: `Off` (the default), `MonitorOnly`
or `MonitorAndOutput`. The document stores the mode only. Its
connections are never rewritten, so setting a mode back to `Off` gives
back the routing exactly as it was. The mode is not checked by
`validate`: a saved file that fails `validate` is set aside as corrupt
(ADR-0136 gives the same reason for keeping monitoring rules apart).

`Routes::monitoring` keeps naming the monitoring bus and its device.
When the device is `None`, the monitor plays on the default playback
device, followed as Desktop Audio follows it.

### 2. What the plan does with it

`build_plan` (application) turns the modes into the engine's plan before
solo is applied:

- A monitored input gets a post-fader connection at unity gain into the
  monitoring bus of the routes. Post-fader, so its fader and mute act on
  what is heard, as on every other route.
- An input monitored *only* keeps no other connection, pre- or
  post-fader, except into a Monitor bus that feeds no recorded or
  streamed output (`separation_issues`; a connection the user drew into
  one that does is left out too), and none of the custom
  destination mixes that list it: its audio reaches no recorded track,
  no streaming mix, no VOD track and no destination. These connections
  are left out of the plan rather than muted: the feedback guard of
  ADR-0113 walks muted connections too, and would take a muted
  connection into Master for a path from the input into a Monitor bus
  that Master feeds.
- No send is added when the input already reaches the monitoring bus
  through connections that carry it (unmuted, and not through the
  post-fader signal of a muted node other than the input itself): the
  user's own route, such as Master into the Monitor bus, already plays
  it, and a send would double it.
- No send is added when the monitoring bus feeds an output other than
  monitoring (`separation_issues`): the send would carry monitored audio
  into a recording or a stream. An input monitored only is then heard
  nowhere until the routing is fixed.
- Solo still replaces whatever a Monitor bus hears, sends included. A
  Monitor bus that feeds an output other than monitoring does not hear a
  soloed input monitored only, nor a soloed node that a Monitor bus
  feeds: solo must not carry into a recording or a stream what the mode
  keeps out of it.

The engine is unchanged: the modes are connections of the plan it
already runs, so the real-time path, its allocation-free blocks and its
graph swaps are those of ADR-0019 and ADR-0112.

### 3. Feedback prevention

Two layers, by what can be known where:

- `monitor_feedback` (domain) flags what the document alone can tell: a
  default loopback ("Desktop Audio") while no monitoring device is named
  (both are the default playback device), and a loopback of the named
  monitoring device's endpoint. `RoutingDocument::monitor_command`
  refuses a monitored mode on such an input, with the reason, and
  `build_plan` adds no send for one found in a file written by hand or
  by another build.
- Everything that depends on the devices present (a default loopback
  when the named device happens to be the default, a microphone of the
  same physical device) is left to `guard_monitoring` (ADR-0113), which
  mutes the send like any other connection into the Monitor bus that
  carries the source. It must run again whenever the plan is applied or
  a default device changes.

### 4. Edits and the mixer

`RoutingDocument::monitor_command` gives one undo step. For a first
monitored input it also names the first Monitor bus of the document the
monitoring route, or adds a stereo "Monitor" bus, in the same step;
turning monitoring off keeps the bus. `AudioRoutingService::set_input_monitoring`
applies it to the draft like every edit and returns
`AudioRoutingError::Monitor` for a refused mode, with nothing changed.

Each input strip of the mixer has a small button beside its effects
button showing the mode ("Mon", "Only", "Mon+"), a Tab stop between the
effects button and the fader. It opens a menu of the three modes as
radio items: arrows, Home and End move, Enter or Space chooses, Escape
or Tab closes and returns the focus to the button. Modes that
`monitor_feedback` refuses are shown disabled with the reason.

### 5. Storage

The routing file and routing presets move to version 5, with
`"monitor": "off" | "monitor_only" | "monitor_and_output"` on every
input. Files and presets of versions 1 to 4 are read with every input
off; an unknown value makes the file corrupt, as any other.

## Consequences

- A source can be heard in headphones without being recorded or
  streamed, and back, without touching the graph; each change is one
  undo step.
- Version 5 files are refused by older builds, as every format change
  is.
- What reaches recordings and streams for an input monitored only is
  exactly the routing without that input (shown bit for bit through the
  offline engine).
- Monitoring a headset microphone on the same headset stays refused by
  the guard, as ADR-0113 decided; no override yet.
- The send is skipped when the input already reaches the monitor
  through a bus. If the guard then mutes that bus's feed into the
  Monitor bus because of another source (Master carrying Desktop Audio
  on the default speakers), the input is not heard on the monitor
  either: the guard names it in `also_silenced`, but the plan does not
  add the send back. Rebuilding the sends after the guard runs is left
  for when the app wires the guard.

### Not done yet

- The engine still has no playback output: the Monitor bus is rendered
  and tapped but no device plays it, so nothing is audible yet
  (ADR-0113). Opening one is the next step, with the monitor device and
  buffer of `resolve_monitor_output`.
- The app does not call `guard_monitoring` when it applies a plan or
  when a default device changes; the wiring belongs to the desktop
  shell.
- Nothing lets the user name the monitoring device yet; it is the
  default playback device until then.
- Not looked at on screen; not tried on real devices.

## Verification

- `crates/domain/src/audio_routing/monitoring.rs`: the modes, a first
  monitored input bringing its bus as one undo step and the inverse
  taking both back, an existing Monitor bus taken as the route, and the
  refusals (Desktop Audio on the default speakers, a loopback of the
  named device) next to the accepted ones (another device, a
  microphone).
- `crates/storage/src/audio_routing/schema.rs`: modes round-trip in the
  file and in presets; a version 4 file, with or without the field,
  reads every input off; an unknown mode is corrupt.
- `crates/application/src/services/audio_plan.rs`: monitor only keeps
  the send and drops the post-fader, pre-fader and custom-mix routes,
  and a connection of the user's into a Monitor bus that feeds a
  recorded track;
  monitor and output adds one send and none when Master already feeds
  the Monitor bus, unless Master or its feed is muted; no send into a
  leaking Monitor bus, without a route, or for Desktop Audio on the
  default speakers; solo replaces the sends.
- `crates/application/src/services/audio_routing/monitoring.rs`: the
  service's plan, one undo step, the refusal leaving draft, document,
  history and engine untouched.
- `crates/audio/tests/source_monitoring.rs`, through the offline engine
  over simulated devices with six recorded tracks, the streaming mix, a
  VOD track and two destination mixes: monitor and output leaves the 10
  program outputs bit-identical to monitoring off over 100 blocks, and
  the monitoring bus carries the microphone after its fader (peak
  0.1200 for 0.4 at fader 0.3); monitor only leaves them bit-identical
  to the routing with the microphone removed (it fed 7 of them); Desktop
  Audio monitored on the device it records is muted on the monitoring
  bus by the guard, the bus then bit-identical to the microphone alone,
  and every program output unchanged.
- `crates/ui/src/views/production/mixer/tests.rs`, headless at 1440 x
  900: the menu from the keyboard (Tab order, open, move, choose,
  Escape, Tab, undo) and the pointer (choose, press outside, press the
  button again), the plan's send, the disabled entries, and a refusal
  shown with what the routing holds.
- Not verified: anything audible, on any device.

## Alternatives considered

- **Rewrite the graph** (draw a connection into the Monitor bus and mute
  the input's others): turning monitoring off could not restore what
  the user had muted on purpose, and the routes would change under the
  user's eyes in the editor.
- **Mute the source** for monitor only (`SourcePlan::muted`): it would
  silence the monitor too.
- **Mute instead of leave out** the routes of an input monitored only:
  the feedback guard would read them as paths into the Monitor bus and
  could silence other sources mixed with it (above).
- **A check in `validate`**: a saved routing that broke it would be set
  aside as corrupt.
