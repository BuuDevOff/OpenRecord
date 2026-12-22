# ADR-0153: Simple and Advanced modes over one audio routing

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1z (Simple and Advanced modes);
  `docs/specs/advanced-audio-routing-engine.md` section 6; ADR-0021 (the
  routing document, its commands and its undo history), ADR-0135 and
  ADR-0151 (the patchbay), ADR-0074 (the mixer strips).
- **Code:** `crates/ui/src/views/routing_modes/` (the switch and the
  Simple list), `crates/ui/src/views/settings/audio_settings.rs` (the
  Routing panel of the Audio page),
  `AudioRoutingMode` and `PreferencesStore::audio_routing_mode` in
  `crates/application/src/ports/preferences.rs`,
  `crates/storage/src/preferences.rs` (format version 10).

## Context

The owner's specification asks for a Simple mode and an Advanced mode
that "operate on the same underlying routing model". Only the start of
its section 6 was received: Simple mode assigns sources to recording and
streaming tracks "using checkboxes, dropdowns"; the rest is pending. The
routing matrix (TASK.md 6.1a) already sits on the Audio page of Settings
and the patchbay (ADR-0151) in the mixer dock; both send every change to
`AudioRoutingService`, which validates it, applies it and keeps its
inverse for undo.

What had to be decided is what Simple mode shows and edits, so that
nothing it does cannot be shown by Advanced mode and switching never
loses anything; where the choice of mode is kept; and which mode a user
who never chose sees.

## Decision

1. **One document, two views.** Simple mode (`SimpleRoutingView`) and
   Advanced mode (the routing matrix) both talk to the one
   `AudioRoutingService`. Neither keeps a model of its own beyond what
   it shows: each reads the draft and sends commands. Switching modes
   only chooses which view is drawn; it sends nothing to the routing,
   and the view brought forward reads the routing again. A view once
   made stays alive while hidden, so an edit still on its way when the
   user switches is still sent, in order.
2. **What Simple mode lists.** The inputs whose kind is a recording
   endpoint (Microphones), a playback endpoint (Desktop audio) or an
   application (Applications), in that order and in the routing's order
   within a group. Other kinds (scene sources, media files, plugins) are
   counted and left to Advanced mode.
3. **What Simple mode edits.**
   - *Volume and mute* are the input's own strip, the mixer's fader and
     mute. The solo and the pan are read from the draft at the time of
     the edit and sent back unchanged. The slider is linear in decibels
     from -60 dB at 1 % to exactly 0 dB at 100 %, 0 % being silence; a
     fader above 0 dB, which the mixer allows, shows at 100 % and is only
     changed when the user moves the slider. A run of volume changes to
     one source is one undo step.
   - *Tracks* are plain checkboxes, one per track. A checkbox is the
     direct connection from the input to the track, the same command a
     matrix crosspoint sends (`RoutingDocument::matrix_cell_command`).
     A source that reaches a track through a bus only (Desktop Audio
     reaches Track 1 through Master by default) shows that box ticked and
     greyed, with the bus named, and the box does not flip: unticking it
     would mean cutting the source from the bus, and so from every other
     track the bus feeds.
   Nothing is written that the user did not change: no rounding, no
   normalisation, no layout.
4. **The mode is a preference.** `PreferencesStore` gains
   `audio_routing_mode` and `save_audio_routing_mode`, with defaults
   that read "none chosen" and refuse a save, so every existing store
   keeps compiling. The JSON store keeps it as `audio_routing_mode`
   (`"simple"`, `"advanced"` or `null`) and moves to format version 10,
   because a field unknown to an older build would be lost when it
   rewrites the file. A version 9 file loads with no mode chosen; an
   unknown value makes the file corrupt, as an unknown theme does. The
   view reads the mode when it is made and saves a new choice on the
   background executor; a store that cannot keep it still switches, for
   the session, and says so.
5. **Advanced until the user chooses.** With no saved choice the Audio
   page shows Advanced mode, the matrix, as it did before the modes
   existed. The owner may prefer Simple for new users: it is one line
   (`#[default]` on `AudioRoutingMode`) and the existing tests that
   expect the matrix on the Audio page would then select Advanced first.
6. **Where the modes are.** The switch heads the Routing panel of the
   Audio page. Advanced mode there shows the routing matrix; the patchbay
   stays in the mixer dock of the Production tab (ADR-0151), where it
   edits the same document. Hiding the dock's Patchbay tab in Simple mode
   is left to the dock, which can read the same preference.

## Options considered

### The mode inside the routing document (rejected)

The editor layout of `audio-routing.json` already holds view state. But
a mode saved there would make switching an edit of the document, with an
undo step and an engine plan, which is what the specification rules
out, and presets would carry a view choice with them.

### Simple mode with a model of its own (rejected)

A Simple model ("source X is on tracks 1 and 3") mapped onto the
document on save would have to guess what to do with buses, pre-fader
sends, muted or attenuated connections and effects, and would lose them
on a round trip. Showing the document as it is, and greying what Simple
mode cannot change, keeps every switch lossless.

### Unticking a bus-reached track by cutting the bus send (rejected)

It would silently change other tracks fed by the same bus.

## Consequences

- Both modes share one undo history: Ctrl+Z in the matrix undoes a
  change made in Simple mode.
- The preferences file moves to format version 10; an older build
  refuses it as newer, as for every format change.
- The headless tests open the modes over an in-memory routing and
  preferences: switching five times each way, and through the switch's
  keys, leaves the draft and the applied routing equal to a document
  with what Simple mode cannot show (buses, a muted pre-fader send at
  half gain, a fader above 0 dB and one off the slider's steps, pan,
  solo, trim, a media file input and node positions) and adds no undo
  step; a box ticked in Simple mode is the matrix's crosspoint and the
  matrix's Ctrl+Z undoes it; a crosspoint turned on in the matrix shows
  ticked in Simple mode; volume and mute land in the input's strip with
  its solo, pan and trim kept; the mode survives a new view over the
  same store; a store that cannot keep it still switches.
- Not done: dropdowns, streaming tracks and whatever else the pending
  part of section 6 asks for; the patchbay is not shown on the Audio
  page and its dock tab does not follow the mode; Simple mode's strings
  are English only and do not use the localization catalog (ADR-0118).
  Nothing was looked at on screen.
- Since then, the mixer dock's Patchbay tab follows the mode: it is
  offered in Advanced mode only, through the session's mode the switch
  sets as it moves (ADR-0169).

## Compliance and license notes

No dependency is added.

## References

- ADR-0021, ADR-0074, ADR-0118, ADR-0135, ADR-0151.
- `docs/specs/advanced-audio-routing-engine.md`, section 6.
