# ADR-0427: Listening in one press, devices on the strips, and a patchbay that shows the way of a sound

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0074 (mixer), ADR-0113 (devices panel), ADR-0135 and
  ADR-0151 (patchbay), ADR-0109 (meters), ADR-0323 (device outputs)
- **Code:** `crates/application/src/services/audio_routing/listening.rs`,
  `crates/domain/src/audio_routing/node_editor/path.rs`,
  `crates/ui/src/views/production/mixer` (`listen_bar.rs`, `devices.rs`,
  `pick.rs`, `patchbay/lit.rs`, `patchbay/linking.rs`, `patchbay/tools.rs`),
  `crates/ui/src/views/settings` (`audio_devices.rs`, `audio_choices.rs`)

## Context

People who heard themselves did not know how to stop it. The strip had a
button that went through three states named **Mon**, **Only** and **Mon+**,
and nothing said who was heard, or on which device. Changing a device meant
leaving the mixer for Settings, where the same input was listed on two cards.
The patchbay was a black canvas with boxes too small to read, and only
dragging or a list of keys worked in it.

## Decision

**Listening is on or off.** Each source has one headphones key: a press lets
you hear it, the same press stops it. The routing keeps its three modes; "only
me" and "me and the stream" are behind the key's menu (right click, or Down).
Turning the key off never sends a sound to the stream that was not in it: a
source heard by the user only is muted for the listening instead of falling
back to the output.

**One line says who is heard and where**, in the mixer's header, in plain
words, with **Stop listening** beside it. It is there while the strips are
folded and on the patchbay too. In a narrow mixer the names are
cut before the device is. Stopping is one undo step. Device outputs, such
as a virtual cable, are not part of it and keep
playing.

**A device is chosen where it is used.** The strip names its device and opens
the list of the others, mute and remove. One that is unplugged is said on the
strip, in the error colour, and the same press offers another. The list of
devices is only read when something needs it: every two seconds the mixer asks
the engine if all its sources run, which reads no list.

**Settings > Audio says a thing once.** The Devices card is gone. A source's
row holds its buffer, and a line only when something is wrong or it is listened
to; what is about the listening device is under **Listening**. The stream mix and what each
channel sends instead share a card.

**The patchbay lights the way of a sound.** The box or link under the pointer,
or the selection, keeps its colours with everything that feeds it and
everything it reaches; the rest steps back, and a line says it in words:
"Microphone → Master → Track 1". A muted link ends the way. This is the one
strong effect; the rest is quiet: the application's own surface, radii, type and
icons, no grid except while a box is moved, no minimap while everything is in
view.

**A link is two clicks, or keys.** A click on the output of a box, then on the
box it goes to, joins them; the same two part them. Boxes that cannot take the
sound step back at once and say why. With the keyboard, Enter starts a link from
the selected box, the arrows choose, Enter confirms and Escape gives up.
Dragging and every earlier key still work, with one change: the arrows walk from
box to box when one is selected, and Shift with them pans.

## Alternatives

- **Keep three states with better names.** Someone who hears themself would
  still have to find which of three stops it.
- **A single global headphones switch only.** Quick to stop, but it does not
  tell which source is heard and cannot pick one.
- **Replace the graph with two lists**, sources and destinations. Easier for a
  small routing, but the matrix already is that, and groups, effects in the way
  and free placement would be lost.
- **Animated links.** They would repaint all the time. The links change only
  when a level does, as before.

## Consequences

- The boxes are 48 units high instead of 64 and automatic layout packs them
  closer, sources on the left and tracks on the right, with no link behind a box
  it does not join. Saved positions are kept; **Tidy up** gives the new spacing.
- A graph whose view was never moved opens whole.
- The way is worked out when the pointer reaches another box, not per frame;
  nothing is drawn while nothing changes.
- `AudioDeviceSettings` has a new method, `all_streaming`, with a default that
  answers no, so that an adapter without it falls back to reading the list.
- It was seen in pictures of the Linux build on a virtual screen, with
  simulated devices. Hearing and stopping a real microphone, and unplugging a
  real headset, are to be checked by hand.
