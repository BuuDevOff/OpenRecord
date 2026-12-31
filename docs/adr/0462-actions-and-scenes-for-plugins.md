# ADR-0462: Actions and scenes for plugins

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0065 and ADR-0248 (global hotkeys), ADR-0160 and ADR-0345 (the
  Hotkeys page), ADR-0302 (shortcuts of delay presets), ADR-0450 (settings of
  plugins), ADR-0455 (effects on the graphics card).
- **Code:** `crates/application/src/services/plugin_actions.rs`,
  `crates/application/src/ports/preferences/plugin_hotkeys.rs`,
  `crates/application/src/ports/scene_names.rs`,
  `crates/plugins/src/media/told.rs`, `crates/plugins/src/runtime/feeds.rs`,
  `crates/ui/src/views/production/hotkeys/plugins.rs`,
  `crates/ui/src/views/settings/hotkeys/plugins.rs`,
  `crates/ui/src/views/production/scenes/plugin_actions.rs`.
- **Tests:** beside the code; `crates/plugins/tests/told_plugin.rs` over the
  real pipe; `apps/cli/tests/script_plugins.rs` for scripts.
- **Supersedes / superseded by:** none.

## Context

A countdown has to be started, a picture frozen, from a game. The plugin cannot
listen to the keyboard for that, and must not. `read-scenes` could be granted
since host API 0.1.0, and no message carried the scenes to a program.

## Decision

1. **One table of actions**, `PluginActions`, by plugin and action, with labels
   by language. Programs offer theirs with `offer-actions`; effects of the
   graphics card can offer theirs in the same table. An offer lasts as long as
   what does it: the process, or the effect.
2. **A capability, `hotkeys`**, low: the plugin learns that its own action was
   asked for, and no key. Manifest format 6, media plugins and scripts, host API
   0.1.4; the offer of an earlier one is refused.
3. **No shortcut by default.** The user gives one in Settings > Hotkeys, under
   the rules of every shortcut there; one that is taken is refused with the name
   of what has it. It is registered with the system at once, without a switch: an
   action of a plugin is asked for from another program. What the system says of
   it is told under its row, as for the others.
4. **A button for each action** in the menu of the plugin's source.
5. **Kept apart from the other shortcuts**, 256 at most, in version 38 of the
   preferences. The 64 of ADR-0160 already have 53 actions of Open Record to
   hold. Those of a plugin that is off are kept, and their keys are free for
   other programs meanwhile.
6. **`scenes`** tells the names of the scenes and the one on air, at the start
   and when they change, to a plugin that holds `read-scenes` and was built for
   host API 0.1.4. The one on air is the PC canvas's Program, which a
   recording's `{scene}` names. The thread that polls the plugins compares two
   counters every 20 ms; changes between two looks are told as one.

## Consequences

- An older build says that preferences of version 38 are newer than it reads.
- A shortcut a plugin's action had can be given to something else while the
  plugin is off. The action then has no shortcut that works, and its row says
  so.
- Names of scenes past 48 KiB are left out, so that the message fits a frame.
- A press the plugin cannot take at once is lost. The button says so.
