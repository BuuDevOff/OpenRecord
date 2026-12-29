# ADR-0425: Scenes of OBS Studio and Streamlabs

- **Status:** Proposed
- **Date:** 2026-12-29
- **Tasks:** 5.10

## Context

Someone who comes from OBS Studio has scenes built over months. Open Record
refused their file and told them to build everything again. The owner asked for
the scenes and their sources to be imported, adapted to Open Record, and for
the same with Streamlabs.

OBS Studio is under the GPL: none of its code can be read into this project,
let alone copied. Its file is JSON, and what its fields mean is on its public
reference pages and in the files it writes.

## Decision

**The two commands that import scenes read these files too.** No button of its
own: *Import scenes* adds them to the open collection, *Import a collection*
makes a new one. The kind of file is told by its content, not by its name.

**What cannot be brought is said, by name.** A source with no equal is left out;
a window, a display or a camera that is not here comes empty, to be chosen. The
message after the import lists the names under each reason. One wrong value
never costs the rest of the file.

**Everything is put on our stage.** Positions are pixels of the canvas of OBS;
they are enlarged to 1920 × 1080, centred when the shape differs. A scene kept
on a second, vertical canvas becomes a scene with a Mobile canvas only.

**Devices are looked for by what does not change.** A display by the interface
name of its screen, a camera by its device path without the class at its end, a
window by its program and its class. A window need not be open.

**The sound of a scene is not imported.** Microphones and the computer's sound
are sources in OBS and channels of the mixer here.

**Nothing else of these programs is opened.** Only the two folders of
collections are listed. The file next to them that holds a stream key is never
read. Nothing of an import is logged.

## Streamlabs

No public page describes its file and no real one was at hand. The reader was
written for the shape believed to be right, checks that shape first and refuses
the whole file when it differs. It is untested until a user's file is read.

## Limits

- Fonts, the text of a file, transitions, scripts and plugins are not imported.
- Filters: chroma key, colour correction, image mask and crop. The strength of
  the colour correction was not compared side by side.
- The byte order of colours, the default size of a text and groups were not
  checked against a real file.
- On Linux and macOS, windows, displays and cameras come empty.

## Consequences

The scene file format does not change. `SceneCollectionFiles` gains
`read_import` and `found`.
