# ADR-0236: The packet store's hook, the quick control and the delay shortcuts

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.2c (program pipeline hook), 17.10a (quick
  control), 17.10d (shortcuts); ADR-0089 § 3 and § 12 (proposed),
  ADR-0212 (packet store), ADR-0223 (ring file), ADR-0072 (program
  pipeline), ADR-0121 (replay buffer), ADR-0160 (changeable shortcuts),
  ADR-0225 (Instant Delay settings and presets), ADR-0065 (global
  hotkeys port). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 3.1, § 3.6, § 11 and § 12.
- **Code:** `crates/application/src/services/packet_store/hook.rs`
  (`StoreHook`, `StoreHold`, `StoreTap`), the store branch of
  `crates/application/src/services/program_output.rs`
  (`ProgramOutputs::set_store_hook`, `ProgramPipeline::attach_store`,
  `ProgramPipeline::store_tracks`), `PacketMediumSource` in
  `crates/application/src/ports/packet_store.rs`,
  `crates/application/src/ports/instant_delay.rs`,
  `crates/ui/src/views/production/delay_control.rs` and the delay
  actions of `crates/ui/src/views/production/actions.rs`; tests in
  `packet_store/hook/tests.rs`, `program_output/store_hook_tests.rs` and
  `delay_control/tests.rs`.

## Context

The packet store (ADR-0212) exists, and so do the lanes fed by its
cursors (ADR-0231), but nothing in the program pipeline writes to it:
the replay buffer keeps a store of its own and writes it from the
fan-out. The specification asks for a store fed by the fan-out only
while a delay or the replay buffer is active, with no thread, no memory
and no file while dormant (§ 3.6, § 11). It also asks for a quick
control beside Go Live that says the delay and the protection in words,
and for shortcuts: last delay on, off, increase, decrease, apply a
preset, emergency protection, return to live (§ 12). The Instant Delay
controller (17.5) is being built; the interface needs a port that does
not wait for it.

## Decision

**Holders wake the store.** `StoreHook` holds nothing until a
`StoreHold` is taken, by Instant Delay (`Holder::Delay`) or the replay
buffer (`Holder::Replay`). The first hold asks a `PacketMediumSource`
(new, additive item of the packet store port) for a medium, memory or
the ring file of ADR-0223, makes the hand-off of 17.2a and starts the
`openrecord-store-writer` thread. The last hold to go drops the
fan-out's end of the hand-off, lets the writer drain and end, joins it
and lets go of the store; the medium is freed (its file deleted) once
no cursor of the store is left. A failed wake leaves nothing behind.
Waking is done by the caller of `hold`, never on the fan-out's thread,
because a ring file is allocated on disk as it is made.

**One atomic load per packet while dormant.** `ProgramOutputs` taps the
running pipeline and every later one into the hook it is given, as it
feeds the replay buffer; the hook never starts or keeps a pipeline. The
fan-out's `StoreTap` reads the activation number; zero means dormant
and nothing else happens. A new activation, or a new pipeline, begins
an epoch with the pipeline's tracks and asks the encoder for a keyframe
at the next video packet.

**What is stored.** The video as track 0, then the stream's audio
tracks in the stream's order, as `CursorFeed` maps them (ADR-0231),
also when a mix is streamed and not recorded. A packet is stored at the
later of its own time (presentation, and for video decoding too) and
the pipeline's media clock when the fan-out hands it over. The capture
stamps frames on that clock before they are encoded, so the stored time
is never earlier than the capture, even after a recording's pause moved
the packet times back; it may be later by the encoder's latency, which
only lengthens the delay.

**The interface's port.** `InstantDelayControl` gives a `DelayReadout`
to poll (the three parts of the state, the target, the current delay,
the time left to build) and takes a `DelayCommand` with a `confirmed`
flag: a target delay (off included), Return to live, or Emergency
protection. A lowering that is a large drop and not confirmed is
refused with `NeedsConfirmation`, and nothing changes. Behind it, the
controller's one-slot mailbox takes commands without blocking.

