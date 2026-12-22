# ADR-0065: Platform integration ports

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.6c.2 (platform ports), 3.3 (file dialogs,
  clipboard, notifications, shortcuts, DPI scaling) and 11.7 (the
  hotkeys category of Settings); ADR-0002 (hexagonal architecture);
  ADR-0004 (GPUI version pin); ADR-0006 (`PermissionKind`); ADR-0015
  (resource monitoring, whose `unsafe` rule for `openrecord-platform`
  this ADR reuses); ADR-0027 and the branch
  `feat/recordings-folder`, merged since (Show in folder, commits `9160ca9` and
  `8fc904f`); ADR-0032 (window backdrop port); ADR-0034, merged since
  from `feat/preview-exposure` (commit `aee48b3`); ADR-0063 (storage);
  ADR-0064 (plugin capabilities).
- **Supersedes / superseded by:** none

## Context

`TASK.md` 2.6c.2 asks for the platform ports. The application layer
holds one stub, `ports::platform::PlatformPort`, with a single async
`notify(title, body)` that nothing implements or calls. The stub is
left unchanged here: its removal is the owner's decision. Since `main`
was merged into this branch, the application layer also holds
`ports::window_backdrop` (ADR-0032, proposed):
`WindowBackdrop::animate_resizes`, implemented by `SystemWindowBackdrop`
in `openrecord-platform`, turns the compositor's resize animation off so
that the window keeps its blur through maximize and restore. The ports
of this ADR sit beside both and change neither.

Before adding ports, this ADR establishes what GPUI 0.3.0 already gives
the UI. `Cargo.lock` pins `gpui` 0.3.0, `gpui_platform_windows` 0.3.0,
`notify-rust` 4.19.0 and `objc2-user-notifications` 0.3.2. The sources
below were read in the local cargo registry
(`index.crates.io-1949cf8c6b5b557f`), crates `gpui-0.3.0` and
`gpui_platform_{windows,linux,macos,apple}-0.3.0`. Paths are relative to
each crate.

### What GPUI 0.3.0 already does

| Need | GPUI API | What the backends do | Used today |
|------|----------|----------------------|------------|
| File dialogs | `prompt_for_paths`, `prompt_for_new_path` (`gpui/src/platform.rs:485`, `:489`) | Linux goes through the FileChooser portal (`linux/platform.rs:839`, `:899`) | `crates/ui/src/views/production/scenes/files.rs:27`, `:89` |
| Clipboard | `read_from_clipboard`, `write_to_clipboard` (`platform.rs:631`, `:632`) | per backend | `crates/ui/src/components/text_input.rs:345` |
| In-window shortcuts | `KeyBinding`, `App::bind_keys` (`gpui/src/app.rs:2995`) | key events of our own windows | `crates/ui/src/views/production/actions.rs:57` |
| DPI | `Window::scale_factor` (`gpui/src/window.rs:3818`) | per backend | `crates/ui/src/views/production/stage/mod.rs:633` |
| Reveal, open | `reveal_path`, `open_with_system` (`platform.rs:495`, `:496`) | Windows opens Explorer on a background task (`gpui_platform_windows/src/platform.rs:847`) | `feat/recordings-folder` only |
| Notifications | `show_system_notification`, `dismiss_system_notification`, `on_system_notification_response` (`platform.rs:581`, `:592`, `:602`), with `set_app_identity` (`:571`) | see below | nowhere |
| Keep awake | `prevent_idle_sleep` returns an `ActivityGuard` (`platform.rs:555`, `:190`) | see below | nowhere |
| Sleep, wake | `on_system_sleep`, `on_system_wake` (`app.rs:1964`, `:2021`) | Windows registers for suspend and resume (`gpui_platform_windows/src/platform.rs:893`) | nowhere |
| Global hotkeys | none | — | — |
| Permission prompts | none, besides the macOS notification authorization GPUI asks for itself | — | — |

The notification and keep-awake paths differ per system:

