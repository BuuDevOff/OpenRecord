# ADR-0397: Notifications, shortcuts, staying awake and one instance on Linux and macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0014 (credentials), ADR-0065 (platform ports), ADR-0247
  (toasts), ADR-0248 (global shortcuts), ADR-0314 (one instance), ADR-0364
  (clip notice), ADR-0384 (PulseAudio's protocol).
- **Code:** `crates/platform/src/`: `keep_awake`, `hotkeys`, `toast`,
  `clip_notice`, `single_instance`, `dbus.rs`;
  `crates/storage/src/credentials.rs`.
- **Supersedes / superseded by:** none.

## Context

These ports had an adapter on Windows only. Linux has no single system to
ask: a desktop offers what it offers, over D-Bus, and a Wayland desktop gives
programs less than an X11 one. macOS ties notifications to an app bundle and
its events to the main thread, which GPUI owns.

## Decision

1. **Protocols, not libraries, on Linux.** D-Bus through `zbus`, the portals
   through `ashpd`, X11 through `x11rb`, the sound server through the
   messages of `pulseaudio`: all in Rust, MIT or Apache-2.0. The app starts
   where any of these services is missing, and each feature then says it is
   not available.
2. **Staying awake.** On Linux a hold asks the desktop (the Inhibit portal,
   or `org.freedesktop.PowerManagement`) and logind, and stands when either
   agrees. logind's lock is `idle`, not `sleep`: the port promises that the
   user can still put the computer to sleep. On macOS it is an IOKit
   assertion against idle system sleep. The display is never kept on, as on
   Windows.
3. **Global shortcuts on X11** are grabbed on the root windows, once for each
   state of Caps Lock, Num Lock and Scroll Lock. A chord another program
   holds reads as taken. The chords follow their letters to a new layout.
4. **Global shortcuts on Wayland** are asked of the GlobalShortcuts portal.
   The desktop decides the keys, with ours as a preference, and may ask the
   user. Without that portal they are not available: keys grabbed through
   XWayland would work over some windows only.
5. **Global shortcuts on macOS** use Carbon's `RegisterEventHotKey`, which
   needs no permission, unlike an event tap. The calls are handed to the main
   thread through the main queue, with a limit of ten seconds.
6. **Notifications** go to `org.freedesktop.Notifications` on Linux, muted,
   one for each topic, and a click brings the window forward. On macOS they
   go to Notification Center, from a bundle only: calling it from a bare
   program ends the process, so it is not called there, and the reason says
   so.
7. **A saved clip** is told by a notification taken back after the time the
   card stays on Windows, not by a window of our own: neither Wayland nor
   macOS lets a program put one above a full-screen game for certain, and a
   notification never takes the focus. The sound is the same one, played by
   the sound server or by `AVAudioPlayer`.
8. **One instance** is a locked file and a Unix socket, in a folder with mode
   0700: `$XDG_RUNTIME_DIR/openrecord`, or the user's data folder on macOS
   and where there is no runtime folder. The kernel gives the lock up when
   the process ends, so a crash locks nobody out.
9. **Credentials** already went to the Secret Service and the login keychain.
   A session in which no Secret Service answers is now told so, and nothing
   is written elsewhere. A Secret Service that started again is opened again.

## Consequences

- On Wayland the window may not come to the front after a click on a
  notification: that needs a token the desktop gives, which GPUI does not
  take.
- Portals know a program by its application id. The desktop file is called
  `openrecord.desktop`, while portals and the Mac bundle use
  `fr.buudevoff.openrecord`: naming the file after it lets them match.
- A desktop that binds a shortcut to no keys, for the user to choose in its
  own settings, reads as refused until it is registered again.
- "Do not disturb" also hides the notice of a clip.

## Alternatives considered

- **`notify-rust`, `global-hotkey`, `keepawake`, `single-instance` crates:**
  each covers part of the ports, without the refusals and the hand-over they
  ask for.
- **An event tap on macOS or reading `/dev/input` on Linux:** hears every
  key, which needs a permission we do not want to ask for.
- **A layer-shell window for the clip card:** not offered by GNOME.

## Verification

On Linux, in a Debian container:

- **X11:** on Xvfb with keys pressed by xdotool: presses with Caps Lock and
  Num Lock on, a held key, a chord taken by another connection, a change to a
  French layout, the second of two layouts, and the end of the server.
- **Portal:** a portal of the test's own, and `xdg-desktop-portal` 1.16 in
  front of a small backend written for the test: shortcuts bound, presses
  told, session closed.
- **Staying awake:** a portal, a power manager and a logind of the test's
  own, on a private bus.
- **Notifications:** a service of the test's own, and dunst for a clip's.
- **Sound:** PulseAudio with a null output, recorded: both sounds are whole.
- **One instance:** several processes and threads, a crash included.
- **Credentials:** no session bus, a bus without a Secret Service, and GNOME
  Keyring, also when it starts anew.

On GitHub's hosted Mac (macOS 26, Apple silicon): the assertion is listed by
`pmset` and gone after; the shortcuts are heard in a program that runs
AppKit's run loop, read as taken by a second one, and follow A to its place
on a French layout; the sound is accepted and plays to its end; a secret is
kept, replaced and deleted in the keychain; a program in a bundle opens
Notification Center and posts without failing, and one without is told so.
Events made by a program reach a function key's shortcut only with the
function flag, which is how keyboards are expected to send them.

Not verified: any real Wayland desktop (KDE, GNOME, Hyprland), with its
questions and its keys; a real logind; KWallet; PipeWire's sound server; that
macOS shows a notification, its question to the user, and a click on it; the
hand-over of a second start in the app itself on Linux and macOS; a game in
full screen under any of these notices; real keyboards.
