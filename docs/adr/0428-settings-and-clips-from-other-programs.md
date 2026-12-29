# ADR-0428: Settings and clips from other programs

- **Status:** Proposed
- **Date:** 2026-12-29
- **Tasks:** 5.10c, 18.7
- **Amends:** ADR-0354 (the library lists some videos of other programs)

## Context

Scenes of OBS Studio are read since ADR-0425, but only by someone who knows
where the file is. The owner asked for the rest: the settings of OBS Studio,
its scene collections and those of Streamlabs without looking for them, and
the clips of Medal.

A profile of OBS Studio keeps its settings in `basic.ini` and the key of the
stream in another file of the same folder.

## Decision

**One section, *From another program*, on the Advanced page of Settings,**
under the settings backup. It lists the scene collections and the profiles
found, and has a row for Medal. A collection is added by the same code as
*Import collection*.

**Only `basic.ini` is opened in a profile.** The folder of a profile is never
listed, and no other file of it is named in the code. A test puts a key beside
the settings and checks that it is not read.

**A setting is brought only when it has a true equal here and its meaning is
published.** Those are the container and the video bitrate of the *Simple*
output mode, the container of the *Advanced* one, the output size, common frame
rates, the replay length and the stream delay. Meanings come from the public
pages of OBS Studio (its knowledge base on recording formats, its announcement
of Hybrid MP4, its forum), never from its code, which is under the GPL. The
output size, not the base one, becomes the size of the PC canvas: it is what was
recorded and streamed.

**A dry run comes first.** Each change is a line, now and after. Nothing is
saved before the user confirms. What the profile holds and is not brought is
named in one line. A profile that says nothing of a setting changes nothing: the
defaults of OBS Studio are not assumed.

**Clips are copied, never moved.** They go to `Replay`, in the folder of their
game when they had one. The original is only read. A copy is written under
another name and takes its own once complete; a taken name gets a number. A clip
of the same name and size is not copied twice. The free space the user keeps for
recordings is checked before each file. Links are not followed.

**The library says where a clip comes from.** It listed only what Open Record
made. A video of another program inside `Replay` is now listed with the clips,
marked *From another program*. `LibraryEntry` gains `brought`; `made_here` stays
false.

## Limits

- Left out: the recording quality and the audio bitrate, which are set another
  way here; splitting, whose units are not published; whole or fractional frame
  rates typed by hand; reconnection, which has no setting here; the bitrate of
  the *Advanced* mode, kept in another file; the encoder and the tracks.
- The exact spellings of the containers in `basic.ini` are not published. One
  that does not match is said to be left out.
- Medal is not installed on the computer this was written on. It was tried on
  folders made by hand, never on a real one. Its help page only says that the
  folder is one such as `C:\Medal` and can be changed; one folder per game is an
  assumption, and clips in no folder are copied too.
- Any video placed by hand in `Replay` is listed the same way.
- A part cut from such a clip is made by Open Record, and is listed with the
  recordings.
- A power cut can leave a `.copying` file, which the next import replaces.
- The space limit of the clips does not count these copies.

## Consequences

New ports `OtherProgramProfiles`, `OtherProgramClips` and `ClipImporter`, with
adapters in `openrecord-storage`. A copy is one of the jobs the exit cancels.
