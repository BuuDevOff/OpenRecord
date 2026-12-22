# ADR-0194: The Program view of studio mode, its shared captures and its stingers

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7a (studio mode: a Program view beside the
  Preview, one shared `StudioService`) and 5.7b (the stinger); ADR-0028
  (the program preview), ADR-0078 (studio mode), ADR-0130 (one capture per
  source across canvases), ADR-0141 (stingers), ADR-0163 (what the program
  preview draws), ADR-0195 (fades and wipes in the program preview).
- **Code:** `crates/application/src/services/studio/shared_capture.rs`
  (`SharedCapturePort`), `crates/application/src/services/studio/stingers.rs`
  (`StudioStingers`, `StingerLoader`, `StingerFrames`, `LoadedStinger`),
  `StudioService::scenes`, `crates/compositor/src/stinger_loader.rs`
  (`FolderStingerLoader`), `crates/capture/src/stinger_folder.rs`
  (`ImageSequenceLoader` as `StingerFrames`), `crates/ui/src/services.rs`
  (`StudioServices`, `UiServices::studio`, `UiServices::with_studio`),
  `crates/ui/src/views/production/studio.rs` and `studio/program_view.rs`
  (`ProgramView`), `crates/ui/src/views/production/workspace/stage_host.rs`;
  tests in `studio/shared_capture/tests.rs`, `studio/stingers/tests.rs`,
  the unit tests of `stinger_loader.rs` and `stinger_folder.rs`, and
  `crates/ui/src/views/production/studio/program_view_tests.rs`.
- **Supersedes / superseded by:** none. Carries out the "one service is
  shared" consequence ADR-0163 left open.

## Context

Studio mode had a row in the Production tab whose `StudioBar` built a
`StudioService` of its own, so nothing else could follow the Program it
drove. ADR-0163 gave the program preview `with_program`, which draws a
canvas's Program and its stinger, but the app had no studio to hand it,
no view to show it in, and no stinger to play: `ImageSequenceLoader`
(capture crate) and `Stinger::new` (compositor crate) were never joined.

A second program preview opens the captures of the scene it draws, on
its own. Showing the Program beside the Preview would then capture a
display both scenes show twice, which costs a capture session and can
fail for a camera that opens once (ADR-0130). The program preview is
another lane's code and may not be changed here; neither may `main.rs`,
`ports.rs` or `services.rs` of the application, which other work holds.

## Decision

1. **Captures shared below the previews.** `SharedCapturePort` wraps the
   capture port both previews are given. Opens of one source with the
   same cursor setting and frame rate read one session of the port under
   it: it starts with the first reader that starts and stops when the
   last reader stops or is dropped. A thread per session hands every
   frame and event to the readers; a reader whose queue is full loses
   that frame, as a capture's queue does. A reader that starts late is
   given the newest frame at once, so a view joining a still display is
   not left blank. A closed source or a lost device ends the session for
   new readers: the next open opens the source again. Opens run one at a
   time, so two previews opening a source together open it once. The
   other port calls pass through. The previews keep their own inputs,
   layouts and renders; only the sessions are shared.
2. **One studio, checked against its scenes.** `UiServices::studio`
   (`StudioServices`) holds the run's `StudioService`, the Program view's
   preview and the stingers. The studio row uses the shared studio only
   when `StudioService::scenes` is the scene service of `UiServices`
   (`StudioServices::shared`, as `SceneServices::library` checks the
   collections), because the composition root and tests replace that
   service after `UiServices::in_memory`; otherwise the row keeps a
   studio of its own, as before, and shows no Program view.
3. **The Program view.** With the shared studio the row owns a
   `ProgramView`, which the stage host lays beside the Preview stage,
   taking 40 % of the width, only while studio mode is on. It draws the
   PC canvas's Program, a 16:9 well, from `StudioServices::program`, a
   program preview made with `with_program` over the shared studio. The
   view starts that preview from its first render in a visible window and
   stops it, on the background executor, when studio mode turns off, the
   window is hidden or a redraw it asked for goes unanswered for 500 ms
   (the tab left the screen), as the stage does. The stop is made by the
   polling loop between two polls, so it always comes after the start a
   poll made. The well is sized at the preview quality the stage uses. It
   takes no input and no Tab stop.
