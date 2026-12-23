# ADR-0291: Transition settings, a Mobile Program view and preview switches

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7, 5.7a and 5.7b; ADR-0078 (studio mode),
  ADR-0079 (transitions in the compositor), ADR-0118 (localization),
  ADR-0141 (stingers), ADR-0166 (preview switches), ADR-0194 (the shared
  studio and its Program view), ADR-0195 and ADR-0260 (fades and wipes in
  the previews and on the program canvas), ADR-0273 (studio mode in the
  app).
- **Code:** `crates/domain/src/studio/wipe.rs` (`WipeDirection`),
  `crates/domain/src/studio.rs` (`Transition::wipe_toward`),
  `crates/domain/src/studio/stinger.rs` (`StingerSettings::at_rate`),
  `crates/application/src/services/studio/stingers.rs`
  (`StingerLoader::load_cutting`, `StudioStingers::choose`, `play`,
  `keep`, `read_kept`), `studio/previews.rs`
  (`StudioService::is_preview_on`), `studio/saved.rs`,
  `crates/compositor/src/transition.rs`,
  `crates/storage/src/studio_state.rs` (`studio.json`, version 2),
  `crates/ui/src/views/production/studio/transition_panel.rs`,
  `transition_model.rs`, `preview_switch.rs`, `program_view.rs`,
  `stage/power.rs`, `apps/desktop/src/studio_wiring.rs`
  (`with_mobile_program`, `put_back_stingers`).
- **Supersedes / superseded by:** none. Amends ADR-0166, whose
  `CanvasPreviews` was to drive the ports of the app's previews, and
  ADR-0273, whose `studio.json` was in version 1.

## Context

The outputs draw cuts, fades, wipes and stingers (ADR-0141, ADR-0195,
ADR-0260), and each canvas has its own transition (ADR-0141), but nothing
in the app could choose one: every change was a 300 ms fade. A wipe always
went left, because the studio's transition had no direction. The Mobile
canvas's Program was recorded and streamed (ADR-0276) without being drawn
in the window, and the preview switches of ADR-0166 were not reached by
the app.

Constraints:

- Startup opens no GPU, device, connection or process, and does not wait
  for a stinger's images.
- Reading a stinger decodes up to 1200 images: never on the UI thread.
- `StudioService` stays the one state every drawer follows; the settings
  may not add a second one.

## Decision

1. **A wipe has a direction.** `WipeDirection` (left, right, up, down) is
   part of the studio's `Transition`; left is the default, what a wipe did
   before. The compositor maps it to its own direction, so the CPU and the
   Direct3D 11 mixes, the previews and the program canvas take it from the
   one transition. The soft edge stays a constant, a tenth of the canvas.
2. **One panel for the transitions.** A button of the studio row says the
   transition in use ("Transition: Fade, 300 ms") and opens a panel under
   the row: which canvases the settings are for (both by default, PC or
   Mobile), the kind, the duration of a fade or a wipe (50 to 20 000 ms),
   the direction of a wipe, and for a stinger its folder, its rate (24,
   25, 30, 50 or 60 images per second) and its cut point. It is there out
   of studio mode too, where a scene picked goes on air with the
   transition. A change applies at once to the next Program change. The
   panel remembers, for the session, the duration and direction a canvas
   had when a cut or a stinger replaces them.
3. **A stinger is chosen, then played.** Choosing Stinger with no folder
   changes no transition: the panel asks for one. `StudioStingers::choose`
   reads it on the background executor and cuts halfway; the loader is
   told the cut as a function of the number of images
   (`load_cutting`), so the folder is decoded once. A folder that cannot
   be played changes nothing and the reason is shown. Another rate keeps
   the cut on the same image. Of two reads for a canvas that overlap, the
   last one asked wins, unless it is refused. Leaving and coming back to
   Stinger reads nothing, but for a kept stinger that is not read yet,
   which is read then. The cut point is offered up to the end of the last
   image, and of the shorter stinger when both canvases are set at once.
4. **Kept in `studio.json`, version 2.** Each canvas gains the direction
   of its wipe, its stinger (folder, rate, cut point) and its preview
   switch. A version 1 file is read, with their defaults, and written
   again in version 2. At startup the settings are put back at once and
   the images of a kept stinger are read on a thread of its own, started
   only when one was chosen; until then, and when the folder is gone, a
   stinger is drawn as a cut and the panel says why, or the row while the
   panel is closed: the button would otherwise name a stinger nobody sees.
   The folder stays chosen, for a drive that comes back.
