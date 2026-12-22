# ADR-0078: Studio mode on both canvases

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** Open Record maintainers
- **Related:** TASK.md 5.7a, 5.7b, 5.7c; ADR-0026 (scene model);
  ADR-0028 (program preview); ADR-0061 section 4 (preview and program)
- **Supersedes / superseded by:** amends ADR-0061 section 4, whose last
  point put studio mode out of scope

## Context

The owner asked for a studio mode as in OBS (2026-12-21): a Preview
where the next scene is prepared beside the Program that is recorded and
streamed, and a Transition that sends the Preview to the Program. It
must work on both canvases, PC 16:9 and Mobile 9:16. Each canvas has its
own Preview and Program. Transition switches both canvases together by
default, with an option to switch one, and turning studio mode off keeps
the Program on air.

Today one `SceneService::active` scene feeds everything (ADR-0026,
ADR-0028), and ADR-0061 builds each canvas's render list from that same
scene. Once one canvas can transition without the other, the two
Programs can differ, so the Program can no longer be the single active
scene.

## Decision

1. **The state is a domain value.** `openrecord_domain::studio::Studio`
   holds a flag and, per canvas (`StudioCanvas::Pc`, `Mobile`), a
   Program and a Preview scene id, plus the current `Transition`. It is
   pure and `Copy`. Commands take a `CanvasTarget`, which is `Both` by
   default or `One(canvas)`:
   - `enter` copies each Program into its Preview.
   - `leave` drops the Previews and keeps every Program.
   - `set_preview` is refused outside studio mode.
   - `set_program` is refused in studio mode, where only a Transition or
     a Swap changes the Program.
   - `pick_scene` goes to the Preview in studio mode and on air
     otherwise.
   - `transition` makes the Preview the Program, and the Preview keeps
     its scene, as in OBS. A canvas whose Preview is already on air, or
     empty, does not change.
   - `swap` also puts the former Program in the Preview.
   - `reconcile` repairs references to removed scenes with the active
     scene, as a cut.
   - Enter and leave are idempotent.
2. **Program changes are the hand-off.** Every command that changes a
   Program returns one `ProgramChange { canvas, from, to, transition }`
   per canvas it changed. That is what a compositor needs to draw the
   transition (5.7b). The transition value belongs to the domain:
   `Cut`, or `Fade` or `Wipe` with a whole number of milliseconds from 50
   to 20000. It is separate from the compositor's own types, and an
   adapter maps one to the other.
3. **The application owns the Program per canvas.**
   `services::studio::StudioService` wraps the state in one lock. It
   seeds both Programs from the scene service's active scene. It checks
   scene ids against the collection and reconciles before every command,
   so a removed scene never goes on air. It keeps the last change of
   each canvas, stamped with the revision that made it, and exposes a
   lock-free revision and a subscription, for a canvas loop that polls.
   The stamp lets that loop tell a new change from one it has already
   drawn, even when the two are alike. `SceneService::active` stays what the user
   edits.
4. **The Preview costs no capture and no encoder.** A Preview is a scene
   id. Drawing it is at most a second compose of that scene on the
   canvas's device, over the capture sessions the canvas already shares
   (ADR-0061 section 2). It feeds the on-screen preview only and never
   an encoder session. The studio service holds no capture, compositor
   or encoder port.

## Options considered

### Option A: a per-canvas Program in a studio service (chosen)

- Pros: both canvases can differ, and leaving studio mode keeps both.
  The scene service and its saved file are unchanged. The model is
  testable without a GPU.
- Cons: outputs must read the Program from the studio service instead
  of `SceneService::active`, which is follow-up work.

### Option B: the Program stays `SceneService::active`, the Preview is a second id

- Pros: no output changes.
- Cons: one Program for both canvases, so switching one canvas, an owner
  requirement, cannot be done.

### Option C: a Preview canvas with its own outputs

- Pros: the Preview is drawn exactly like the Program.
- Cons: it adds a canvas thread and could tempt an encoder or capture of
  its own. The task rules that out.

## Consequences

- Done in this slice: the domain model and the application service,
  unit-tested on both canvases for every command.
- Follow-up work:
  - The canvas loops and `ProgramPreviewService` read the Program of
    their canvas from the studio service.
  - The UI shows the Preview beside the Program.
  - Studio state is persisted.
  - 5.7b draws `ProgramChange.transition` in the compositor.
  - 5.7c adds the shortcuts.
- The owner's rule that "Preview edits never touch the Program until the
  transition" is not met yet when both show the same scene: scene edits
  apply to the shared collection. Holding a pinned collection snapshot
  for the Program in studio mode is the planned way to meet it, and
  needs its own decision.

## Progress (2026-12-22)

- **Program tracks.** `services::studio::ProgramTrack`, one per canvas
  loop, reads the service once per frame (locking it only when the
  lock-free revision moved) and returns a `ProgramFrame`: the Program
  scene, or a transition from the former Program to the new one with the
  presentation time of its first frame. It ends the transition on the
  frame the compositor's `Transition::progress` reaches 1, with the same
  exact integer test. A Program change during a transition ends that one
  at once and starts the new one from the scene it was going to; several
  changes between two frames draw the last. A track never names a
  waiting Preview, so the outputs compose at most the outgoing and the
  incoming Program.
- **The compositor draws it.** `openrecord_compositor::Transition`
  converts from the studio `Transition` with the same kind and duration;
  a studio wipe goes left with a soft edge of 0.1 until the studio model
  carries a direction and an edge. `tests/studio_program.rs` runs both
  canvases in studio mode through the tracks and the CPU reference
  compositor: the Program alone byte for byte while the Previews wait,
  18 fade frames at 60 fps after a Transition, each below progress 1,
  then the new Program alone.
- **The Production tab.** A row above the preview stage holds the
  Studio mode switch, the canvases a Transition acts on (both by
  default), each canvas's Preview and Program, Swap and Transition. A
  scene picked in the rail becomes the active scene, as before, and the
  row follows it: the Preview of the chosen canvases in studio mode, on
  air on them otherwise. After a Swap the new Preview becomes the active
  scene. Shortcuts in the Production key context: Ctrl+Shift+S studio
  mode, Ctrl+Shift+T Transition, Ctrl+Shift+X Swap, Ctrl+Shift+K the
  canvases (Cmd on macOS). Headless tests drive them, and Tab and Enter,
  over ports that count preview starts and stops, recordings and
  streams: no studio command changes any count.
- **Still open.** The Production tab owns its studio service until the
  composition root shares one with the canvas loops; the canvas loops
  and the program preview do not read the Program from it yet, so the
  stage still draws the active scene (the Preview in studio mode) and
  no Program beside it; studio state is not saved; a Preview edit still
  reaches the Program when both show the same scene.

## Compliance and license notes

None: no new dependency.

## References

- OBS Studio's studio mode, Transition and Swap.