4. **Stingers from their folder.** `StudioStingers` reads a canvas's
   `StingerSettings` through a `StingerLoader` once, when it is chosen,
   sets the transition of the length found (`StingerSettings::transition`)
   on the chosen canvases of the studio, and hands the stinger to every
   sink connected, such as the Program preview's `set_stinger`. A folder
   that cannot be read, or whose cut point falls after its last frame,
   changes nothing; clearing a stinger puts a stinger transition back to
   the default. `FolderStingerLoader` (compositor) is the loader: it plays
   with `Stinger::new` the frames a `StingerFrames` decodes, and
   `ImageSequenceLoader` (capture) is that decoder; the capture crate does
   not depend on the compositor outside its tests, so the join is made
   through the application's trait. Errors are sentences that name no
   file; logs carry no path.
5. **Where the traits live.** `StingerLoader` and `StingerFrames` sit in
   `services/studio/stingers.rs`, beside the one service that uses them,
   as `ComposerFactory` sits in `program_canvas.rs`, because the ports
   module was held by other work; they are additive.

## Consequences

- With the composition root's lines (below), a scene shown in both views
  opens its captures once, and the Program view costs one more render per
  frame drawn, not a capture.
- The Program view shows the PC canvas only: the stage draws no Mobile
  picture yet, and the previews lay scenes out on the 1920 x 1080 canvas.
- The canvases' loops, recordings and streams still draw the active
  scene; the shared studio is what they will follow.
- A session is shared only between readers asking the same frame rate;
  both previews use `PreviewConfig::DEFAULT`'s. The recording canvas opens
  its own captures through its own port, not shared here.
- No control chooses a stinger folder yet; `StudioStingers::set` is ready
  for one and blocks on the disk.

The composition root (`apps/desktop/src/main.rs`, not changed here) wraps
the display capture in `SharedCapturePort` before building the stage's
preview, builds the shared `StudioService` over the scene service, a
second program preview with its own renderer and text over the same
shared port `with_program(studio, StudioCanvas::Pc, clock)`, a
`StudioStingers` over
`FolderStingerLoader::new(Arc::new(ImageSequenceLoader::new()))` whose
sink hands the PC stinger to that preview, and calls
`UiServices::with_studio` once the scene service is final. The Program
preview is timed on the preview's clock; the outputs, once they follow
the shared studio, keep their own track on their own clock.

## Verification

- `cargo test -p openrecord-application --lib studio::shared_capture`:
  two readers share one session until the last stops; a late reader gets
  the newest frame; other sources, cursors and rates open their own; a
  closed source reaches every reader and opens again; two opens made
  together open once; and two real program previews, one with
  `with_program`, over the shared port and a port that counts: the same
  scene in both views opens the display once, a window added in the
  Preview opens once, a Transition opens nothing, and each session stops
  once when both views stop.
- `cargo test -p openrecord-application --lib studio::stingers`: a
  stinger becomes its canvas's transition (10 frames at 30 per second:
  334 ms) and reaches sinks connected before and after; unreadable frames
  and a late cut point change nothing.
- `cargo test -p openrecord-compositor --lib stinger_loader` and
  `cargo test -p openrecord-capture --lib stinger_folder`: frames in
  natural order from PNG files, the cut point, the end of the stinger,
  errors that name no file; and, end to end, a folder of three opaque
  PNG frames chosen through `StudioStingers`, handed by its sink to a
  program preview `with_program` on `CpuPreviewRenderer`, shown frame by
  frame on a manual clock after a Transition, then the new Program.
- `cargo test -p openrecord-ui --lib program_view`, headless GPUI at
  926 x 540 and 1886 x 1020: the Program well appears right of the
  Preview's PC canvas, 16:9, only in studio mode; its preview starts once
  and stops when studio mode turns off; a Transition changes the shared
  studio's Program; the stage's preview is not opened again and nothing
  records or streams; without a shared studio, or with one over another
  scene service, the row keeps its own and no Program view shows. Run on
  a copy of `HEAD` with these files, since the working tree held other
  work that did not build.
- Not verified: the composition root's lines (not compiled here),
  anything on screen, real captures and cameras through the shared port,
  the Mobile canvas, the cost of the second render, a stinger played in
  the app.
