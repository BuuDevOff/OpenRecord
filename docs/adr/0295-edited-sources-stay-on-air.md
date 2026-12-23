# ADR-0295: Sources stay on air while they are edited, and what plays goes on

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.2 (sources), 5.7a (studio mode); ADR-0061
  section 14 (the program canvas), ADR-0078 (studio mode), ADR-0129
  (identifiers are per collection), ADR-0165 (slideshows), ADR-0193 (video
  files), ADR-0196 (display regions), ADR-0255 (chat widgets), ADR-0271
  (cameras and capture cards), ADR-0273 (the Program's own copy of the
  scenes), ADR-0274 (media playlists), ADR-0305 (alert widgets).
- **Code:** `crates/domain/src/source/edited.rs`
  (`MediaPlaylist::place_in`, `Slideshow::carried_to`),
  `crates/application/src/services/scene_sources/inputs/edits.rs`
  (`HOLD_LIMIT`), `inputs/ending.rs`, `inputs/playlist/edit.rs`,
  `inputs/slideshow/edit.rs`, `inputs/video_file.rs`, `inputs.rs`
  (`Inputs::reconcile`), `crates/application/src/services/studio.rs` and
  `studio/track.rs`; tests in `program_canvas/edit_tests.rs`,
  `program_canvas/mix_tests.rs`, `inputs/edits_tests.rs`, the tests of each
  kind of input and
  `apps/desktop/src/recording/windows/scene_edits_tests.rs`.
- **Supersedes / superseded by:** none. Changes what ADR-0165 and ADR-0274
  did on an edit: a slideshow or a list on air no longer starts again.

## Context

The scene inputs rebuilt a source at every change of its settings: the old
input was closed, its picture dropped, and the new one opened on a helper
thread. Until that thread answered, the source was missing from the
preview, the recording, the stream and the virtual camera. Texts and images
kept their last picture since `aa2f6792`; the other kinds did not, and they
take longer: a display session, a camera, the first picture of a video.

What plays also lost its place. Switching off the loop of a video, adding a
file to a playlist or giving a slideshow's images more time started them
again from the beginning, in front of the audience.

Two more cases came from identifiers, which are per collection. A track
that was drawing a fade when the collection was switched went on with it
when the new active scene had the number of the scene coming in, and mixed
in the new collection's scene that had the number of the outgoing one. And
a video that does not restart went on from the place of the video that had
its number in the former collection.

## Decision

**An edit is followed in place when it can be.**

| Source | What goes on | What starts again |
| --- | --- | --- |
| Video file | the loop, restart and pause switches; a video that had ended starts again when it is made to loop | another file |
| Media playlist | any change of the list, the order or the loop, at the same moment of the file playing | a cue; the next file still listed when the one playing is removed |
| Slideshow | any change of the times, the transition, the order or the list, with the image shown and the time it was shown | a list with none of the former images |
| Chat and alert widgets | the messages and the alert shown | nothing |
| Display, window, camera | a new label of the same target | everything else |

Where an edited list goes on is a pure function of the domain. The helper
of a playlist reads the list it was started with, so an edited list gets a
second helper; the former one keeps the picture moving until the new one
has caught up with the clock, or for one second at most once the new one
has a picture.

A playlist that does not restart when shown is followed the same way when
its list was edited while its scene was hidden. A playlist whose last file
is taken off shows nothing at once: no picture will come.

**Any other edit keeps the last picture** until the new input has one, or
says why it will not. The former input is closed before the new one opens,
never beside it: a camera, and a display on Desktop Duplication, refuse a
second session.

**A picture of something else is not kept for long.** When the target of a
capture or the region of a display changed, the last picture shows what the
source no longer names. It goes after `HOLD_LIMIT` (three seconds) even if
the new capture sent nothing, and another edit does not extend it for the
same target. A picture of the same target, a cursor switch for instance,
stays as long as it takes: a still display sends nothing new either. It
goes all the same once the capture says that nothing is left to show, and
the three seconds are over.

**A camera's problem is believed after the same three seconds** when only
its format changed: the former session may still be closing in another
view, and the device says it is busy meanwhile.

**Nothing crosses a collection switch.** No picture is held, no video,
playlist or slideshow goes on, and the places kept for sources off the air
are forgotten. A capture with the very same settings runs on, since it
shows the same thing, though without a picture held for an edit. The
studio raises its revision at every switch, even
when no scene number changed, and forgets the Program changes made before;
a track ends its transition when the collection it reads is another one.
The active scene and its collection are read under one lock.

**A removed scene gives way in the same frame.** A canvas that finds the
Program's scene gone repairs the studio itself, rather than composing
nothing until the user interface does.

## Options considered

- **Open the new input beside the old one, and switch when it has a
  picture.** No still picture at all, but two sessions of one device, which
  cameras and Desktop Duplication refuse. Kept for the files of a playlist
  only.
- **Tell the running helper of a playlist its new list.** No second helper,
  but the pictures it read ahead name positions of the former list.
- **Hold every picture until the new one comes.** A minimised window sends
  none: the former window would stay on air for good.

## Consequences

- An edited capture stands still while its new session opens.
- For a moment, an edited playlist has two files open.
- Switching off the loop within the last three pictures of a pass lets one
  more pass play: they are read ahead.
- An audio file source is heard through the routing, not through these
  inputs. The routing keeps one input by source number across a collection
  switch, with its fader and connections: it takes the name of the new
  collection's source, unless the user named it, and one the user removed
  is added again for another collection's source.
- No real display, window or camera was edited on air: the fakes stand in
  for them.
