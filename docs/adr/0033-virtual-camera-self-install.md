# ADR-0033: The app installs its virtual camera component, and the user names the camera

- **Status:** accepted (2026-12-22, by the owner; the elevated step has never run; see "Not
  verified")
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** [ADR-0016](0016-virtual-camera.md) (the virtual camera,
  whose installation section this amends);
  `openrecord_application::ports::virtual_camera`,
  `openrecord_application::services::virtual_camera`,
  `crates/virtual-camera/src/setup`, `crates/virtual-camera/src/windows/setup.rs`,
  `xtask camera-source`, `tools/virtual-camera`. `TASK.md` 7.9d and 7.9h.
- **Supersedes / superseded by:** none. Amends ADR-0016, "What needs
  administrator rights, and why" and the installation steps of its
  owner's test plan.

## Context

ADR-0016 installed the Windows camera component with
`tools/virtual-camera/install.ps1`, run from an elevated PowerShell, and
the camera was always named "Open Record". Clicking Virtual camera on a
machine without the component said to run that script as administrator.
The owner asked for no script: the camera must install itself the first
time Virtual camera is clicked, and its name must be the user's choice.

What cannot change:

- Frame Server runs in Session 0 as Local Service. It loads the media
  source through a machine-wide CLSID (`HKLM\SOFTWARE\Classes\CLSID`), and
  the source trusts only the `AllowedUsers` list under
  `HKLM\SOFTWARE\OpenRecord\VirtualCamera`. Writing either needs
  administrator rights, so the first installation on a PC, and adding an
  account to the list, need one permission prompt. This ADR does not try
  to avoid it.
- The camera itself is a session camera (`MFCreateVirtualCamera`, Session
  lifetime, CurrentUser access) and needs no rights. Its friendly name is
  chosen when it is created.

What the app can own: one click, one prompt, no script and no terminal.

## Decision

### The elevated step is the app itself

Open Record relaunches its own executable with `ShellExecuteExW`, verb
`runas`, hidden, with exactly one of two command lines:

- `--vcam-install <user SID>`
- `--vcam-uninstall`

`main` checks the command line before anything else runs, logging
included. In setup mode the process does the step, opens no window,
writes no log (it may run as another account than the user's) and exits
with a code:

| Code | Meaning |
|---|---|
| 0 | Done |
| 40 | Arguments refused |
| 41 | No component next to the executable |
| 42 | The component is not the camera source for this PC |
| 43 | The installed DLL is in use |
| 44 | Not 64-bit Windows 11 (build 22000 or later) |
| 45 | Anything else failed |

The app waits for the step (at most 120 s after `ShellExecuteExW`
returns) on a dedicated thread, reads the exit code and turns it into a
sentence. A declined prompt (`ERROR_CANCELLED`) is a calm sentence, not an
error: "Windows did not get permission, so nothing changed." An unknown
code or a crash reads as code 45.

Rules of the step:

- **Arguments.** Any argument that starts with `--vcam-` (any case) puts
  the process in setup mode, and only the two exact forms are accepted;
  anything else, including extra arguments and non-UTF-8 text, exits
  with code 40 without touching anything. The launcher refuses to pass
  arguments that are empty or contain spaces or quotes.
- **The account.** The SID is checked again in the elevated process: it
  must parse, start with `S-1-5-21-` (local or domain account) or
  `S-1-12-1-` (Microsoft Entra ID account) and have exactly four more
  parts. A SID that `LookupAccountSidW` reports as a group or an alias is
  refused, as `install.ps1` refused local groups: a group would give every
  member write access to the frames.
- **The DLL.** It is taken only from one fixed place: next to the
  running executable, named `openrecord_virtual_camera_source.dll`. No
  path is ever passed on the command line. The step reads it once (at
  most 32 MiB), checks that it is a PE file for the PC's native machine
  (x64 or ARM64) exporting `DllGetClassObject` and `DllCanUnloadNow`,
  and that it does not need `VCRUNTIME140.dll` unless that is installed,
  then writes those same bytes: what was checked is what gets installed.
  An identical installed DLL is not rewritten; a different one is
  replaced through a temporary file and a rename.
- **The layout** is the one `install.ps1` wrote:
  - `%ProgramFiles%\OpenRecord\VirtualCamera\openrecord_virtual_camera_source.dll`;
  - `HKLM\SOFTWARE\Classes\CLSID\{36B988F6-…}` (default value: the
    source's description) with `InprocServer32` (default: the DLL's path;
    `ThreadingModel = Both`), in the 64-bit view;
  - `HKLM\SOFTWARE\OpenRecord\VirtualCamera`: `AllowedUsers`
    (`REG_MULTI_SZ`) and `ProtocolVersion` (`REG_DWORD`).
- **The allow-list.** The user is added to `AllowedUsers` and the other
  entries are kept, in order and without duplicates. Entries that are not
  valid user SIDs are dropped: the source fails closed on any invalid
  entry, so keeping one would break the camera for everyone. Values of
  the wrong type are replaced.
- **Removal** deletes the CLSID key and the settings key, then the
  `OpenRecord` vendor key if it is empty, then the DLL at the fixed path,
  then the two folders if they are empty. It never follows a path read
  from the registry. When Frame Server still holds the DLL, the registry
  is already clean and the step exits with code 43; the app says "An app
  is using the camera. Close camera apps and try again."
- **No logs of paths or SIDs**, in the step or in the app.

The unsafe Win32 calls stay in `crates/virtual-camera/src/windows`. The
logic (command line, SID rules, PE check, install and removal order,
allow-list merge) is a platform-independent module,
`crates/virtual-camera/src/setup`, written against a small `Machine`
trait and unit-tested with a fake registry and file system on every
operating system of the CI.

### The port and the use cases

- `VirtualCameraPort::start` takes a `CameraName`: trimmed, 1 to 64
  characters, no control or bidirectional formatting characters. Refusals
  are plain sentences ("Enter a name.", "Use at most 64 characters.",
  "Remove control characters.").
- A new port, `VirtualCameraSetup`, says whether the component can be
  installed here (`Available`, `ComponentMissing`, `NotApplicable`) and
  installs or removes it. Windows implements it as above; Linux and macOS
  report `NotApplicable` (v4l2loopback is loaded outside the app; macOS
  has no camera yet).
- `VirtualCameraService` composes the camera, the setup and the
  preferences: `install_and_start` (save the name, install, start),
  `rename` (save; restart a running camera), `uninstall` (stop, remove),
  and `start` under the saved name.
- The preferences file goes to version 3 with `virtual_camera.name`. A
  version 2 file reads with the default name; an invalid name makes the
  file corrupt, as any other invalid value does. Amended when merged on
  `v1/int`: main had already taken versions 3 to 5 (update check,
  pointer sheen, recordings folder), so `virtual_camera` arrives in
  version 6. Versions 1 to 5 still read, without a name, and a version
  3 file written by a build of this branch keeps its name.

### The user interface

- When the status is NotInstalled (no component, a missing DLL, or this
  account not in the allow-list) and the platform offers the setup,
  pressing Virtual camera opens a small dialog above the control: the
  camera's name (the saved one, "Open Record" at first), the line
  "Windows will ask for permission once.", Install and Cancel. Install
  checks the name, shows "Installing…", runs the step off the UI thread
  and starts the camera under the name. Without a DLL next to the app,
  Install is disabled and the dialog says "This build of Open Record has
  no camera component."
- Settings gains a Virtual camera page: the name and Save (a running
  camera restarts under the new name), the install state, and "Remove the
  camera component", which asks Keep or Remove first.
- No status line or message mentions a script or administrator rights.
- The backend has no other setting: formats are negotiated by the
  consumer (ADR-0016), so the name is the only choice offered.

### Building the DLL next to the app

`cargo run -p xtask -- camera-source` builds
`openrecord-virtual-camera-source` in release with `+crt-static` in its
own target folder (`target/camera-source`) and copies the DLL into
`target/debug` and `target/release`, whichever exist, or next to the
executable given with `--next-to`. `install.ps1` and `uninstall.ps1` are
deleted; `status.ps1` stays as a read-only check.

## Options considered

### Option A — Keep the scripts

- Pros: no elevated code path in the app.
- Cons: what the owner asked to remove. A terminal and administrator
  rights for a webcam is not acceptable to users.

### Option B — A separate helper executable

- Pros: the elevated code is a smaller binary.
- Cons: a second binary to build, ship and sign, with the same trust
  problem (it would also sit in a user-writable folder for a portable
  build). The app's own executable already has every type the step needs;
  the setup mode returns before any other code runs.

### Option C — The COM elevation moniker

- Pros: no relaunch.
- Cons: needs a registered, elevatable COM server (an HKLM registration,
  so an installer) and a signed binary to be offered without warnings.

### Option D — A per-user registration (HKCU)

- Rejected by ADR-0016: Frame Server runs as Local Service and does not
  see a user's HKCU. This would need no prompt but cannot work.

### Option E — An MSI or MSIX installer

- Pros: the usual Windows place for machine-wide registration.
- Cons: Open Record has no installer yet; the owner wants the app to do
  it on first use. When an installer exists, it can run the same step
  (`--vcam-install`) or write the same layout.

## Consequences

- One click and one permission prompt install the camera; the user picks
  its name.
- Each Windows account that wants the camera clicks Virtual camera once;
  an administrator approves the prompt, which adds that account to the
  list without removing others.
- The app now contains code that runs elevated. It is small, refuses
  every argument it does not expect, writes nothing that depends on
  user input except the validated SID, and is unit-tested with fakes.
- Updating the DLL means removing the component in Settings and
  installing again; there is no separate update button.

### Trust gap

- **The source DLL is taken from next to the executable.** For a portable
  build (a folder the user unpacked, or `target\debug`), that folder is
  writable by the user, so any program running as the user can replace
  the DLL before the user approves the prompt. The step then copies that
  DLL into Program Files, where Frame Server loads it as Local Service.
  The PE check only rejects files that are not a camera source for this
  machine; it does not establish who built the file. The prompt is the
  only gate, and the user cannot tell the files apart.
- **The binaries are unsigned.** The permission prompt shows an unknown
  publisher, so it cannot help the user decide either. Signing the
  executable and the DLL, and having the step check the DLL's signature
  against the executable's, is an owner item; until then the gap above
  stays.
- An installer that puts Open Record in Program Files closes most of the
  first point: the DLL next to the executable is then as protected as
  the installed copy.
- Everything ADR-0016 lists under "What the descriptor does not protect"
  still holds.

## Verification on the development machine

Constraints for this work: the elevated step was never triggered, no
permission prompt was shown, nothing was written under HKLM or HKCU,
nothing was copied into Program Files, and no camera was created.

- Unit tests with a fake registry and file system cover the command
  line, the SID rules, the exit codes, the PE check, the install order
  and values, the allow-list merge, an identical DLL not being rewritten,
  a DLL in use, missing or invalid components writing nothing, an
  unsupported PC, ARM64, groups refused, and removal (order,
  completeness, no registry path followed, in use, nothing installed).
- `WindowsCameraSetup` is tested with a fake launcher: the exact
  arguments, availability before any prompt, and the exit code mapping.
- The service, the preferences version 3 (version 6 once merged), the
  controls, the dialog's copy and the Settings page's logic have unit
  tests.
- `status.ps1` parses in PowerShell 7 and Windows PowerShell 5.1.
- The dialog and the Settings page were not opened in a running app (see
  `docs/progress.md`).

## Not verified

- `SystemMachine` (the real registry and file system) and `ShellLauncher`
  (`ShellExecuteExW` with `runas`) have never run.
- The permission prompt, its answer and the exit code read back.
- That `ShellExecuteExW` returns only once the prompt is answered, so
  that the 120 s wait covers the step alone.
- Frame Server loading the installed DLL, and applications listing the
  camera under the chosen name (and whether Windows adds text to it).
- The dialog and the Settings page on screen.
- A second account added by the prompt, and a domain or Entra ID
  account.

## Owner's test plan

Run on a Windows 11 PC you control, as yourself, with an administrator
account available. This replaces steps 2, 7, 8 (the script parts) and 10
of ADR-0016's plan; its other steps stay.

1. **Build.** `cargo build -p openrecord-desktop`, then
   `cargo run -p xtask -- camera-source`. Check that
   `target\debug\openrecord_virtual_camera_source.dll` exists.
2. **No component.** Rename that DLL, start Open Record, press Virtual
   camera. Expect the dialog with Install disabled and "This build of
   Open Record has no camera component." Cancel, close the app, rename
   the DLL back.
3. **Install.** Start Open Record, press Virtual camera. Expect the
   dialog with "Open Record" selected in the name field and "Windows will
   ask for permission once." Type a name, press Install. Expect the
   Windows prompt; approve it. Expect "Installing…", then the camera on.
   Run `tools\virtual-camera\status.ps1`: expect exit code 0.
4. **The name.** Open the Windows Camera app: note exactly how the
   camera is listed. Then do ADR-0016's steps 3 to 6.
5. **Decline.** Remove the component (step 8), press Virtual camera,
   Install, and say No to the prompt. Expect "Windows did not get
   permission, so nothing changed." and nothing installed (`status.ps1`
   exits with 1).
6. **Rename.** With the camera on, change the name in Settings > Virtual
   camera and Save. Expect "Saved. The camera restarted under the new
   name." and the new name in the Camera app (it may need reopening).
7. **Second account.** Sign in as another account, start Open Record,
   press Virtual camera, Install; approve with an administrator's
   credentials. Expect both accounts in `AllowedUsers` and the camera
   working for the second account.
8. **Remove.** Settings > Virtual camera > Remove the camera component >
   Remove, approve. Expect "The camera component was removed.",
   `status.ps1` reporting "not registered", and
   `%ProgramFiles%\OpenRecord` gone. Repeat while the Camera app uses the
   camera: expect "An app is using the camera. Close camera apps and try
   again.", then remove again after closing it.
9. **Refusals.** From a non-elevated PowerShell, run
   `(Start-Process target\debug\openrecord.exe -ArgumentList '--vcam-install' -Wait -PassThru).ExitCode`,
   then the same with `-ArgumentList '--vcam-install','S-1-5-32-544'`.
   Expect 40 both times and no window. Do not run it elevated by hand.
10. **Health.** Check Event Viewer and Reliability Monitor for errors of
    `svchost.exe -k Camera` and of Open Record.

Report what each step showed; a failing step becomes a bug.

## Compliance and license notes

No new dependency. The `windows` crate gains the features
`Win32_System_SystemInformation`, `Win32_UI_Shell` and
`Win32_UI_WindowsAndMessaging` (MIT or Apache-2.0, already a dependency).

## References

- [ShellExecuteExW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw)
  and [SHELLEXECUTEINFOW](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow).
- [RegDeleteTreeW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regdeletetreew).
- [MFCreateVirtualCamera](https://learn.microsoft.com/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-mfcreatevirtualcamera).
- ADR-0016 for the frame ring, the descriptor and the media source.
