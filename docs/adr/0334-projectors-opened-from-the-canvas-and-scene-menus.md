# ADR-0334: Projectors opened from the canvas and scene menus

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.7 and 3.3; ADR-0166 (the projector model, its
  window port and its GPUI adapter), ADR-0194 (one capture shared by the
  previews), ADR-0273 (the studio's Program), ADR-0276 (a pipeline per
  canvas), ADR-0315 (panels in windows of their own), ADR-0206 (where the
  main window opens), ADR-0265 (safe mode).
- **Code:** `crates/ui/src/views/projector/control.rs` and `menu.rs`,
  `crates/ui/src/views/production/scenes/projector_menu.rs`,
  `apps/desktop/src/projectors.rs`,
  `crates/application/src/services/program_preview/only.rs`, the
  `ProjectorFeeds` trait of `crates/application/src/ports/projector.rs`.
- **Supersedes / superseded by:** none. Does the follow-ups ADR-0166 left:
  the menu, the feed per projector, the call to `reconcile`.

## Context

ADR-0166 built the projector and left the app without one: no menu opened
it, no feed drew anything else than the active scene at 1920 × 1080, and
nothing called `reconcile`. The owner allowed on 2026-12-22 windows opened
by the user's click.

## Decision

1. **Where it opens from.** A button in the Preview stage's header opens a
   menu with a section for the Preview and one for the Program of each
   canvas that is on, each listing the connected displays. The menu of a
   scene, and the menu of the PC canvas where no item is, list them too. A
   display that shows the projector already says so, and picking it closes
   the projector. Displays are named by a number and a size only, those
   the display picker of the sources gives them (ADR-0196): GPUI lists
   them in another order and in logical pixels, where a 1920 × 1080
   display at 150 % is 1280 × 720. The arrangement is read on the
   background executor as a menu opens; without it the menu keeps GPUI's
   order and sizes. An open menu follows the displays that come and go.
2. **Three sources.** `ProjectorSource::Preview` joins the canvas and the
   scene: the active scene, as the stage draws it, at the size of the
   first canvas that is on. A scene is drawn at that size too.
3. **A feed per projector.** `ProjectorFeeds` is a port the composition
   root fills: a `ProgramPreviewService` per window, laid out at the
   canvas's size, following the Program of the canvas's mode with its
   fades, wipes and stinger, or `with_scene`. It shares the previews'
   capture port, so a source on the stage and on a projector is captured
   once, and has a renderer of its own. It is made when the window opens,
   drawn at most at the canvas's size and scaled by the window, at the
   previews' 30 frames a second, and less often when the program loses
   frames, as they are.
4. **What closes it.** Escape, the menu, and `check`: once a second while
   a projector is open, and at once when a display comes or goes. A
   projector whose display is gone, whose canvas is off, or whose scene
   was removed or belongs to a collection no longer open closes, and a
   notification says which. One whose display or canvas changed size
   opens again in place. With none open, nothing runs.
5. **The main window's end is theirs**, as for the panels (ADR-0315): a
   projector never keeps the app running.
6. **They are not kept between runs.** A start covers no display, safe or
   not. In safe mode the menu still opens one, on the user's click.
7. **The main window opens where it was**: `run` passes the bounds and the
   display of `Shell::restored_window` to the window (ADR-0206), and
   centres it as before when nothing was saved.

## Options considered

- **Frames of the program pipeline instead of a preview.** They exist only
  while recording or streaming, on the GPU of that pipeline, and a
  projector would then hold an output's textures. A preview draws at any
  time and costs one more render.
- **Projectors opened again at the next start.** Useful for a fixed
  installation, but a start would cover a display before the user asked,
  and a display plugged elsewhere would show the program to an audience.
  Left out; the places of the panels' windows (ADR-0315) show how it
  would be kept.
- **A subscription to the scenes and the preferences instead of a check.**
  The preferences have none, and the check costs a few reads a second
  while a projector is open.

## Consequences

- Each open projector renders its picture again on the GPU and copies it
  to its window, as the Program view does. Not measured.
- While nobody can see a projector's window, its feed is stopped and its
  captures close, by the check the stage uses (ADR-0034): the display is
  off, the session is locked, or another window covers it. The last
  picture stays, and the feed starts again as soon as the window can be
  seen. Another app that captures the window while it is covered gets that
  last picture.
- A projector on the display of the main window covers it until Escape.
- With several PC canvases, each projector shows the PC Program at its
  canvas's size, as the outputs do.
- Tested on GPUI's test platform and with the CPU renderer only. A window
  on a real second display, its edges at 100 and 150 %, Alt+F4, a cable
  pulled, and the main window's place on a real desk are not verified. The
  pointer stays visible over a projector: GPUI 0.3.0 has no cursor that
  hides it.
