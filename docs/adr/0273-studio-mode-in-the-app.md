# ADR-0273: Studio mode in the app: Preview edits kept off the Program, the state kept between runs, and what follows the Program

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7a (studio mode on both canvases), 8.1f (the
  `{scene}` token); ADR-0078 (studio mode), ADR-0129 (scene identifiers
  are per collection), ADR-0141 (stingers), ADR-0179 (a small settings
  file), ADR-0180 (the virtual camera's canvas), ADR-0194 (the shared
  studio and its Program view), ADR-0195 (fades and wipes in the program
  preview), ADR-0276 (a pipeline per running canvas).
- **Code:** `crates/application/src/services/studio/frozen.rs`
  (`StudioService::program_scenes`),
  `crates/application/src/services/studio/saved.rs` (`SavedStudio`,
  `StudioStateStore`, `StudioService::saved`, `StudioService::restore`,
  `StudioSaver`), `crates/storage/src/studio_state.rs`
  (`JsonStudioStateStore`, `studio.json`),
  `crates/application/src/services/program_canvas/program.rs`
  (`FollowedProgram::scenes`, `FollowedProgram::on`),
  `crates/application/src/services/program_canvas.rs` and
  `program_preview.rs` (the Program composed from its copy),
  `crates/domain/src/studio.rs` (`StudioCanvas::of_mode`),
  `apps/desktop/src/studio_wiring.rs` (`scene_on_air`,
  `with_kept_studio`),
  `apps/desktop/src/recording/windows/studio_canvas.rs`,
  `apps/desktop/src/recording/windows/camera.rs`; tests in `studio/frozen_tests.rs`,
  `studio/saved_tests.rs`, `studio_state/tests.rs`,
  `program_canvas/program_tests.rs`,
  `program_preview/tests/program.rs`,
  `apps/desktop/src/studio_wiring_tests.rs` and
  `apps/desktop/src/recording/windows/studio_canvas_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0194 shared one `StudioService` between the studio row, its Program
view and the program Record and Go Live compose. Four gaps were left in
5.7a:

1. The stage draws and edits the active scene, which in studio mode is
   the Preview. A Transition leaves the Preview on the scene it sent (as
   in OBS), and a Program can nest the Preview's scene, so an edit made
   in the Preview reached the Program, the recording and the stream at
   once. The owner's rule is that edits made in the Preview never touch
   the Program until the transition.
2. Studio mode, the scenes of each canvas and the transitions were lost
   at every restart.
3. A recording's `{scene}` named the active scene, which in studio mode
   is the Preview, not what the file records.
4. Only the PC canvas's Program was followed: a program composing a
   9:16 canvas, and the virtual camera, did not follow the Mobile
   Program.

## Decision

### Each Program is composed from its own copy of the collection

In studio mode `StudioService` keeps, per canvas, the scene collection
as it was when that canvas's Program was last taken:

- entering studio mode takes both copies;
- a Transition or a Swap takes the copy of each canvas it acts on, even
  when no scene changes (the Preview already shows the Program's scene):
  that is how the edits go on air;
- a repair that changes a Program (a removed scene) takes that canvas's
  copy, and a collection switch takes both;
- leaving studio mode drops them, and the Program is composed from the
  live collection again: the edits go on air then.

`StudioService::program_scenes(canvas)` hands the copy out (`None`
outside studio mode); taking or dropping one raises the studio's
revision, so pollers redraw. The copies are the scene service's own
shared snapshots (`Arc<SceneCollection>`): taking one costs a reference
count. The program canvas (`ProgramCanvas::lay_out`, through
`FollowedProgram::scenes`) and the Program view (`ProgramPreviewService`
with a program) lay the Program out from that copy; the Program view
also keys its "already drawn" check on the studio's revision, since a
Transition of the scene already on air changes no scene. The outgoing
scene of a fade or a wipe is laid out from the copy as it is after the
change.

Sources are frozen with their scenes: a source's settings edited in the
Preview (a text, a colour) reach the Program at the next Transition too.
Captures are opened per source identifier, so the copy opens no capture
of its own.

### Studio mode is kept in a file of its own

`SavedStudio` holds whether studio mode is on, each canvas's Program,
Preview and transition, and the key of the collection the scene
identifiers belong to. `JsonStudioStateStore` keeps it in `studio.json`
in the per-user config directory (format `openrecord.studio`, version 1;
atomic writes; a missing file is no state; a corrupt, oversized or newer
file is not read and left as it was). It is a file of its own, not a
field of the preferences, so it needs no schema migration of the
preferences file and holds only identifiers, never a scene's name.

At startup `StudioService::restore` puts back the transitions, then,
when studio mode was on, each Program (while still off), studio mode and
each Preview; the scenes only when the open collection's key is the
saved one (identifiers are per collection, ADR-0129), skipping any scene
removed since. It runs before anything follows the studio, so the
Programs put back are not drawn as transitions. `StudioSaver` writes the
studio after every change on a thread of its own and skips a state it
already wrote; the desktop's `KeptStudio` guard writes it once more at
exit. A session whose scenes live in memory (no library, the demo) does
not read or write the file: its identifiers would name nothing next
time. Startup only reads that small file.

### What follows the Program

- `{scene}` names the PC canvas's Program (`StudioService` as
  `SceneOnAir`), which the app now hands the Record control.
- `FollowedProgram::on(canvas)` follows the other canvas of the same
  studio, sharing the stingers (each canvas keeps its own), and
  `StudioCanvas::of_mode` says which Program a canvas of a given mode
  composes: a mobile canvas the Mobile Program, every other mode the PC
  Program (studio mode drives two canvases).
- The NVENC program, which composes the first enabled canvas of
  Settings > Video, reads that canvas's mode at each start and composes
  the Program of its studio canvas
  (`apps/desktop/src/recording/windows/studio_canvas.rs`): with only the
  Mobile canvas enabled, Record and Go Live get the Mobile Program.
- The virtual camera's canvas composes the studio's Program too
  (`recording::fed_camera` given the followed Program): the Mobile
  Program when the watching application asks for a portrait picture,
  the PC Program otherwise. The studio's stingers reach the follower of
  each canvas.

## Consequences

- An edit made in the Preview reaches the recording, the stream and the
  Program view with the next Transition, or when studio mode is left.
- Studio mode survives a restart on the same collection; on another
  collection only the switch and the transitions do.
- A stinger transition put back without its folder plays as a cut until
  a stinger is read (the folder is not saved here: TASK.md 5.7b's
  stinger setting).
- `studio.json` goes with the scene collections in the settings archive
  of Settings > Advanced (ADR-0159). An import or a reset that replaces
  the collections moves the one saved here aside as a copy, as it does
  theirs: collection keys and scene identifiers start again from 1, so
  the saved Program would name another scene of the new collections.

## Not done here

- Done since: each canvas pipeline of ADR-0276 beyond the first follows
  the Program of its own canvas's mode (`followed_beside` in
  `apps/desktop/src/recording/windows/canvases.rs`).
- No Mobile Program view beside the Preview, and no per-canvas preview
  switch (ADR-0166) in the app.
