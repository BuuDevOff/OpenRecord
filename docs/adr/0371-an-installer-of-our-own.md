# ADR-0371: An installer of our own

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0033 (the camera installs itself), ADR-0035 (releases),
  ADR-0036 (updates), ADR-0247 (notifications), ADR-0325 (what a release
  proves).
- **Code:** `apps/setup`; `crates/ui/src/views/setup.rs`;
  `crates/application/src/ports/program_setup.rs`;
  `.github/workflows/release.yml`,
  `tools/release/windows/check-installer.ps1`.
- **Supersedes / superseded by:** the Windows installer of ADR-0035 (Inno
  Setup, for the current user) and what ADR-0033 says of the installer not
  setting up the camera. The rest of both stands.

## Context

The owner asked for an installer in the app's own design that asks for
administrator rights, installs for everyone and sets up the virtual camera
by itself. The Inno Setup one installed into a folder any program of the
user can write, which the threat model listed as an open risk of the
camera's elevated step.

Published versions update themselves by running the new installer with Inno
Setup's switches, and open the old program again when it answers anything
but 0. Whatever replaces it has to understand them.

## Decision

1. **One program, built twice.** `openrecord-setup` built with nothing to
   install is the uninstaller, `unins000.exe`. Built with the folder of
   files, that uninstaller among them, it is the setup. The files are
   inside, compressed; nothing is downloaded.
2. **It installs in Program Files, for every account.** The window runs with
   the person's own rights. One step runs elevated, after one prompt, with
   one of two fixed command lines: an account's SID and two choices, never a
   path.
3. **The files change all together or not at all.** New files are written
   beside the old ones, then swapped; a failure puts the old ones back.
4. **The camera is on by default**, set up by the installed program's own
   camera step (ADR-0033). If it fails, Open Record is still installed, and
   the window says so. Starting the setup again, or the button in the app,
   tries again.
5. **An update changes no choice.** It shows its progress, waits up to 90
   seconds for Open Record to close, never closes it, and removes the copy
   an older installer left in the person's own folders. It answers 0 exactly
   when the new program is in place.
6. **Its libraries come from the system folder only**, as it runs from the
   download folder with rights to come.
7. **It keeps the old entry in Windows' list of programs**, so an earlier
   installation for everyone is taken over.

8. **Its window shows the app.** Beside the choices, the studio in small,
   whose parts light up while it installs. It does not say how much is left,
   which the elevated step does not tell. The first steps are the app's
   (ADR-0372).

## Consequences

- An update asks for permission each time.
- An account without administrator rights cannot install or update without an
  administrator. The portable `.zip` stays.
- The setup carries the interface twice, once more in the uninstaller, so it
  is larger than it was.
- A pin on the taskbar of the older copy no longer opens anything, and its
  empty folder can stay.
- Uninstalling keeps settings and recordings.

## Verification

- Tests of the pack, the swap and its undo, the command lines, both steps
  over a stand-in for Windows, and the window drawn headless in English and
  French.
- The release workflow installs, changes, updates over the previous release,
  and uninstalls it on a computer it throws away.
- The `pictures` workflow photographs each stage in English and French.
- Not covered there: the permission prompt itself, as that computer has none.
