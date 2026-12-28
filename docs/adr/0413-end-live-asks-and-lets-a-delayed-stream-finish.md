# ADR-0413: End Live asks first and lets a delayed stream finish

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.6 and 17.5e; ADR-0072 (Go Live), ADR-0300 (the
  stops of a delayed stream).
- **Code:** `crates/ui/src/views/production/end_live.rs`,
  `crates/ui/src/views/production/live.rs`,
  `crates/ui/src/views/production/controls.rs`,
  `crates/application/src/ports/instant_delay.rs`.
- **Supersedes:** in ADR-0300, "The control's End stream stops at once" and the
  rejection of a question on End stream.

## Context

One press on End Live ended the stream, by mistake as well as on purpose. With
Instant Delay the viewers also lost what they had not seen yet, up to twenty
minutes, unless the user knew of the entry of the delay's menu that plays it
out first. The owner asked for a confirmation, for the stream to end once the
delay has played out, and for a second press to cut it, confirmed too.

## Decision

- A press on End Live opens a question above the button. Nothing ends until it
  is confirmed. Cancel has the focus, so a held Enter confirms nothing; Escape
  and a press elsewhere close it.
- Without a delay, confirming ends the stream at once.
- With a delay, confirming plays out what was captured before the press
  (`DelayedStop::Finish`), then the stream ends on its own. The button counts
  down, "Ends in 0:42".
- A press during the countdown asks whether to cut the stream now, and says how
  much the viewers would not see. Confirming ends it at once.
- What an emergency protection holds back is never played: the stream then ends
  at once, as without a delay.
- The question closes when it no longer applies, such as a stream that ended by
  itself.
- `InstantDelayControl::finishing` tells the time left of the whole stream, one
  channel that finishes alone left out.

The entries of the delay's menu stay as they are: each says what it does.

## Consequences

- Ending a stream takes two presses. In an emergency, the emergency protection
  of Instant Delay still hides everything with one shortcut.
- What is captured after the confirmation is not streamed.
- Closing the app while the stream plays out is unchanged.

## Alternatives considered

- **A double click that cuts without asking.** Too easy to do by accident; the
  owner asked for a confirmation there too.
- **Asking only with a delay.** The mistake is the same without one.

## Verification

`transport_tests.rs` (the question, Escape, a press elsewhere, Cancel, the
countdown, the cut, a stream that ends while asked), `keyboard_flow_tests.rs`
(the keyboard alone), `controls.rs`, and `live/delay_tests.rs` for the time
left. Not verified: a real platform with this button.