**Emergency protection.** The specification names it without defining
it. This ADR reads it as a command that only raises protection: from
the command on, the output plays the filler (a Replay Loop of content
already broadcast, or the emergency slate) and nothing captured after
the command leaves, until the user sets a delay or returns to live. The
stream, its connections and the encoder go on. It is not the emergency
stop of § 13, which ends the stream.

**The quick control.** A button after Go Live, drawn only when the
composition root gives the interface an Instant Delay and the window is
at least 960 px wide (a 926 px window recording leaves 19 px in the
bar; narrower windows reach Instant Delay through the shortcuts). It
shows an icon and the state in words ("Delay off", "Ready, 90 s",
"Building, 45 s left", "Protected, 90 s", "Protected, 120 s → 90 s",
"Lowering to 60 s", "Degraded", "Degraded: no storage", "Not
protected", "Suspended: no fallback left"), in the unit the user chose.
The words give way to an ellipsis before the icon when the bar is
short; the whole sentence (the state, the current and the target
delay, and the protection) is the accessible name and the tooltip, on
hover and on keyboard focus. A delay that is only requested never
reads as protected and never shows the closed lock; a protection that
is broken (not protected, suspended, no storage) has its own glyph, so
it never differs from a degraded one by colour alone. A press opens a
menu above it, at most 400 px high and scrolling, with the current and
target delay, the built-in presets, the user's presets, Return to live
and Emergency protection; arrows, Home, End, Enter, Space, Escape and
Tab work in it, and Escape gives the keys back to the button.

**Shortcuts.** Seven actions of the Production tab, in its key context,
listed on the Hotkeys page and changeable there like the others
(ADR-0160): Ctrl+Shift+D turns the last delay used on, Ctrl+Shift+O
turns it off, Ctrl+Shift+I and Ctrl+Shift+J raise and lower it to the
next built-in preset (it was Ctrl+Shift+N, which opens the notifications;
the owner changed it on 2026-12-22, ADR-0314), Ctrl+Shift+A applies the next of the user's
presets (the built-in ones when there are none), Ctrl+Shift+E asks for
emergency protection and Ctrl+Shift+G returns to live (Cmd on macOS).
A lowering is never confirmed for the user: when the controller asks,
the menu opens on the question, Keep first.

## Consequences

- With no hook set, the pipeline is as before; with a hook set and no
  holder, the fan-out pays one atomic load per packet. Counting fakes
  show no medium, no thread and no pool before a hold and after the
  last release, across holders and repeated activations.
- The replay buffer still writes a store of its own: moving it onto the
  hook (a `Holder::Replay` hold and a cursor) is left to the replay
  buffer's own work (17.2d, ADR-0121).
- The composition root does not create a hook, a medium source or an
  Instant Delay yet; until it does, the bar shows no quick control and
  the delay shortcuts do nothing.
- The cost of a woken store on the fan-out (one payload copy into the
  hand-off's pool per packet) is not measured here; 17.11a measures it.
- Global shortcuts need the OS adapter of the global hotkeys port
  (ADR-0065), which does not exist; the shortcuts work while the
  Production tab has the focus.
- The Hotkeys page's rows stay in English, as the rest of that table.
- The menu does not scroll its highlighted entry into view as the
  arrows move it.

## Alternatives considered

- **A store always fed.** Simpler, but it pays a copy of every packet
  and the writer thread for users who never use a delay or a replay,
  against § 11.
- **Waking the store from the fan-out.** The fan-out would wait for a
  ring file to be allocated; the hook wakes on the caller's thread.
- **Emergency protection as the emergency stop.** It would end the
  stream, which is the opposite of protecting it while it goes on.
- **Arrow keys for increase and decrease.** The changeable shortcuts
  refuse arrows (the controls and text fields need them), so the
  defaults use letters too.
