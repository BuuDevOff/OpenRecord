# ADR-0468: The controls of what plugins let the user set

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0448 (the `or` command), ADR-0450 (settings of a plugin
  source), ADR-0454 (scripts), ADR-0455 (effects on the graphics card),
  ADR-0459 (sounds), ADR-0273 (studio mode).
- **Code:** `crates/domain/src/plugin/settings.rs`,
  `crates/plugins/src/protocol/settings.rs`,
  `crates/plugins/src/media/pictures.rs`,
  `crates/plugins/src/runtime/views.rs`,
  `crates/application/src/services/scene_sources/inputs/places.rs`,
  `crates/ui/src/components/setting_controls/`,
  `crates/ui/src/views/production/inspector/source_settings.rs`,
  `apps/cli/src/author/effect.rs`, `sdk/go/controls.go`, `sdk/go/live.go`.
- **Tests:** beside the code, `crates/plugin-scripts/src/tests/guide.rs`.
- **Supersedes / superseded by:** none.

## Context

A plugin source could offer a choice, a switch and a picture (ADR-0450), shown
as lines of a menu. A size, a color or a title had no place there. Each set of
values also had a picture of its own: a slider dragged over a hundred values
would have made a hundred pictures, 64 being the most, and a plugin that counts
time would have started again at each of them.

## Decision

1. **Five more kinds of setting** from host API 0.1.4: a number, a color, a text
   on one line, a file and a sound of the mixer. The first four may depend on a
   setting before them (`only_when`). Every value stays a text, so scene files
   and older plugins do not change.
2. **Refused to a plugin that says an earlier host API** (`invalid`): it would
   not run on the Open Record it names. A sound needs `audio-analysis`
   (`not-granted`). The kit and the domain say the same rules, and a test holds
   them together.
3. **A file is copied**, as a picture is, to `files/<hash>.<extension>` in the
   data folder: 16 MiB at most, and only with an end of name the plugin asked for.
   What is in it is the plugin's to check.
4. **A source keeps its picture while its settings change**, for a plugin built
   for 0.1.4. `picture-settings` comes again with the same number, 30 times a
   second at most, the last values always. Other plugins see what they saw.
5. **Who shares a picture.** Two sources that begin with the same values share
   one. The one that changes gets its own, which starts as what was shown.
6. **The Program of studio mode is apart.** Each canvas's Program reads a copy of
   the scenes; its sources have pictures of their own as soon as values differ,
   so an edit in the Preview is not on air before the transition.
7. **One view leads.** Several views show a source and read an edit a moment
   apart. The values of one of them count until it has asked for nothing for
   250 ms, so a view that is late never brings an old value back.
8. **Real controls in the source inspector**: a slider with a field, a color with
   a field and four sliders, a text, a list, a switch and a file. A drag, a held
   key or a text typed in one go is one step of the history. They are one
   component, `SettingControls`, which knows nothing of plugins: the settings of
   effects use it too.
9. **The menu of a source** keeps its lines for the plugins that offer only what
   it can show. For the others it has one entry, which opens the inspector.
10. **`or` reads effects.** `or plugin new --kind effect`, `check` and `pack` use
    the host's own reader of `effect.json` and the graphics card's own check of
    the shaders. A mistake is said as `main.wgsl:12: ...`. Nothing is drawn.

## Consequences

- A plugin that says 0.1.4 has to take new values for a picture it knows.
- A setting that is hidden by its condition still has a value, which the plugin
  is given.
- Open Record does not say, when a scene file is opened, that the file of a
  setting is missing, as it does for a picture: a path cannot be told from a text
  there. The inspector says it.
- A file changed after it was chosen is copied again only once Open Record starts
  again, as a picture.
- `or` now depends on `openrecord-gpu`. On Linux and macOS that crate brings
  `wgpu`, which `or` never starts.

## Not verified

- The controls were tried in headless windows. Nobody has looked at them on a
  screen, nor with a screen reader.