- **Notifications.**
  - Windows: toast notifications through WinRT
    `ToastNotificationManager` (`gpui_platform_windows/src/system_notifications.rs:221`,
    `:231`). For a process without package identity, GPUI first needs
    `set_app_identity`, and then creates the registry key
    `HKCU\Software\Classes\AppUserModelId\<identifier>` with a
    `DisplayName` value (`system_notifications.rs:273` to `:279`).
  - Linux: `notify-rust` over the XDG notifications D-Bus interface
    (`gpui_platform_linux/src/linux/system_notifications.rs:1`), not the
    Notification portal.
  - macOS: `UNUserNotificationCenter`, touched lazily "so nothing can
    trigger the authorization prompt or the framework's not-in-a-bundle
    abort" until a notification is posted
    (`gpui_platform_macos/src/system_notifications.rs:3` to `:6`). GPUI
    installs the center's response delegate (`:119`).
- **Keep awake.**
  - Windows: `PowerCreateRequest` with a reason string, then
    `PowerSetRequest(PowerRequestSystemRequired)`; dropping the guard
    clears and closes the request
    (`gpui_platform_windows/src/platform.rs:139` to `:180`).
  - Linux: the Inhibit portal with the `Suspend` flag only
    (`gpui_platform_linux/src/linux/platform.rs:1715` to `:1732`). Built
    without a windowing backend feature, it returns an error
    (`:634` to `:639`).
  - macOS: `NSProcessInfo` `beginActivityWithOptions:reason:` with
    `NSActivityOptions::UserInitiated`
    (`gpui_platform_macos/src/platform.rs:1119` to `:1124`,
    `gpui_platform_apple/src/dispatcher.rs:92` to `:95`).

A search of the four backends for `RegisterHotKey`, `GlobalShortcuts`,
`RegisterEventHotKey`, `CGEventTap` and `addGlobalMonitor` found
nothing: GPUI has no global hotkeys.

Every API above is a method of GPUI's `App`, which lives on the UI
thread. The recorder, the streaming workers and the startup recovery
run on other threads (`docs/architecture/threading.md`).

### What the official documentation says

- **Windows power requests.** `PowerRequestSystemRequired` keeps the
  system running instead of sleeping after user inactivity.
  `PowerRequestDisplayRequired` keeps the display on, and needs a
  `PowerRequestSystemRequired` beside it. Power requests end when the
  user puts the system to sleep (power button, lid, Start menu), except
  away mode on S3 systems. On Modern Standby systems on battery,
  system-required requests end 5 minutes after the sleep timeout.
  Microsoft asks for a reason string, a request set just before the
  scenario, and cleared as soon as it ends.
- **`SetThreadExecutionState`** sets "the thread's execution
  requirements"; with `ES_CONTINUOUS` the state stays until the next
  call. It cannot stop the user from putting the computer to sleep and
  does not stop the screen saver.
- **macOS.** `kIOPMAssertionTypePreventUserIdleSystemSleep`, created
  with `IOPMAssertionCreateWithName`, prevents idle system sleep; the
  display may still dim and sleep, and the system still sleeps on lid
  close, from the Apple menu or on low battery. No special privilege is
  needed. `NSProcessInfo`'s `idleSystemSleepDisabled` is "a flag to
  prevent idle sleep". The page of `userInitiated`, the option GPUI
  passes, does not say whether it disables idle system sleep.
- **Inhibit portal** (interface version 3): `Inhibit(window, flags,
  options)` with flags Logout 1, User Switch 2, Suspend 4, Idle 8, a
  user-visible `reason`, released by closing the returned request.
- **`RegisterHotKey`** defines a system-wide hot key. With a null window
  handle, `WM_HOTKEY` is posted to the calling thread's queue, which
  needs a message loop. It typically fails when another hot key already
  uses the keystrokes. `MOD_NOREPEAT` stops auto-repeat. Shortcuts with
  the Windows key are reserved for the system, and F12 is reserved for
  the debugger. Application identifiers are `0x0000` to `0xBFFF`. The
  page names no permission.
- **GlobalShortcuts portal** (interface version 2): `CreateSession`,
  then `BindShortcuts` once per session, which "will typically result
  in the portal presenting a dialog"; each shortcut has a required
  `description` and an optional `preferred_trigger`, and the answer
  carries a `trigger_description`. Signals `Activated`, `Deactivated`
  and `ShortcutsChanged`.
