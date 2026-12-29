# ADR-0420: An Instant Delay panel, for all channels or one at a time

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.12, 17.8, 17.10; ADR-0243 (sources kept live),
  ADR-0282 (a delay per destination), ADR-0300 (the delay changed while the
  stream runs), ADR-0302 (emergency protection), ADR-0314 (which channels
  Competitive Protection covers).
- **Code:** the port and the service are built (17.12a):
  `crates/application/src/ports/instant_delay.rs` and, in
  `crates/application/src/services/live/delay`, `change/channel.rs`, `next.rs`,
  `plan.rs` and `readouts.rs`. The panel is built (17.12b):
  `crates/ui/src/views/production/delay_control.rs` and its folder.
- **Supersedes / superseded by:** once accepted, amends ADR-0282 and ADR-0300: the
  delay of one channel can change from Production, and while the stream runs.

## Context

The control in the transport bar sets one delay for every channel. A delay for
each channel exists, but only in Settings and for the next Go Live, and while it
is on the control refuses a delay and sends the user to Settings. The engine
already gives each delayed channel a controller, a mailbox and a cursor of its
own; what is missing is a command that names one channel.

The owner decided on 2026-12-29 that Instant Delay is set on the stream channels
only, never on a source.

## Decision

- **Only channels have a delay.** The panel offers all the channels, or one of
  them by its name and platform. The source lists, the source menus, the
  inspector and the transform editor never offer an Instant Delay, and the scene
  file holds none.
- **A panel in place of the menu**, opened by the same button. It has the choice
  of channels, Off, 15 s, 30 s, 1 min and 5 min, a slider and a field over 0 to
  20 minutes, and what each channel plays. It keeps what the menu has: the state
  in words, Return to live, Emergency protection, the user's presets, the marks,
  the way down and the ways to finish.
- **One command for one channel**, before and during the stream. While it runs,
  only that channel's controller is told; the others keep the delay they play,
  and nothing is reconnected. Settings changed for the next Go Live are not
  applied to them by the way.
- **Looking changes nothing.** Choosing a channel only shows it. The first delay
  set on one channel gives every channel the delay it is asked now as its own,
  in the same save, so that no channel loses its protection. A delay set on all
  the channels ends the separate delays: the common delay is saved first, then
  the mode, which are two saves, so that a failure between them leaves the
  separate delays in force. A channel that Competitive Protection raises only
  to keep it in step with the others keeps the delay it plays, since on its own
  it would drop to what it is asked.
- **What is for all is for all.** The shortcuts, those of the user's presets
  included, Return to live, Emergency protection and a delay chosen while the
  panel is on all the channels act on every channel, also while each has its own delay: they end the
  separate delays, as the owner's mockup of 2026-12-29 shows, and are no longer
  refused. The Competitive Protection minimum still applies. One case stays as
  ADR-0302 has it: a delay that ends Emergency protection puts each channel at
  that delay or at its own when that is longer, and the separate delays stay.
  Return to live ends both.
- **The delay is saved** for the next Go Live, as the delay for all is today.
- **In the panel, a delay is for what the panel is on.** Off, the four common
  delays, the slider, the field and the user's presets apply to all the channels
  or to the one chosen.
- **The slider and the field send once**, on release or on Enter, not at each
  step: a longer delay may need a larger file. A press on a common delay sends
  at once. The arrow keys, on the slider and on the common delays, only choose;
  the panel then says to press Enter. Escape, or leaving the control, puts back
  the delay in force.
- **The rest is folded.** The user's presets and, while a stream is delayed, the
  marks, the way down and the ways to finish are under More.
- **A large drop asks first**, compared for that channel alone and between the
  delays really played. The question names the channel.
- **Competitive Protection stays in Settings.** The panel says when a channel
  plays more than was asked because of the minimum, or less because the user
  allowed it.
- **Refused in words:** a stream that is starting or finishing, a channel that
  is not in the stream, a disk without room, a change to one channel during
  Emergency protection, and a relay, which has one delay for all its channels.

## Consequences

- `InstantDelayControl` gets methods with a default, so other implementations
  still build: `set_channel`, `channels` (every channel, on or off, in the
  stream or not, with the delay asked and the delay played) and `would_play`
  (what the question of a large drop names).
- The service reads the list of channels and the relay's settings, so it can
  answer before a stream too.
- Settings and the panel edit the same plan. Each reads it again before it
  saves, changes only what the user changed, and tells the other.
- With a minimum, Return to live does not always bring a channel to 0. The panel
  shows the delay really played.

## Alternatives considered

- **A delay on each source.** The owner refused it. The stream carries one
  encoded picture, so a source cannot be delayed apart from it.
- **Keeping separate delays in Settings only.** They could not change while
  live.

## Open questions for the owner

1. ADR-0243 lets the user keep chosen audio inputs live, in Settings, behind a
   warning. It sets no delay, but it is a choice made per source. This ADR
   leaves it as it is and out of the panel. Should it stay?
2. The user's own presets, under More, apply to what the panel is on when they
   are clicked: all the channels, or the one chosen, as the five common delays
   do in the mockup. By their shortcut they act on every channel. The answer
   below was given before the panel existed. Is a click for one channel right?

Answered: the shortcuts and the presets act on every channel (see the
decision).

## Verification

- `crates/streaming/tests/instant_delay_one_channel.rs`, over RTMP to two
  loopback servers with a simulated clock: one channel taken over while it
  streams live, raised, lowered and turned off, on one connection each, no frame
  before its capture time plus its channel's delay, and no frame missing on the
  other channel; separate delays that start from the delay in force; a delay for
  all and a return to live that end them; the minimum; the question of a large
  drop.
- `live/delay/tests/channel.rs`, `live/delay/plan.rs`, `live/delay_tests.rs` and
  `live/canvases/tests.rs`: every refusal in words, the relay, a failure between
  the two saves, settings saved for the next stream, and what the panel reads.
- `delay_control/panel_tests.rs`, in a headless window: one drag that sends once,
  released on the slider or away from it; the field, the arrows, Enter, Escape
  and leaving a control; one channel, then all again; the question and a
  refusal inside the panel; no channel; a relay; what a channel of a running
  stream says; every Tab stop in view at 1000 × 540, in English and French.
- Not verified: a real platform, and anything on screen.
