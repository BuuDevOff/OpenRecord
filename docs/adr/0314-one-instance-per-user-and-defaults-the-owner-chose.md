# ADR-0314: One instance per user, and defaults the owner chose on 2026-12-22

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4, 13.4, 17.8b, 17.10d; ADR-0036 (updates),
  ADR-0160 (changeable shortcuts), ADR-0206 (notifications), ADR-0219 and
  ADR-0265 (safe mode and the exit), ADR-0235 and ADR-0282 (Competitive
  Protection), ADR-0236 (the delay shortcuts), ADR-0033 (the elevated
  virtual camera step), ADR-0271 and ADR-0296 (camera sessions).
- **Code:** `crates/platform/src/single_instance.rs` and its `win32.rs`,
  `crates/application/src/ports/second_start.rs`,
  `crates/ui/src/native/second_start.rs`,
  `apps/desktop/src/one_instance.rs`;
  `crates/ui/src/views/production/hotkeys/custom.rs`;
  `DelayPlanPreferences` in `ports/preferences/delay_plan.rs`,
  `services/live/delay/plan.rs`,
  `crates/ui/src/views/settings/delay/destinations.rs`,
  `crates/storage/src/preferences/delay_plan.rs`;
  `crates/application/src/services/video_devices/holders.rs` and
  `feeds.rs`.
- **Supersedes / superseded by:** none. Changes the default of one
  shortcut of ADR-0236 and decision 2 of ADR-0271, and closes open question
  8 of ADR-0089 and the one ADR-0296 left.

## Context

Earlier decisions left questions that only the owner answers. On
2026-12-22 the owner took four that touch how the app behaves out of the
box:

- Ctrl+Shift+N opened the notifications (ADR-0206) and lowered the
  Instant Delay (ADR-0236). In Production the delay won, so someone who
  wanted to read a notification weakened the protection of the stream.
- Several Open Records could run and share the same settings files. The
  start history counts starts that did not settle within 30 s, so three
  quick starts opened the third in safe mode although nothing had failed.
- Which destinations Competitive Protection covers was a proposal, and a
  destination could not be taken out or put in (ADR-0282).
- When two views asked for one camera in two formats, the first to ask kept
  it (ADR-0296): a preview opened before Go Live left the program in the
  preview's format.

## Decision

### 1. Lowering the Instant Delay is Ctrl+Shift+J

(Cmd+Shift+J on macOS.) J follows I, which raises it, and no other
shortcut of the tab, the rail, the preview or the window has it. Ctrl+Shift+N
opens the notifications everywhere and does nothing else; the shortcut
table refuses it to every action and every delay preset, and the Hotkeys
page says why.

The user's own bindings stay. Someone who had already put another action or a
delay preset on Ctrl+Shift+J keeps it there: lowering the delay then takes the
first free one of Ctrl+Shift+U, Ctrl+Shift+B, Ctrl+Shift+Y and F8, shown on
the Hotkeys page as a change, and Reset says who has the default keys. Keys
the user chose for lowering the delay are untouched. A saved binding of
another action on Ctrl+Shift+N, which would hide the notifications, gives that
action its default keys back.

### 2. One Open Record per user

`main` asks for the instance name after the elevated virtual camera step
(`--vcam-install`, `--vcam-uninstall`), which exits before, and before the
start is counted or any setting is read. The only thing done earlier is
the crash log hook, which lists its own folder.