- **macOS global key events.** `NSEvent`'s
  `addGlobalMonitorForEvents(matching:handler:)` receives copies of
  events posted to other applications, cannot modify or stop them, sees
  key events only when the process is trusted for accessibility
  (`AXIsProcessTrusted`), and is not called for the application's own
  events. Carbon's hot key API was not read.
- **macOS notification authorization.** `requestAuthorization` prompts
  the first time only; later calls return the stored answer, which the
  user can change in System Settings.
- **Windows Settings pages.** `ms-settings:notifications`,
  `ms-settings:privacy-notifications`, `ms-settings:privacy-webcam`,
  `ms-settings:privacy-microphone`,
  `ms-settings:privacy-graphicscaptureprogrammatic` and
  `ms-settings:powersleep` are listed.
- **Notification portal** (interface version 2) "lets sandboxed
  applications send and withdraw notifications". GPUI does not use it.

### Already decided elsewhere

- **Exposure.** ADR-0034, merged since, (`feat/preview-exposure`,
  `aee48b3`) adds `ports::exposure`: whether a region of a window can be
  seen, including a display that is off and a locked session, through
  `RegisterPowerSettingNotification` and
  `WTSRegisterSessionNotification`. This ADR does not duplicate it.
- **Window backdrop.** ADR-0032 (proposed, on `main`) adds
  `ports::window_backdrop` and its Windows adapter,
  `SystemWindowBackdrop`, in `openrecord-platform`. This ADR does not
  touch it.
- **Show in folder.** `feat/recordings-folder`, merged since (`9160ca9`)
  shows a recording in the file manager from the UI:
  `crates/ui/src/views/production/record.rs` checks that the file is
  there on the background executor, then calls `cx.reveal_path`;
  `crates/ui/src/views/settings/recording.rs` opens the folder with
  `cx.open_with_system`.
- **Capture permissions.** ADR-0006's `PermissionKind` (screen capture,
  camera, microphone, system audio, application audio) and
  `VideoCapturePort::permission_state` stay as they are.

## Decision

The application layer gets a port only for a need that arises off the
UI thread, or that carries a rule worth testing without a window. What
the user starts from the window stays in `crates/ui`, on GPUI.

### No port: GPUI in `crates/ui`

- File dialogs, clipboard, in-window shortcuts and DPI scaling.
- Reveal in folder and open with the system, as `feat/recordings-folder`
  does.
- Opening a page of the system settings: the UI already opens links with
  `cx.open_url` (`crates/ui/src/views/settings/destinations/form_view.rs:343`);
  the address comes from `SystemPermissions::settings_page` below.
- Buttons on notifications and their responses
  (`on_system_notification_response` runs on the UI thread).
- Sleep and wake: the UI subscribes with `on_system_sleep` and tells the
  services. GPUI documents that the process has "only a short time
  before suspending". Which service does what on suspend is left to the
  recording and streaming tracks.

### Four new ports

Each lives in its own module of `crates/application/src/ports/`, beside
the unchanged `platform.rs` and `window_backdrop.rs`. Each trait is `Send + Sync` and
synchronous, like the ports of ADR-0014 and ADR-0025. Each error is a
small enum whose `Display` is one plain sentence without a path or an
operating-system message; adapters log error codes as numbers. The
stand-ins live in `crates/application/src/stand_ins.rs`, apart from the
older ones in `in_memory.rs`.

| Module | Trait | Methods | Error | Stand-in |
|--------|-------|---------|-------|----------|
| `ports/notifications.rs` | `SystemNotifier` | `post(&Notice)`, `withdraw(NoticeTopic)` | `NotifyError` | `InMemoryNotifier` |
| `ports/keep_awake.rs` | `KeepAwake` | `hold(AwakeReason) -> AwakeHold` | `KeepAwakeError` | `InMemoryKeepAwake` |
| `ports/global_hotkeys.rs` | `GlobalHotkeys` | `register(&[HotkeyBinding]) -> HotkeyRegistration` | `HotkeyError` | `InMemoryGlobalHotkeys` |
| `ports/system_permissions.rs` | `SystemPermissions` | `state`, `request`, `settings_page` | `PermissionRequestError` | `InMemorySystemPermissions` |

