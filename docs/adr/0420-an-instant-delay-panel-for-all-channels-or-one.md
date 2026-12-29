# ADR-0420: An Instant Delay panel, for all channels or one at a time

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.12, 17.8, 17.10; ADR-0243 (sources kept live),
  ADR-0282 (a delay per destination), ADR-0300 (the delay changed while the
  stream runs), ADR-0302 (emergency protection), ADR-0314 (which channels
  Competitive Protection covers).
- **Code:** none yet. It will be in
  `crates/application/src/ports/instant_delay.rs`,
  `crates/application/src/services/live/delay` and
  `crates/ui/src/views/production/delay_control.rs`.
- **Supersedes / superseded by:** once built, amends ADR-0282 and ADR-0300: the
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
  separate delays in force.
- **The delay is saved** for the next Go Live, as the delay for all is today.
- **The slider and the field send once**, on release or on Enter, not at each
  step: a longer delay may need a larger file.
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
  still build.
- Settings and the panel edit the same plan. Each must read it again before it
  saves, and tell the other.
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
2. While channels have separate delays, the shortcuts and the user's presets are
   refused, as today. Should they act on every channel, or on the one chosen in
   the panel?

## Verification

Nothing is built yet. The tests to write are named in `TASK.md` 17.12.