- **The name** is a digest of the per-user config directory, the folder two
  instances would share. On Windows it names a mutex and five events in the
  `Local\` namespace: per session, no rights needed, no file, nothing
  `Global\`. The digest says nothing about the user.
- **A second start** signals the first and waits. The window comes forward
  on its own thread, then the answer is given, and the second start ends
  without having read or counted anything. It passes on its right to take
  the foreground, which Windows gives to a program the user just started.
- **`--safe-mode`** on a second start cannot change the first one: its
  window comes forward and a notification says to close it, then start
  again with `--safe-mode`. With no other instance it works as before.
- **A first instance that hangs** does not answer. After 5 s the second
  start goes on, under the next of four names, where the starts after it
  find it. An instance whose window did not open within 60 s counts as
  hung too; until then it answers for its window.
- **A first instance that ends** says so once its window closed. A new
  start waits for its end, for the exit budget of 90 s and 5 s more, then
  goes on: it never reads files the other still writes. The restart after
  an update, by the installer or after an installer that failed, is this
  case. One that crashed leaves the name at once: the system releases the
  mutex. A start that takes the name of one that ended before it heard the
  request takes the request back, or it would answer itself.

The waits are design choices, not measured figures. Linux and macOS have
no implementation yet: every start goes on, as before.

### 3. Competitive Protection covers every platform

The default is the one ADR-0235 proposed and ADR-0282 built: every platform of
the catalog, self-hosted ones included, and any platform it does not know;
only the custom server is left out. The Instant Delay page now says it, and
each channel has a **Competitive Protection** switch: a custom server anyone
can watch may be covered, a self-hosted channel only friends watch may be left
out. `DestinationDelaySetting::protected` keeps the user's word (`None`
follows the platform), in version 26 of the preferences. Leaving a channel out
that lowers a delay a lot asks first, as any other change of the section. A
channel removed gives its number to the next one added, which drops what was
set under it: a new channel is covered as its platform says, never left out
because another one was. The relay cannot be left out: it feeds every channel.

### 4. The camera format on air wins

One session has a camera or capture card at a time, as ADR-0296 built it.
What is on air (the recorded and streamed program, every running canvas,
the virtual camera, and the studio's Program view) subscribes through
`VideoDeviceFeeds::on_air`. When it is lent a picture in another format, its
session says it wants the device. The session that holds it, if no view on
air shows it, closes it after the picture being read and passes it on; its
previews are lent the picture on air and say in which format, as ADR-0296
does. The last picture stays in both meanwhile, for at most three seconds.

A transition changes what is on air, and so the format: the scene that
arrives gets its own, and the preview shows it until the next transition.
Two views on air that differ (the two canvases) keep the first one's
format, since changing it would touch an output that runs. A camera already
running in the mode the program would open, asked for in another way, is
not opened again. The largest format was the alternative; it would let a
preview change what viewers see.

## Consequences

- A camera shown in the preview in another format than the program's goes
  through one close and one open when the program starts, a second or so on
  a real device: the program holds the preview's last picture meanwhile.
- Three quick starts open one window and never a safe start.
- A window that hangs costs the next start 5 s, then a second Open Record
  runs beside it and shares the settings files, as before this decision.
- An instance started as administrator refuses its name to one that is
  not: the second goes on beside it and says so in the log.
- The same user signed in twice at once (two sessions) can run two.
- A folder redirected to two paths gives two names.
- Muscle memory for Ctrl+Shift+N to lower the delay now opens the
  notifications, which weakens nothing.

## Alternatives considered

- **A lock file in the config directory**: it would see other sessions
  too, but a file held by a process that hangs cannot be taken over, and
  the request to come forward needs a second channel anyway.
- **Finding the other window by its title**: any window can carry the
  title, and a hung process keeps its window.
- **A named pipe**: its namespace is the whole machine's, so it needs an
  access list of its own to stay with the user.
- **Asking the user what to do about an instance that hangs**: a dialog
  before anything is loaded, for a case the user solves by going on.
- **Waiting for the hung instance or ending it**: it may still be writing
  a recording.
- **Leaving the lower-delay action without keys when its new default is
  taken**: the table has no action without keys, and the user would lose a
  shortcut to an update.

## Verification

- `crates/platform/src/single_instance/tests.rs`: over real mutexes and
  events of the session, each start on a thread of its own: handed over
  and answered, four at once, while the first is still opening, an
  instance that hangs or never opens its window, one that is ending and
  one that never ends, one that died.
- `crates/ui/src/views/shell/second_start_tests.rs`: the shell's window
  comes forward before the answer; the notification of a start that asked
  for safe mode.
- `apps/desktop/src/one_instance.rs`: what `main` runs, over a folder of
  the test's own: three quick starts are handed over and leave the start
  history as it was, and the next run is a normal one.
- `hotkeys/custom_tests.rs` and `shell/keyboard_tests.rs`: no default
  shares keys, the notifications' keys are refused, a user's binding on
  the new default is kept, and in the shell the notifications' keys open
  them while the delay stays.
- `live/delay/plan.rs`, `settings/delay/destinations/tests.rs`,
  `crates/storage` (version 26 and the version 25 upgrade file) and
  `apps/desktop/src/instant_delay_tests.rs`: the user's word over the
  platform's, the two switches, the file, and the composition.

- `services/destinations.rs` and `apps/desktop/src/instant_delay_tests.rs`: a
  channel given a removed one's number is covered as its platform says.
- `video_devices/on_air_tests.rs`, over a fake camera that must never be
  open twice: the program takes its format from a preview that came first
  and gives it back, a transition swaps the formats, no view goes dark
  within the hold, two views on air leave the device to the first, the same
  mode asked in two ways is opened once.
- `apps/desktop/src/preview_media/on_air_camera_tests.rs`: the app's
  program canvas and preview, the preview first.

Not verified: a real camera changing format while on air, two real
processes of the shipped program, the window taking the foreground on a real
desktop, an elevated instance beside a normal one, and the restart after a
real update.