#### `ports/notifications.rs`

```rust
/// What a notice is about. A later notice on the same topic replaces
/// the earlier one where the system supports it.
pub enum NoticeTopic { Recording, Stream, Storage, Recovery }

impl NoticeTopic {
    /// Stable tag handed to the system: "recording", "stream",
    /// "storage", "recovery".
    pub fn tag(self) -> &'static str;
}

pub struct Notice {
    pub topic: NoticeTopic,
    /// One short sentence.
    pub title: String,
    /// One or two short sentences.
    pub body: String,
}

pub enum NotifyError {
    /// "System notifications are not available."
    Unavailable,
}

pub trait SystemNotifier: Send + Sync {
    /// Queue `notice`; never waits for the system.
    fn post(&self, notice: &Notice) -> Result<(), NotifyError>;
    /// Remove the notice on `topic`, if one is shown.
    fn withdraw(&self, topic: NoticeTopic) -> Result<(), NotifyError>;
}
```

- A notice never holds a path, a stream key, a URL, a window title or a
  file name: the text can appear on the lock screen. Logs name the
  topic, never the text.
- `post` only queues, so a control thread may call it. A real-time
  thread (audio callback, mux loop) never does.
- Delivery is not reported: GPUI's call returns nothing, and is a no-op
  "when delivery is unavailable (e.g. authorization was denied)".
  `Unavailable` means the build or session has no notifier at all.
- **Adapter.** `crates/ui` adds a `GpuiNotifier` (UI track): a `Send`
  sender into a foreground task that calls
  `cx.show_system_notification` with `topic.tag()` as the tag and no
  action buttons. The desktop calls `set_app_identity` before the first
  window. On macOS the adapter posts nothing unless the process runs
  from an app bundle.
- **Stand-in.** `InMemoryNotifier` keeps what was posted and withdrawn
  (`posted()`, `withdrawn()`) and can be made unavailable, for tests, and
  is the composition root's notifier until the UI adapter exists.
- Which events notify (only while the window is hidden or not in front,
  a user switch per topic) is a later use case of the recording,
  streaming and recovery tracks.

#### `ports/keep_awake.rs`

```rust
pub enum AwakeReason { Recording, Streaming }

/// Keeps the system out of idle sleep until dropped.
pub struct AwakeHold { /* release closure */ }

impl AwakeHold {
    /// A hold that runs `release` once, when dropped.
    pub fn new(release: impl FnOnce() + Send + 'static) -> Self;
}

pub enum KeepAwakeError {
    /// "Keeping the computer awake is not available."
    Unavailable,
    /// "The system refused to keep the computer awake."
    Refused,
}

pub trait KeepAwake: Send + Sync {
    fn hold(&self, reason: AwakeReason) -> Result<AwakeHold, KeepAwakeError>;
}
```

- **Use case.** `crates/application/src/services/stay_awake.rs`,
  `StayAwake` over `Arc<dyn KeepAwake>`, with
  `set(reason, active: bool)` and `is_held(reason) -> bool`. It keeps at
  most one hold per reason, takes it when the reason becomes active and
  drops it when it ends. A failure is logged once per activation and
  never stops a recording or a stream. The composition root calls `set`
  around the recorder's start and stop and the streaming service's
  start and stop.
- **What is kept awake.** The system only, never the display: a
  recording may run unattended, and the display may sleep.
  Whether Windows.Graphics.Capture delivers frames while the display is
  off was not checked: if it does not, a display recording needs the
  display kept on, and `AwakeReason` gains a variant through a later
  ADR.
