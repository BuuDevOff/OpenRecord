# ADR-0461: Inputs shown by plugins

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (capabilities), ADR-0215 (protocol), ADR-0248 (global
  shortcuts), ADR-0450 (sources of plugins), ADR-0456 (the kit).
- **Code:** `crates/application/src/ports/input_watch.rs`,
  `crates/application/src/services/input_share.rs`,
  `crates/plugins/src/media/inputs.rs`, `crates/platform/src/inputs/`,
  `crates/ui/src/views/input_sign.rs`.
- **Tests:** beside each of them, and
  `crates/plugins/tests/inputs_of_a_plugin.rs`.
- **Supersedes / superseded by:** none.

## Context

An input overlay draws the keys, the mouse and the gamepad on the stream; a
mascot moves with them. Both need to know what is pressed while a game has the
focus. The same knowledge makes a keylogger, so what a plugin is told, when, and
how the user sees and stops it matter more than the feature.

## Decision

1. **A capability of its own, `input-events`**, elevated, with a text that says
   what is seen and to hide it before a password. Media plugins only, manifest
   format 6, host API 0.1.4. Scripts and components are refused it.
2. **Told only while it is shown.** A plugin is told once it asked
   (`watch-inputs`) and while a source of it is drawn: on air, previewed or in a
   projector. Half a second after the last picture is asked for, it is told
   `inputs-paused`. An item that is hidden is not drawn.
3. **`InputShare` decides, in one place.** Nothing is told while the user hides
   the inputs, while a text field of Open Record has the focus in the window in
   front, or while the system says that what is typed is private. It starts
   private, until the system says otherwise. What waits is dropped as it closes,
   and a key pressed meanwhile stays untold until it is let go, repeats included.
4. **The user sees it and stops it.** A sign in the title bar, over every tab,
   names the plugins told. A press on it, or Ctrl+Shift+F9, hides the inputs from
   all of them until the next press; the system is then not watched at all. The
   shortcut works with any program in front while the sign is there, whatever its
   switch on the Hotkeys page says. Nothing is hidden at start.
5. **Places, not text.** Keys are named by their place (`KeyA`), whatever they
   write. No text is composed, nothing is written to a file, a log or a
   statistic, and an event prints as `InputEvent(..)`.
6. **Bounded.** At most 60 times a second (50 in practice, the poll of the
   plugins) and 64 events. Moves, wheel and axes are summed or keep their last
   value; repeats are left out. 256 events may wait; past that a press is left
   out, never a release.
7. **Windows: Raw Input on a hidden window** of a thread that sleeps between two
   messages. No low-level hook: one slows every key of the computer, and Windows
   removes it when it is late. UI Automation says as the focus moves whether it is
   on a password field; if that cannot be followed, nothing is watched. Session
   lock and the switch to another desktop make everything private. Gamepads are
   read through XInput 60 times a second, only while one is connected.
8. **Linux and macOS: not available, and the sign says why.** Wayland tells a
   program nothing of the keys of others, and reading `/dev/input` needs rights
   over every key for every program of the user. macOS needs the permission Input
   Monitoring. Neither is asked for before a password field can be told there.

`windows-core` (MIT OR Apache-2.0), already in the build, becomes a direct
dependency of the platform crate, for the handler of UI Automation.

## Threats considered

| Threat | What stands against it | What is left |
|---|---|---|
| A plugin that records what is typed | Consent of its own; told only while shown; sign with its name; hidden by one press | While it is shown, it is told keys and may keep or send them: a media plugin is a program with the user's rights, and could read the keyboard without Open Record |
| A password typed in a browser or a program | Password fields known to UI Automation are private; so is what cannot be told | See the limits below |
| The last key of a password, still held as its field goes | Untold until it is let go | |
| A password manager that types | Keys a program sends have no device and are left out | One that acts as a device is told |
| A stream key typed in Open Record | Its text fields hold everything back | |
| The lock screen, the prompt of an administrator | Windows gives Raw Input to the desktop shown only; session lock and desktop switch make it private too | |
| The stream shows the keys to viewers | That is the feature: the consent and the sign say to hide them first | A key shown is shown |
| Keys in a log or a crash report | The type prints nothing; no code logs one | A memory dump of the 20 ms that wait |
| A hidden source left in a scene | Not drawn, so not told | A source under another one is drawn, so told; the sign is there |

## Limits

- **Not known as a password:** a field shown in clear text, a terminal that asks
  for one, a game or a program that does not tell UI Automation, a remote desktop
  or a virtual machine. Hide the inputs first.
- The focus and the keys come by two ways. A key typed in the first moments after
  a click in a password field may be told before Windows says that the focus
  moved. How long that is was not measured.
- Following the focus makes some programs, browsers among them, turn on their
  support for assistive technology while a plugin is told. What it costs was not
  measured.
- While a program of an administrator is in front, Windows tells Open Record
  nothing. A key let go there stays shown until it is pressed again.
- XInput knows the gamepads of Xbox and those that pass for one, four at most,
  and not their middle button: `guide` is never told.
- Programs that change what keys do may be seen as the keyboard was pressed, not
  as they changed it. A keyboard on the screen is not told.

## Not verified

No test reads the keyboard, the mouse or a gamepad of a computer: the rules run on
made-up events, and the Windows thread was started and ended with nothing
registered. To be tried by a person: real keys and a gamepad, a password field of
a browser and of a program, the lock screen, a prompt of an administrator.

## Consequences

- A plugin that shows keys has to let go of all it holds on `inputs-paused`, which
  comes often: each password field, each field of Open Record.
- A plugin with several sources is told while one of them is shown.
- Gamepads of other makers need GameInput, whose library is not part of every
  Windows; to be looked at if it is asked for.
