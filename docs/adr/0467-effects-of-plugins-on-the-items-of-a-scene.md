# ADR-0467: Effects of plugins on the items of a scene

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0455 (effects on the graphics card), ADR-0451 (video
  filters over a pipe), ADR-0429 (a still picture is sent again), ADR-0458
  (instances of a source), ADR-0462 (what the user asks of plugins), ADR-0468
  (the controls of settings).
- **Code:** `crates/application/src/services/card_effects.rs` and its folder,
  `crates/application/src/ports/card_effects.rs`,
  `crates/ui/src/views/production/inspector/plugin_effects.rs`,
  `crates/storage/src/scenes/schema/filter_settings.rs`,
  `apps/desktop/src/card_effects.rs`.
- **Tests:** `card_effects/tests.rs`, `program_canvas/card_effect_tests.rs`,
  `inspector/plugin_effects_tests.rs`, `apps/desktop/src/plugins_effect_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

An effect can be installed and its shaders run on the card (ADR-0455), but no
scene drew one and nobody could set it. The filter of a plugin on an item held
the plugin's identifier only.

## Decision

1. **The values belong to the filter of the item.** `SourceFilter::Plugin`
   holds the plugin and its settings, texts by key. A copy or another instance
   of the source has its own. The scene file is version 22; the filters of
   older files get no setting, on both canvases and in groups. A drag is one
   step of the history.
2. **One service holds what is ready.** `CardEffects` is shared by the previews,
   the program and the virtual camera. It reads the plugins again when the host
   says that one changed, and compiles on a thread of its own, which ends when
   nothing is left to do. A view that draws never waits. Until an effect is
   ready, or when it fails, the source is drawn without it and the card of the
   filter says why.
3. **Its kind is that of the plugin.** A plugin the service knows is an effect.
   The others are programs and are filtered as before, without settings: no
   message of the protocol carries any for a filter.
4. **An effect stands at its place among the filters.** The programs still come
   first, as ADR-0451 says.
5. **Time passes only for what moves, asked for the values of each item.** One
   that does not move is given the time 0, so a still scene is composed once.
   Every layer of a picture, and both scenes of a transition, have one moment.
6. **An effect that remembers has one past for each item of each view.**
7. **Actions are those of the plugin**, shared by all its items, offered in the
   table of ADR-0462 while the effect is on. They are not saved: after a
   restart, or once turned off and on, none was pressed.
8. **A shader file of the user's** is compiled for as long as a view draws it,
   and looked at once a second meanwhile. It is asked for only by a pass that is
   not left out: a file missing or broken does not stop what does not run it. The
   picture of the user's is loaded as the image of a mask is.
9. **An effect too slow is turned off on its item**, in every view, by the rule
   of `effect_to_stop`. It is tried again when its values change, when the user
   asks in the inspector, or when the plugin is turned on again.

10. **A color is given to an effect at the size of its source**, 3,840 pixels
    long at most. Without an effect it is drawn from a frame of 2 x 2, where the
    room, a blur or a shape would mean nothing.

11. **An effect can say that it `hides` its source**, always or by a toggle of
    the user's. While it cannot be drawn, for any reason, the item is in no view
    and no output: its shaders are not ready or do not run, it was too slow, the
    drawing failed, the picture it was given cannot be read, its plugin is off or
    gone, or the system runs no effect. A blur over an address must fail closed.
    Another effect fails open, as before: the source is shown without it.
    - A plugin that is installed is asked, turned on or not. The answer is also
      kept in the filter of the item, `hides` in the scene file, for a plugin
      that is gone and for the first pictures after a start, before the plugins
      are read. It is written when the filter is added and at each change of its
      settings in the inspector.
    - When the filters of a scene fail, the layers that hide are left out and the
      others are filtered again. The processor, which runs no shader, refuses
      such a layer instead of drawing it as it is.
    - Switching the filter off shows the source: the user asked for it.

## Consequences

- A filter added by a build before `hides`, or whose plugin began to hide in an
  update, has an old answer until its settings change. It matters only when the
  plugin is gone, or in the first pictures after a start.
- The filters that programs make (ADR-0451) still show the source without them
  when they are late or stopped: nothing in their protocol says otherwise.

- An effect in the preview of a scene without a capture uses the graphics card,
  where the processor filtered such a scene before.
- A view that shows an effect that moves draws at each of its frames.
- The preview and the program each keep the past of an effect that remembers:
  a freeze pressed on air can hold two pictures one frame apart.
- A preset keeps the picture and the shader file the user chose, and puts back
  the first value of what it does not name.