- **Adapter.** `openrecord-platform` adds `SystemKeepAwake`. On Windows
  it calls `PowerCreateRequest` with the reason as a simple string, then
  `PowerSetRequest(PowerRequestSystemRequired)`; the hold's release
  calls `PowerClearRequest` and `CloseHandle`. The calls live in a new
  FFI module, added to the list of modules where
  `crates/platform/src/lib.rs` allows `unsafe` (the rule of ADR-0015),
  and the reason buffer outlives the request, as GPUI's comment
  requires (`gpui_platform_windows/src/platform.rs:141`). macOS
  (`IOPMAssertionCreateWithName` with
  `kIOPMAssertionTypePreventUserIdleSystemSleep`) and Linux (the
  Inhibit portal with the Suspend flag) come with those systems'
  recorders; ADR-0027 has none yet.
- **Stand-in.** `InMemoryKeepAwake` counts live holds per reason
  (`held(reason)`) and can be told to refuse, for tests. It keeps
  nothing awake.

#### `ports/global_hotkeys.rs`

```rust
pub struct HotkeyId(pub u16);

pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key, or Command on macOS.
    pub platform: bool,
}

pub enum ChordKey {
    /// b'A'..=b'Z'
    Letter(u8),
    /// 0..=9
    Digit(u8),
    /// 1..=24
    Function(u8),
}

pub struct Chord { pub modifiers: Modifiers, pub key: ChordKey }

impl Chord {
    /// At least one of control, alt or platform, or a function key, so
    /// that a plain letter is never taken from every application. The key
    /// must also be within its documented range. Adapters may refuse more:
    /// on Windows, chords with the Windows key and F12, which the system
    /// reserves (ADR-0065).
    pub fn is_allowed(&self) -> bool;
}

pub struct HotkeyBinding {
    pub id: HotkeyId,
    /// What the hotkey does, for the system's own dialogs.
    pub description: String,
    pub chord: Chord,
}

pub enum HotkeyState {
    /// Registered; `trigger` is the chord as the system shows it.
    Active { trigger: String },
    /// Another application holds the chord.
    Taken,
    /// The system, or the user in a system dialog, refused it.
    Refused,
}

/// Live hotkeys. Dropping it unregisters every one.
pub struct HotkeyRegistration {
    pub states: Vec<(HotkeyId, HotkeyState)>,
    /// One message per press; bounded, presses past the bound are
    /// dropped.
    pub pressed: crossbeam_channel::Receiver<HotkeyId>,
    /* release closure */
}

impl HotkeyRegistration {
    pub fn new(
        states: Vec<(HotkeyId, HotkeyState)>,
        pressed: crossbeam_channel::Receiver<HotkeyId>,
        release: impl FnOnce() + Send + 'static,
    ) -> Self;
}

pub enum HotkeyError {
    /// "Global shortcuts are not available here."
    Unavailable,
    /// "Global shortcuts need a permission."
    NeedsPermission,
    /// "Global shortcuts are already registered."
    Busy,
    /// "Global shortcuts could not be registered."
    Failed,
}

pub trait GlobalHotkeys: Send + Sync {
    /// Register `bindings`. One registration at a time: a second call
    /// while one is alive returns `Busy`.
    fn register(&self, bindings: &[HotkeyBinding])
        -> Result<HotkeyRegistration, HotkeyError>;
}
```

- Presses only. Neither `WM_HOTKEY` nor this port reports a release, so
  push-to-talk is not covered; it needs another route and its own ADR.
- Which hotkey does what (Record, Go Live, Replay, Screenshot) and where
  the chords are saved (preferences, ADR-0063) belong to the Settings
  page of `TASK.md` 11.7 and its use case.
- **Adapter.** `openrecord-platform` adds `SystemGlobalHotkeys`.
  - Windows (now): one named thread with its own message loop;
    `RegisterHotKey(NULL, id, modifiers | MOD_NOREPEAT, vk)` per
    binding, identifiers within `0x0000..=0xBFFF`. A chord with
    `platform` set, or F12, is `Refused` without calling the system; a
    binding the system refuses reads as `Taken`, the cause the page
    documents. `WM_HOTKEY` becomes a `try_send` on the channel.
    Dropping the registration posts a message that makes the thread
    call `UnregisterHotKey` for each and exit.
  - Linux (later): the GlobalShortcuts portal, one session per
    registration, `description` and `preferred_trigger` from the
    binding, `trigger_description` as the trigger, `Activated` as a
    press; no portal means `Unavailable`. A D-Bus client becomes a
    direct dependency of `openrecord-platform` then (`ashpd` and `zbus`
    are already in the lock through GPUI and ADR-0014), which needs its
    own decision.
  - macOS (later): not decided. The documented route, an `NSEvent`
    global monitor, needs accessibility trust and only observes; the
    Carbon route was not read. `NeedsPermission` exists for it.
