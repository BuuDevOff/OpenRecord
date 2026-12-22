# ADR-0225: The Instant Delay settings page, its saved settings and the user presets

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.10b, 17.10c and 17.10e; ADR-0089 (the
  Instant Delay engine, proposed); `docs/architecture/instant-delay.md`
  § 1 (the limit and the two units), § 6.3 (a confirmation before a
  large drop) and § 12 (the user interface); ADR-0118 (localization);
  ADR-0208 (Settings search and the missing-service line).
- **Code:** `crates/application/src/ports/preferences/delay.rs`,
  `crates/storage/src/preferences.rs` (format 18),
  `crates/ui/src/views/settings/delay.rs` and
  `crates/ui/src/views/settings/delay/`.

## Context

The domain value of the delay exists (17.1b): whole seconds from 0 to
1200, read and written in seconds or in `MM:SS`, with messages for every
refusal. No Instant Delay controller exists yet (17.5), so nothing can
apply a delay to a stream. The specification still asks for the
settings, their entry and the user's presets, and for a confirmation
before a large drop in protection, and the quick control of 17.10a and
the shortcuts of 17.10d will need the same saved values. The
specification does not say what a "large" drop is.

## Decision

**Saved settings.** `DelayPreferences` holds the target delay (a
`StreamDelay`), the unit delays are shown in (`DelayUnit`), whether a
large drop asks first (on by default) and the user's presets, each a
name and a `StreamDelay`. A preset name is trimmed, 1 to 32 characters,
one line (no control character), and unique ignoring case; at most 16
presets are kept. `add_preset`, `rename_preset` and `remove_preset`
check those rules and change nothing when they refuse. The preferences
store gains `delay_preferences` and `save_delay_preferences` as default
methods: a store that does not keep them reads the defaults and refuses
to save. `preferences.json` format 18 keeps them as `instant_delay`,
`null` until changed; a delay above 1200, negative or with a fraction,
an unknown unit or presets that break the rules make the file corrupt,
as other invalid values do. Version 17 files read the defaults.

**A large drop.** `is_large_drop(from, to)` is true when the delay is
lowered by at least 10 s and either halved (or more) or lowered by
5 minutes or more. 120 to 60 s asks, 120 to 61 s does not, 1200 to
900 s asks, 9 to 0 s does not. The numbers are named constants
(`LARGE_DROP_MIN_SECONDS`, `LARGE_DROP_SECONDS`) and are the owner's to
confirm.

**The page.** Settings gains a page after Recovery, Instant Delay
(`settings/delay`), with three sections:

- *Delay*: the unit choice, saved when chosen; a seconds field and an
  `MM:SS` field kept in sync; a slider from 0 to 1200 by the second
  (arrows one second, Page keys one minute, Home and End to off and to
  the maximum); one-second steps; Revert and Save. The delay is a draft
  until Save, so typing and dragging write nothing. A field that does
  not read as a delay keeps its text and says why with the domain's
  message, written as a sentence in the catalog; the other field and
  the slider show the last delay the fields agreed on.
- *Your presets*: each preset with Use (puts its delay in the draft),
  Rename (an inline field, Enter saves, Escape cancels) and Delete; a
  name field and Add preset keep the draft under that name. Changes are
  saved at once.
- *Lowering the delay*: the switch that asks before a large drop, saved
  at once.

Saving a large drop while the switch is on opens an inline question
under the delay, not a window: Keep first and focused, then Lower, and
Escape keeps the saved delay. A step or Save that becomes dimmed moves
the focus to the slider or the seconds field, so the keyboard never
lands on a control that is gone.

**Saying what is not there.** One line under the title says the
settings are kept and that this build does not delay the stream yet.
The page draws it itself, as Accounts and Destinations do, rather than
through the missing-service line of ADR-0208: no service is missing
from the composition root, the controller does not exist.

## Consequences

- The controller (17.5), the quick control (17.10a) and the shortcuts
  (17.10d) read one saved target, unit and preset list.
- Every way into the saved settings goes through `StreamDelay`, so the
  1200 s limit holds in the file as in the page.
- 17.10b also lists per-destination delays, storage mode and folder,
  budgets, filler, emergency media, return policy, audio options,
  profile and failure behaviour; 17.10c lists binding a preset to a
  shortcut. None of them is built here: they need the controller, the
  ring file adapter and the shortcut actions of 17.10d.

## Alternatives considered

- **A section of the Recovery page.** The specification puts the page
  beside the replay buffer's settings; a page of its own keeps Recovery
  about recordings and leaves room for the settings still to come.
- **Saving as the delay is typed or dragged.** Every save syncs the
  disk; a drag would write dozens of files, and a confirmation could
  not gate a value that is already saved.
- **A dialog window for the confirmation.** The other Settings
  confirmations are inline (removing a destination); a window would also
  take the user out of the page.
