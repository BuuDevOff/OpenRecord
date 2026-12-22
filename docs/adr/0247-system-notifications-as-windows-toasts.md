# ADR-0247: System notifications as Windows toasts

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.3 (notifications); ADR-0065 (the
  `SystemNotifier` port, whose adapter choice this ADR revises);
  ADR-0206 (the window's notifications and notification centre);
  ADR-0015 (the `unsafe` policy of FFI modules); ADR-0035 (the Windows
  installer); ADR-0118 (localization).
- **Code:** `crates/application/src/ports/notifications.rs`
  (`NoticeTopic::Replay`), `crates/application/src/ports/preferences.rs`
  (`system_notifications`), `crates/application/src/services/recorder_space.rs`
  (`with_space_stop_hook`), `crates/storage/src/preferences.rs`
  (format 22), `crates/platform/src/toast.rs` with
  `toast/winrt.rs` and `toast/win32.rs`, `crates/ui/src/native/system_notices.rs`,
  `crates/ui/src/native/notifications.rs`,
  `crates/ui/src/views/settings/info_pages.rs`,
  `crates/ui/src/locale/english_notices.rs`, `french_notices.rs`.

## Context

ADR-0206 shows background events in the window: toasts in its corner
and a notification centre. A replay saved by a shortcut while a game
has the focus, a remux that ends while the window is minimised, a
channel that drops or a recording the disk space guard stops are not
seen until the user comes back. ADR-0065 added the `SystemNotifier`
port (`post`, `withdraw`, notices that never name a path, a key, a URL,
a window or a file) and chose a bridge over GPUI's
`show_system_notification` for it. That bridge was never built, and on
Windows GPUI registers an unpackaged app's id by creating
`HKCU\Software\Classes\AppUserModelId\<id>`: Open Record does not write
to the registry at run time.

An unpackaged Win32 program shows toasts through WinRT's
`ToastNotificationManager.CreateToastNotifierWithId(id)`. Windows shows
them only for an app user model id it knows: one carried by a Start
menu shortcut (`System.AppUserModel.ID`), or registered under the key
above. For any other id, reading the notifier's `Setting` fails: on
the development machine of this work, where no shortcut carries the
id, `SystemToasts::open` answers `NotRegistered`
(`toast::tests::opening_asks_windows_and_answers_in_time`, which shows
and writes nothing).

## Decision

### 1. The port stays; one topic more

`SystemNotifier`, `Notice` and `NoticeTopic` are kept as ADR-0065 wrote
them. `NoticeTopic` gains `Replay` (tag `replay`), so that a saved
replay replaces an earlier replay's notice and not a recording's.
`PreferencesStore` gains `system_notifications` (on by default, and for
a store that does not keep it) and `save_system_notifications`; the
in-memory store keeps it, and the JSON store keeps it as
`system_notifications` in preferences format 22 (version 21 reads it as
on).

`SpaceWatchedRecorder::with_space_stop_hook` calls a hook, on the
watch's thread, each time the disk space watch stops a recording and
kept its file (never for the user's stop), so that the composition root
can post the low-space stop.

### 2. A Windows adapter of its own, in `openrecord-platform`

`SystemToasts` implements `SystemNotifier` with the `windows` crate the
platform crate already uses (new features `UI_Notifications` and
`Data_Xml_Dom` only; `Cargo.lock` does not change):

- `SystemToasts::open()` starts a thread of its own, which makes the
  notifier for `APP_USER_MODEL_ID` (`BuuDevOff.OpenRecord`) and reads
  its `Setting`. `Enabled` opens; a failed read, or a value Windows may
  add later, is `NotRegistered`; the other values say that the user, a
  policy or the manifest turned toasts off. `open` waits at most 5 s
  for the answer. Nothing is written to the registry.
- `post` and `withdraw` only queue, to a bounded channel of 16; a
  notice posted while it is full is dropped (its topic is logged), and
  a thread that died answers `NotifyError::Unavailable`.
- The toast is built node by node (`SetInnerText`), never from text
  spliced into XML; it is tagged with the topic's tag in the group
  `openrecord`, so a later notice on the topic replaces it in the
  notification centre, and `withdraw` removes it from the history with
  `RemoveGroupedTagWithId`. It is silent (`<audio silent="true"/>`): a
  chime would be heard in a recording or a stream of the desktop's
  sound.
- Only a topic and an `HRESULT` are logged, never a notice's text.
- `adopt_app_user_model_id()` calls
  `SetCurrentProcessExplicitAppUserModelID` with the same id, in
  `toast/win32.rs`, the module's only `unsafe` (ADR-0015 policy). It
  writes nothing to the registry.

Elsewhere than Windows, `open` answers `Unsupported`.

### 3. The app user model id comes from the installer

The Inno Setup script gives the Start menu shortcut the id, in
`tools/release/windows/openrecord.iss`, `[Icons]`:

```
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "BuuDevOff.OpenRecord"
```

and the desktop shortcut the same one. Before the first window the
composition root calls
`openrecord_platform::toast::adopt_app_user_model_id()`
(`notices::take_app_id`), so that the window groups with that shortcut
on the taskbar; both belong together, or the pinned shortcut and the
window part on the taskbar. Without an installed shortcut (a portable
copy, a development run), `open` answers `NotRegistered` and Open Record
shows its notifications in the window only.

### 4. Which events leave the window, and when

`openrecord-ui` decides, in `native::system_notices`:

- A `Notification` may carry a `BackgroundEvent` (`told_outside`):
  `ReplaySaved` (the Replay control), `RemuxFinished` (a conversion of
  the library), `ChannelDropped` (`stream_watch`), `LowSpaceStop`. Code
  off the UI thread posts an event alone with
  `NotificationInbox::post_event`; the window says it in its language.
- The system is told only while the window is not in front (GPUI's
  window activation, followed by the window's notifications) and the
  user's switch is on. What it shows is the event's own catalog text
  (English and French), never the window's notification, whose title
  may name a file.
- When the window comes back to the front, or the switch is turned
  off, the topics posted while away are withdrawn: the window's centre
  holds them.
- `UiServices::system_notifier` is `None` by default: then only the
  window shows them.

Settings > General gains a Notifications section with the switch
(`Show system notifications`). It acts at once on the window's
notifications and is saved on the background executor; a failed save
is posted as a notification with its reason. Without a notifier, the
section says that this copy shows notifications in the window only.

## Options considered

### Adapter

#### Option A — GPUI's `show_system_notification` (ADR-0065)

- Pros: no WinRT code of ours.
- Cons: GPUI creates `HKCU\Software\Classes\AppUserModelId\<id>`,
  a run-time registry write; it runs on the UI thread's executor.

#### Option B — WinRT toasts in `openrecord-platform` (chosen)

- Pros: no registry write; usable from any thread; refuses up front
  when Windows does not know the id.
- Cons: toasts appear only once the installer's shortcut carries the
  id; a second WinRT user beside GPUI.

#### Option C — the window's notifications only

- Cons: a replay saved or a recording stopped while a game has the
  focus goes unseen.

### Where the decision lives

#### Option A — a use case in `openrecord-application`

- Cons: the text must be localized and the window's activation is a
  GPUI fact; both live in the UI.

#### Option B — the window's notifications (chosen)

- Pros: one place every notification already goes through: the views,
  the inbox and the stream watch.

## Consequences

- The composition root (`apps/desktop`, app-wiring lane) must:
  - make the inbox and the notifier before `openrecord_ui::run`:
    `let inbox = Arc::new(openrecord_ui::NotificationInbox::default());`,
    `services.notifications = Some(Arc::clone(&inbox));` and
    `services.system_notifier = openrecord_platform::SystemToasts::open().ok().map(|toasts| Arc::new(toasts) as _);`
    (`UiServices::notifications` is not set today either, so nothing
    posted from other threads reaches the window yet);
  - call `openrecord_platform::toast::adopt_app_user_model_id();` before
    the first window, in the same release as the installer line above;
  - in `recording/auto_remux.rs`, on `Ok(Some(remuxed))`, call
    `inbox.post_event(openrecord_ui::BackgroundEvent::RemuxFinished)`;
  - in `recording.rs` (`watch_space`), add
    `.with_space_stop_hook(Arc::new(move || inbox.post_event(openrecord_ui::BackgroundEvent::LowSpaceStop)))`
    to the `SpaceWatchedRecorder`.
  Until then no event reaches the system, and the automatic remux and
  the low-space stop are not posted at all.
- The switch is not in the Settings search index yet
  (`views/settings/search.rs`).
- macOS and Linux have no adapter: `open` answers `Unsupported` and the
  window's notifications stay the only ones.
- Only the replay, the conversion and the dropped channel carry an
  event today; other notifications stay in the window.

## Verification

- `crates/platform/src/toast/tests.rs`: the toast setting read as
  available or why not, the queue's order, a refusal at open, posting
  that never waits for a stuck thread and stays bounded, a failed
  toast that does not stop the next one, a dead thread answering
  `Unavailable`.
- `crates/ui/src/native/system_notices_tests.rs`: the rule (in front,
  switch), the withdrawals, the refusals, the text of every event in
  both languages (no placeholder, no path), a saved replay whose file
  name stays out of the system's notice, an event posted from another
  thread, the switch; the General page's switch saves the preference
  (`info_pages_tests.rs`). All with `InMemoryNotifier`.

### Wiring in the app

The composition root now hands the views the inbox (with the low-space
stop's hook, `23df7d98`) and posts `RemuxFinished` when an automatic
remux wrote its copy (`RemuxJobs::when_remuxed`, `99ab0487`). It does
not call `SystemToasts::open` at the start, which may wait up to 5 s:
`apps/desktop/src/notices.rs` sets `UiServices::system_notifier`, on
Windows only, to a `LazyNotifier` that opens the toasts on a thread of
its own the first time the window posts a notice, keeps what is posted
meanwhile (at most 16) and answers `Unavailable` once Windows refused.
So on Windows the General page offers the switch even where Windows
will refuse the toasts; the "this copy shows notifications in the
window only" line shows elsewhere. The installer's shortcuts carry the
id and the process takes it at its start (section 3), in one change:
`toast::tests::the_installers_shortcuts_carry_the_app_id` reads the
script, `notices::tests::the_app_takes_its_app_id_before_its_first_window`
the start, and `check-installer.ps1` reads the id back from the installed
shortcut on the release runner.

### Not verified

- No toast was shown: the live test (`toast::tests::live_toast`) is
  `#[ignore]` and was not run. That a shortcut with `AppUserModelID`
  registers the id so that `open` succeeds, that the toast shows and is
  silent, and that `RemoveGroupedTagWithId` removes it, were not run;
  whether `open` failed at `CreateToastNotifierWithId` or at `Setting`
  on the development machine was not told apart. The Inno Setup lines
  were not compiled, nor the check of the installed shortcut run, on a
  development machine: the release workflow does both.