- **Stand-in.** `InMemoryGlobalHotkeys` follows the Windows adapter's
  rule, so that use cases and UI tested against it offer only chords the
  shipped adapter takes: it marks every allowed chord without `platform`
  and other than F12 `Active` (trigger text such as "Ctrl+Shift+R") and
  every other one `Refused`, and has `press(id)` for tests.
  `Chord::is_allowed` says that adapters may refuse more.

#### `ports/system_permissions.rs`

```rust
/// Permissions beyond ADR-0006's capture permissions.
pub enum SystemPermission { Notifications, GlobalHotkeys }

pub enum SystemPermissionState {
    Granted,
    Denied,
    /// The system has not asked the user yet.
    NotDetermined,
    /// The system cannot say, or this build does not ask it.
    Unknown,
}

pub enum PermissionRequestError {
    /// "This permission cannot be asked for here."
    Unavailable,
    /// "The permission request failed."
    Failed,
}

pub trait SystemPermissions: Send + Sync {
    /// Never shows anything to the user.
    fn state(&self, permission: SystemPermission) -> SystemPermissionState;
    /// Shows the system's prompt where one exists, and waits for the
    /// answer.
    fn request(&self, permission: SystemPermission)
        -> Result<SystemPermissionState, PermissionRequestError>;
    /// The address of the system settings page where the user changes
    /// it, for the UI to open; `None` where no documented page exists.
    fn settings_page(&self, permission: SystemPermission) -> Option<String>;
}
```

| | Windows | Linux | macOS |
|---|---|---|---|
| `Notifications` state | `Unknown` (no query read yet) | `Unknown` | `UNUserNotificationCenter` settings (later) |
| `Notifications` request | no prompt was read: returns the state | returns the state | `requestAuthorization`, which prompts once |
| `Notifications` page | `ms-settings:notifications` | `None` | `None` (no page address read) |
| `GlobalHotkeys` state | `Granted` (`RegisterHotKey` names no permission) | `NotDetermined` until the portal dialog answered | `AXIsProcessTrusted` (later) |
| `GlobalHotkeys` page | `None` | `None` | `None` |

- **Adapter.** `openrecord-platform` adds `SystemPermissionsAdapter`,
  Windows first, per the table. As built (2026-12-22): the state of
  `Notifications` on Windows is read from the toast setting ADR-0247
  found, `Unknown` when Windows does not know the app's id; macOS and
  Linux answer `Unknown`, and refuse a request as unavailable, until they
  have an adapter. The General page of Settings says when the system
  refuses notifications and opens the page that changes it.
- **Stand-in.** `InMemorySystemPermissions`: states set by the test, and
  a configured answer that `request` turns `NotDetermined` into.
- The settings pages of capture permissions
  (`ms-settings:privacy-webcam`, `ms-settings:privacy-microphone`,
  `ms-settings:privacy-graphicscaptureprogrammatic`) belong to the
  capture track; adding them would touch `PermissionKind`, which this
  ADR does not.

### Threading

- `SystemNotifier::post` and `withdraw` only queue.
- `KeepAwake::hold` is quick on Windows; on Linux it will wait for a
  D-Bus round trip. Call it from a control thread or a background
  executor, never from a real-time thread.
- `GlobalHotkeys::register` and `SystemPermissions::request` may wait for
  the user in a system dialog: background executor only, never the UI
  thread.
- `SystemPermissions::state` and `settings_page` never prompt; the UI
  calls them on its background executor, like every other port.

### Composition root

`apps/desktop` builds `SystemKeepAwake`, `SystemGlobalHotkeys` and
`SystemPermissionsAdapter` on Windows and the in-memory stand-ins
elsewhere, and `InMemoryNotifier` until the UI track adds
`GpuiNotifier`. `StayAwake` is built once and shared by the recorder
and streaming wiring.

