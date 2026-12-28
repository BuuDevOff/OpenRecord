# ADR-0398: System features on Linux and macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0015 (resource monitor), ADR-0034 (exposure tracker),
  ADR-0215 and ADR-0269 (plugin processes), ADR-0228 and ADR-0241 (recycle
  bin), ADR-0242 (delay ring around the cache), ADR-0365 (portable copies).
- **Code:** `crates/platform/src` (`clock`, `computer`, `capabilities`,
  `languages`, `desktop_settings.rs`, `exposure`, `recycle_bin`,
  `resources`, `x11.rs`), `crates/updates/src/portable.rs`,
  `crates/storage/src/delay_ring.rs`, `crates/plugins/src/process.rs`.
- **Supersedes / superseded by:** none.

## Context

Several features were written for Windows only. On Linux and macOS their
ports answered "unknown" or "unsupported": recordings could not be deleted,
file names used UTC, previews were drawn while nobody could see them, the
desktop's accessibility settings were ignored, and updates sent the user to a
web page.

## Decision

1. **Only crates already in `Cargo.lock`**: `rustix`, `libc`, `x11rb`, `zbus`,
   `libloading` and the `objc2` family. Nothing new is linked. A library the
   system may lack (NVIDIA's) is loaded when it is there.
2. **Trash.** Linux follows the freedesktop.org specification: a rename into
   the trash of the file's own volume. A volume that takes no trash keeps the
   file; it is never copied then deleted. macOS uses `NSFileManager`. Neither
   system locks a file being written, so the processes of the user are asked
   whether one has it open for writing. When one of several files cannot go,
   those already moved come back.
3. **Desktop settings on Linux** come from the Settings portal, on a thread of
   its own that follows changes. The interface reads the last known value; only
   the first question waits, at most 250 ms.
4. **Exposure.** X11 tells of a window that is minimised, unmapped, on another
   desktop, off every monitor, or fully covered. With a compositor the server
   never says "covered". macOS tells it for the whole window
   (`occlusionState`). Wayland tells nothing: the answer is "unknown", and
   drawing goes on.
5. **Resources.** A figure the system gives no unprivileged program stays
   empty. Linux gives the process's own GPU work through DRM `fdinfo` or
   NVIDIA's library, opened only once the process uses such a card, since
   opening it wakes the card. macOS gives the load of the whole card only.
6. **Updates.** A folder unpacked from the Linux release replaces itself as on
   Windows, with the same SHA-256 check. If the new program cannot start, or
   ends within a second, the old files come back. A copy installed another way
   (recognised by the files missing beside it) is sent to the release page. On
   macOS the checked disk image is opened and the user replaces the app:
   nothing is signed, and an app that rewrites itself would need rights over
   `/Applications`.
7. **Delay ring.** `O_DIRECT` on Linux, set once the file exists because a
   refusal at creation can leave a file behind, and `F_NOCACHE` on macOS. A
   volume that refuses keeps the cached ring.
8. **Drives that are not mounted.** A folder under `/Volumes`, `/media`,
   `/run/media` or `/mnt` whose drive is gone is unavailable. It is not made
   again on the system disk.
9. **Plugins that are programs** run with the user's rights on Linux and macOS;
   the consent text already says so. They get no environment, only their
   pipes, and a process group that ends with them. Linux also limits their
   memory (`RLIMIT_DATA`). Component plugins keep the WebAssembly sandbox on
   every system.

## Consequences

- A plugin that is a program is less confined than on Windows: no processor limit,
  no reduced rights, and no forced end when Open Record crashes.
- On Linux, a program run by another user that writes to a recording is not
  seen by the trash.
- Reduced transparency has no Linux setting, so it is never on there.

## Alternatives considered

- **The `trash` crate**: a new dependency that copies between volumes.
- **Reading GNOME's and KDE's own settings**: one path per desktop, closed to
  sandboxed programs; the portal gives both.
- **Bubblewrap or Landlock for plugins, `sandbox-exec` on macOS**: worth a
  decision of its own; the first may be missing, the last is deprecated.
- **Replacing the macOS app by itself**: waits for signed releases.

## Verification

Linux was run in a Debian 12 container, with Xvfb and openbox for the windows
and a stand-in portal on a private bus. macOS was run on GitHub's runners. Not
verified: a real GNOME or KDE session, Wayland, AMD and Intel graphics cards,
NVIDIA's figures for one process, a real removable drive, and an update between
two published versions.