5. **A Mobile Program view.** The app builds a second program preview over
   a 1080 × 1920 canvas following the Mobile Program, through the same
   shared captures as the others (ADR-0194) and with a renderer of its
   own: two sizes on one renderer would make its targets again at every
   frame. The stage host puts it right of the PC Program; the two take
   half the width.
6. **The switches of ADR-0166, read by the views.** `StudioService` keeps
   the `PreviewSwitches` of the two canvases. Each view already starts and
   stops its own port as it is shown and hidden (ADR-0034), so it asks the
   switch where it asks whether it can be seen: off, its polling loop
   ends, the port is stopped (its thread ends and the captures only it
   read close) and is not started again. `CanvasPreviews`, which would
   start and stop the same ports a second time, stays for a caller without
   such views. The PC switch, in the stage's header, turns off the stage's
   preview and the PC Program's; the Mobile one is in the header of the
   Mobile Program. Outputs never look at them.
7. **The Mobile canvas of the stage draws.** It shows the scene prepared
   for the Mobile canvas, laid out on 1080 × 1920: its Preview in studio
   mode, the active scene out of it. A third preview of the app draws it
   (`ProgramPreviewService::with_prepared`), over the shared captures, only
   while the stage is on screen, its switch is on and a Mobile canvas is on
   in Settings > Video. Out of studio mode the switch stands in the
   stage's header, beside the PC one; in studio mode it stays in the
   header of the Mobile Program.
8. **Language.** The panel, the Mobile Program view and the switches read
   the catalog, in English and French (`english_studio.rs`,
   `french_studio.rs`), beside the row's own words (ADR-0294); why a folder
   was refused is said through the service area of the catalog.

## Options considered

- **Settings on a page of Settings.** Rejected: the transition is chosen
  while preparing the next scene, beside the Transition button.
- **One row of settings per canvas, both always shown.** No choice of
  canvases to make, but twice the Tab stops, and the usual case, the same
  transition on both, takes two edits.
- **A port wrapper that swallows `start` while a preview is off.** The
  views would go on polling a port that answers nothing.
- **Reading the stinger at its first use.** The first change after a start
  would be a cut.

## Consequences

- What is chosen is what the Program views, Record and Go Live draw, and
  it survives a restart on any collection.
- In studio mode the window draws four previews, and two out of it while
  a Mobile canvas is on. Each costs a render thread and a renderer while
  something changes; the Mobile switch removes the Mobile ones.
- A build before this one does not read a version 2 file: it starts with
  studio mode off and leaves the file until it saves its own.
- A stinger keeps its decoded images in memory (at most 1 GiB, the
  loader's limit) from the start while one is chosen, even when the
  transition is another kind.

## Not done here

- Items are not arranged by hand on the Mobile canvas of the stage: it
  only shows the scene.
- The Mobile Program view and the Mobile canvas of the stage are laid out on 1080 × 1920 whatever size
  Settings > Video gives the Mobile canvas, as the PC views are on
  1920 × 1080. **Amended 2026-12-23:** what is recorded, streamed, shown on
  a projector or fed to the virtual camera draws that same layout at the
  size of its canvas. Before, it was laid out in the canvas's own pixels, so
  a 1280 × 720 canvas or camera kept the top left part of the stage only.
  On a canvas of another shape than the stage's, the whole stage is drawn
  from the top left corner; the stage does not show what is left beside it.

## Verification

- `cargo test -p openrecord-desktop studio_wiring`, over the app's own
  wiring, on the CPU, with no capture: a wipe upwards on PC and a stinger
  read from a folder of images on Mobile are kept, put back after a
  restart with the Mobile preview's switch off, and drawn alike by the PC
  and Mobile Program views and by the program canvases that follow the
  Program the app hands Record and Go Live. A stinger whose folder is gone
  is said and stays chosen.
- `cargo test -p openrecord-desktop transition_canvas` (WARP): the device
  canvas of the NVENC path wipes in the direction chosen, within 1 of the
  CPU reference on every sample.
- `cargo test -p openrecord-ui --lib production::studio`, in GPUI's
  headless window at the smallest and a 1920 × 1080 size: every setting
  with the keyboard alone, for both canvases and for one; refused numbers
  and folders; the Mobile Program beside the PC one; a preview turned off
  is stopped, never started and never asked for a frame again; French.
- `cargo test -p openrecord-application --lib studio::`,
  `-p openrecord-storage --lib studio`, `-p openrecord-domain --lib
  studio` and `-p openrecord-compositor --lib program_transition`: the
  stingers kept and read again, the overlapping reads, versions 1 and 2 of
  the file, and the four directions through the program's transition
  port.
- Not verified: anything on screen, a hardware GPU, NVENC, the cost of the
  third preview, and a stinger exported by a real editor.