## Options considered

### Notifications

#### Option A — a bridge over GPUI in `crates/ui` (chosen)

- Pros: one owner of the Windows AppUserModelID, the macOS response
  delegate and the bundle check; no new dependency.
- Cons: depends on the UI thread running; inherits GPUI's registry key
  on Windows (see Consequences).
- License: no new crate.

#### Option B — an adapter of its own in `openrecord-platform`

- Pros: works without the UI thread.
- Cons: a second toast notifier and AppUserModelID registration; on
  macOS a second response delegate on the one notification center,
  where GPUI already sets one; `notify-rust` becomes a direct
  dependency.
- License: `notify-rust` would need checking; not done.

#### Option C — in-app messages only

- Pros: nothing to integrate.
- Cons: a recording that stops while the window is minimised goes
  unnoticed.

### Keeping the system awake

#### Option A — GPUI's `prevent_idle_sleep` through the UI

- Pros: exists on all three systems.
- Cons: an async task started from the UI thread, so a recording's
  guarantee depends on the UI loop; on Linux it needs a windowing
  backend feature; on macOS it passes `userInitiated`, whose page does
  not say it disables idle sleep.

#### Option B — `openrecord-platform` with power requests (chosen)

- Pros: callable from any thread; handle-based, so a hold may be taken
  on one thread and dropped on another; the documented semantics on
  each system.
- Cons: repeats about forty lines of GPUI's Windows code; adds unsafe
  calls to the platform crate's FFI module.
- License: the `windows` crate is already a dependency of the platform
  crate; new features of it only.

#### Option C — `SetThreadExecutionState`

- Pros: one call.
- Cons: it sets the calling thread's requirements, so the hold would be
  tied to one thread; it is not a reference-counted object with a
  reason like a power request.

### Global hotkeys on Windows

#### Option A — `RegisterHotKey` (chosen)

- Pros: documented; no permission; the process sees only its own
  chords.
- Cons: presses only; a chord another application holds fails; Windows
  key chords and F12 are excluded.

#### Option B — a low-level keyboard hook

- Pros: releases and any key.
- Cons: sees every keystroke the user types, in every application; its
  documentation was not read. Not chosen.

### Shape

#### Option A — grow `PlatformPort`

- Cons: the owner keeps the stub unchanged; one trait with unrelated
  methods forces every stand-in to implement all of them.

#### Option B — four small ports (chosen)

- Pros: each service depends on what it uses; each stand-in is small.

## Consequences

- Positive: recordings and streams keep a Windows machine out of idle
  sleep; global hotkeys work while a game has the focus; services can
  tell the user about a stopped output while the window is hidden; the
  UI keeps using GPUI where GPUI already does the job.
- **Registry.** On Windows, an unpackaged Open Record that shows a
  notification through GPUI creates
  `HKCU\Software\Classes\AppUserModelId\<identifier>` with a
  `DisplayName` value. ADR-0027 states that nothing is written to the
  registry for recording. The owner must accept this per-user key, and
  its removal by the uninstaller, before `GpuiNotifier` is wired;
  otherwise notifications stay off on Windows.
- **macOS bundle.** GPUI's notification module mentions the framework
  aborting outside an app bundle, so notifications work only in a
  bundled build; unbundled development runs never post.
- **Sleep still happens.** The user can always put the machine to sleep,
  and every power request then ends. On Modern Standby laptops on
  battery, Windows ends the request 5 minutes after the sleep timeout.
  What a recording does on suspend is the recording track's follow-up
  (`on_system_sleep`).
- **Display.** The display may sleep during a recording. Unverified for
  display capture (see above).
- **Push-to-talk** is not covered by `GlobalHotkeys`.
- **Unsafe code.** `openrecord-platform` gains power request and hot key
  calls in two new FFI modules; each is added to the crate's list of
  modules allowed `unsafe`, with `clippy::undocumented_unsafe_blocks`,
  as ADR-0015 did for the resource monitor.
- The stub `PlatformPort` stays unused beside the new ports; removing it
  is for the owner.
