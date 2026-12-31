# ADR-0471: One track by default, and where the sound ends in the patchbay

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0153 (Simple and Advanced routing), ADR-0169 (the
  patchbay tab), ADR-0191 (the tracks a recording keeps), ADR-0427 (links
  made by click and by keyboard), ADR-0294 (the services' sentences in
  the interface's language).
- **Code:** `crates/domain/src/audio_routing/defaults.rs`,
  `node_editor/sinks.rs`, `node_editor/scene.rs`;
  `crates/storage/src/audio_routing.rs`, `preferences.rs`;
  `crates/application/src/services/audio_routing.rs`,
  `ports/preferences.rs`;
  `crates/ui/src/views/production/mixer/patchbay/sinks.rs`, `linking.rs`,
  `lit.rs`, `paint.rs`, `menu.rs`;
  `crates/ui/src/views/settings/audio_tracks.rs`;
  `crates/ui/src/views/routing_modes/simple.rs`;
  `apps/desktop/src/sound.rs`,
  `apps/desktop/src/recording/sound_tests/one_track.rs`.
- **Supersedes / superseded by:** amends what ADR-0153 says of the
  starting routing (six tracks) and of the checkboxes of Simple mode, and
  what ADR-0191 says of the page that shows a Record switch per track. The
  rest of them stands. ADR-0169 is unchanged: the patchbay tab is offered
  in Advanced routing mode.

## Context

A profile started with six tracks, Desktop Audio on the first and the
five others empty, all six recorded. A recording of a person who never
opened the audio settings held six audio tracks, five of them silent. The
owner asked for one track by default, every source on it, and several
tracks only for who asks for them: with a switch, or by adding a track by
hand in the patchbay.

The patchbay drew sources, mixes, effects and tracks, and stopped at the
tracks. What a recording keeps and what each stream channel carries were
set on another page (Settings > Audio), so the graph did not show where a
sound ends. The owner asked for the recording and each channel as
destinations in the patchbay, with tracks wired to them.

## Decision

### One track

- A profile **without a stored routing** opens with one track, "Track 1",
  recorded, fed by the Master bus, with Desktop Audio into Master. Every
  source added later goes to Master, as before, and so to that track.
- A profile **with a stored routing** keeps it exactly: its tracks, their
  names, their order, what feeds them and which are recorded. Nothing is
  migrated and the routing format does not change (version 15). A stored
  file written by the version before this decision is kept as a fixture
  and read back equal.
- The rule is about the file, not about the age of the profile: a person
  who installed earlier and never changed the routing has no routing file
  (nothing is written until an edit), and gets one track too. That is what
  was asked for; it changes what such a person records, from six tracks
  with five silent ones to one.
- A routing file that cannot be read is set aside as before, and the
  session then starts with the one-track routing.
- `default_document()`, the six-track routing, stays in the domain: tests
  and presets use it. `single_track_document()` is the starting routing.
  They differ by their tracks only.

### The switch

- A stored preference, `multitrack`, off by default, with a switch
  **Several audio tracks** in Settings > Audio > Recorded tracks. The
  preferences file moves to format version 39; a version 38 file reads
  with the switch off.
- The controls of several tracks show when **the switch is on, or the
  routing has more than one track**. So whoever has several tracks keeps
  every control without touching the switch, and a line under the switch
  says so.
- What the rule governs: on the Audio page, the Record switch of each
  track and the choice of the default track. With one track and the
  switch off the page shows that track with its layout, codec and
  bitrate.
- Simple mode draws a checkbox per track only when the routing has more
  than one track. This follows the routing alone, not the switch: one box
  per source, ticked and greyed, says nothing.
- The switch changes nothing in the routing. It is not the routing mode
  of ADR-0153: Simple and Advanced choose how the routing is edited, the
  switch chooses whether the controls of several tracks are shown.
- A track is added in the patchbay (**Add**, **Track**), as before. It is
  not recorded until it is wired to the Recording box.

### Where the sound ends

- The patchbay draws, in a column at the right of the graph, a
  **Recording** box and one box per saved stream channel, named as the
  user named the channel. They are not nodes of the routing: they are
  drawn from its routes, and the routing format does not change. Their
  place is derived; they are not moved.
- A **wire** joins a track or a bus to one of these boxes. It is made as
  a link is: click the port then the box, drag from the port, or Enter
  and the arrows. Choosing a box already wired takes the wire away; the
  menu of the box lists its wires and takes one away too.
- **Recording takes tracks, several of them.** Each wired track is one
  audio track of the file, in the order of the tracks of the routing,
  with the codec and bitrate set on the Audio page (a new wire takes the
  usual ones for the track's layout). It keeps at least one track: the
  last wire stays and says why. A bus or a source is refused with the way
  to do it ("send this sound to a track first").
- **A channel carries one sound.** A wire from a track or a bus (not a
  monitoring bus, not a device output, two channels at most) makes the
  channel carry it. **A second wire replaces the first**; the line under
  the graph says so before the click ("Send Track 2 to Main in place of
  Track 1"). A channel nothing was wired to carries the stream mix, drawn
  as a dashed wire; that one cannot be taken away, another sound is wired
  in its place. Taking a wire away gives the stream mix back. A channel
  whose mix is made source by source in the settings shows no wire and
  says "its own mix".
- These are the same routes the Audio page edits (`routes.recording`,
  `routes.destination_mixes`). One undo step each.
- **No wire is made or taken away while a recording or a stream runs**,
  as on the Audio page: each keeps the tracks and the mix it started
  with. The statuses are read with the edit, off the UI thread. Undo and
  redo are not held back by this, here as on the Audio page; a recording
  that runs keeps the tracks it started with either way.
- The choice of tracks of the Recording page (ADR-0191) is unchanged and
  applies over the tracks wired to Recording. The one track of the
  starting routing has the identifier the first of the six had, so a
  choice that named it still does.
- The boxes are reached with the arrows like any box. The line under the
  graph, which is the graph's status for a screen reader, names them and
  says what a click or Enter would do and why something is refused, in
  English and in French.

## Consequences

- A new profile records one audio track that holds every source.
- A profile without a routing file changes from six recorded tracks to
  one at its next start.
- Other branches that add a preference must take a version after 39.
- The patchbay still needs Advanced routing mode. A person in Simple mode
  sees one track and no patchbay; turning the switch on does not open the
  patchbay for them.
- The Recording and channel boxes take room at the right of the graph;
  **Fit** shows them.

## What was checked

- Domain: the starting routing, the rules of the wires and the scene
  with the boxes, by unit tests.
- Storage: a stored six-track routing of the version before is read back
  equal, with what feeds each track; a version 38 preferences file reads
  with the switch off.
- Interface: wires made and taken away by pointer and by keyboard, the
  words of the status line, the menu, the refusal while a stream runs,
  the switch from the keyboard, in headless windows.
- A recording through the app's own launcher with synthetic tones on fake
  devices, read back: one audio track that holds both tones for a new
  profile; two audio tracks with one tone each once a second track is
  wired to Recording.
- Not checked: nothing was seen on screen by a person, and no screen
  reader read the boxes. No stream was sent to a platform with a channel
  wired from a track.
