# ADR-0466: Advanced Automation, rules that say IF, THEN and ELSE

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0034 (window events), ADR-0129 (identifiers belong to one
  collection), ADR-0159 (settings archive), ADR-0200 (watch of the recording and
  the stream), ADR-0219 (safe mode), ADR-0273 (studio mode), ADR-0391 (hidden
  window).
- **Code:** `crates/domain/src/automation/`,
  `crates/application/src/services/automation.rs` and its folder,
  `crates/application/src/ports/{automation,programs}.rs`,
  `crates/platform/src/programs/`, `crates/storage/src/automation.rs`,
  `apps/desktop/src/automation.rs`, `crates/ui/src/views/automation/`.
- **Tests:** beside each of them.
- **Supersedes / superseded by:** none.

## Context

People want scenes, sources, sounds and recordings to change by themselves when a
game comes in front, when nobody speaks, or at a time of the day. Most of these
actions could already be called. Nothing watched what should call them.

## Decision

1. **A rule is a condition and two lists of steps.** The condition is a tree of
   checks joined by AND, OR and NOT. THEN runs as it becomes true, ELSE as it
   becomes false. A rule without a condition is a macro, run by hand or by another
   rule. The model is in the domain, without a clock.
2. **A state is not an event.** "The scene is on air" is a state: the rule acts
   when it changes, and a check can ask that it lasted. "The program starts" is an
   event: it is true for the moment it is told, and the other checks are read then.
3. **Not known is not false.** A scene that is gone, a sound that is not measured
   or a system that cannot tell its programs gives "not known". It only settles a
   group when another check already does. A rule that is not known never runs, so
   NOT of a missing scene does not fire.
4. **The first look runs nothing**, unless the rule asks to run at the start:
   opening the app with a scene on air is not a change.
5. **One thread, asleep.** It wakes on what it is told, or at the time a rule waits
   for. The scenes and the studio wake it through their subscriptions. The recording
   and the stream are told by the watch of ADR-0200, which already reads them while
   one runs. A sound is read every 100 ms, only while a rule that is on listens. The
   clock is read once a minute, only while a rule reads it. Without a rule that is
   on there is no thread.
6. **Programs are listed, never opened.** On Windows the window in front, its title
   and the windows that come and go are told by `SetWinEventHook`. The list of
   processes is taken then, once a second at most, and every 5 seconds while a rule
   waits for a program, as one without a window tells nothing. No other process is
   opened. Only what a rule asks for is read. Names of programs and titles of windows
   are in the rules file, as the user wrote them, and never in a log or in the
   history. Linux and macOS have no watch yet: the page says so and does not offer
   those checks.
7. **A rule acts on what viewers see.** In studio mode a scene goes on air without
   touching the Preview, and a source or a filter changes in the Program's copy too.
   What rules change is not in the undo history, and is written to the scene file
   every 10 seconds at most.
8. **Loops end.** A rule that runs 20 times in 10 seconds, or rules that run one
   another 8 deep without a wait of a second, are turned off. The switch is saved, the
   history says why and a notification tells the user. These numbers are choices, not
   measurements.
9. **A step that fails ends its run**, and the history says which one and why. A new
   run of a rule takes the place of one that waits. A cooldown holds back changes and
   ends on what is true then, so a source is not left shown.
10. **Rules belong to a scene collection** when they name a scene. They rest while
    another one is open, and a run that waited stops there. Each reference keeps its
    name: an imported rule looks for the same names, and is off until the user turns it
    on.
11. **Starting a stream is not a step.** It was not asked for.
12. **`automation.json`**, versioned, in the settings folder. It goes in the settings
    archive with the scene collections, as `studio.json` does. An archive that holds
    it is version 3, which older builds refuse. Resetting the scene collections also
    sets the rules aside, in a copy.

## Seams

- `AutomationService::tell_plugin_event(plugin, name)` takes a named event. No plugin
  can send one yet, so the page does not offer the check
  (`AutomationParts::plugin_events`).
- `AutomationActions::animations` and `Command::Animate` start an animation. The list
  is empty until the Motion Engine gives one, so the page does not offer the step.

## Consequences

- A program without a window is seen up to 5 seconds after it starts or ends.
- The window of an app from the Microsoft Store belongs to a program of Windows
  (`applicationframehost`), not to the app: use the title.
- Variables and the history are kept in memory. Variables start again from their first
  value.
- Volumes changed by a rule are saved with the audio routing at each change.
- The history has no export.

## Options not taken

- **A script instead of an editor.** Scripts exist (ADR-0454). Rules are for those who
  do not write any.
- **WMI for the start of a program.** Its event without administrator rights polls too,
  inside another process.
- **A handle on each program, to be told of its end.** It means opening the process of a
  game, which its protection may take badly.