- Follow-ups: `GpuiNotifier` (UI track); the Windows adapters
  (`SystemKeepAwake`, `SystemGlobalHotkeys`,
  `SystemPermissionsAdapter`); the Hotkeys page of Settings; macOS and
  Linux adapters with their launchers.

## Verification

This ADR is a design. What was checked:

- The GPUI sources cited above were read in the local registry; the
  versions match `Cargo.lock`.
- A text search of the four GPUI backends for global hotkey APIs found
  none.
- A text search of the repository's Rust sources found no call of
  `set_app_identity`, `show_system_notification`, `prevent_idle_sleep`
  or `on_system_sleep`.
- The branch files were read with `git show` on
  `feat/recordings-folder` and `feat/preview-exposure`.

### Not verified

- The four ports, their stand-ins and the `StayAwake` use case exist on
  this branch, with unit tests (commits `c23ab6a` and `e76107c`). No
  adapter exists, nothing is wired into `apps/desktop`, and nothing was
  tried against Windows, Linux or macOS.
- Whether Windows.Graphics.Capture delivers frames while the display is
  off.
- Whether `NSActivityOptions::UserInitiated` disables idle system sleep.
- The Windows notification state query, the macOS Carbon hot key API,
  the macOS settings page addresses and the accessibility prompt
  option: none was read.
- Whether GPUI's toast notifications show for an unpackaged build
  without a Start menu shortcut.

## Compliance and license notes

This section is analysis for the owner, not legal advice. No new crate
is proposed: the Windows adapters use the `windows` crate (MIT OR
Apache-2.0) that `openrecord-platform` already depends on, with more of
its features. A Linux D-Bus client and any macOS binding are left to
their own decisions. Writing a per-user registry key through GPUI is a
product decision flagged above, not a licence matter. Nothing here
copies third-party code; GPUI is Apache-2.0 (ADR-0004).

## References

Read on 2026-12-13 with a documentation fetcher; dates are the pages'
own. Apple pages were read through their JSON form,
`https://developer.apple.com/tutorials/data/documentation/<path>.json`,
because the HTML pages are rendered by script; Apple shows no page date,
so the versions given are the availability the pages list.

- Microsoft, `PowerSetRequest` (updated 2025-07-01):
  <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest>
- Microsoft, `SetThreadExecutionState` (updated 2025-07-01):
  <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate>
- Microsoft, `RegisterHotKey` (updated 2025-07-01):
  <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey>
- Microsoft, Launch Windows Settings (`ms-settings:` URIs, updated
  2026-11-02):
  <https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings-app>
- Apple, `IOPMAssertionCreateWithName` (macOS 10.6+):
  <https://developer.apple.com/documentation/iokit/1557134-iopmassertioncreatewithname>
- Apple, `kIOPMAssertionTypePreventUserIdleSystemSleep` (macOS 10.7+):
  <https://developer.apple.com/documentation/iokit/kiopmassertiontypepreventuseridlesystemsleep>
- Apple, `ProcessInfo.ActivityOptions.userInitiated` and
  `idleSystemSleepDisabled` (macOS 10.9+):
  <https://developer.apple.com/documentation/foundation/processinfo/activityoptions/userinitiated>,
  <https://developer.apple.com/documentation/foundation/processinfo/activityoptions/idlesystemsleepdisabled>
- Apple, `NSEvent.addGlobalMonitorForEvents(matching:handler:)` (macOS
  10.6+):
  <https://developer.apple.com/documentation/appkit/nsevent/addglobalmonitorforevents(matching:handler:)>
- Apple, `AXIsProcessTrusted` (macOS 10.4+):
  <https://developer.apple.com/documentation/applicationservices/1460720-axisprocesstrusted>
- Apple, `UNUserNotificationCenter.requestAuthorization` (macOS 10.14+):
  <https://developer.apple.com/documentation/usernotifications/unusernotificationcenter/requestauthorization(options:completionhandler:)>
- XDG Desktop Portal, Inhibit (interface version 3), GlobalShortcuts
  (version 2) and Notification (version 2):
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Inhibit.html>,
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html>,
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html>
- GPUI 0.3.0 sources in the local cargo registry (paths above).
