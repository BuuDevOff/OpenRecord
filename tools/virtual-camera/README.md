# Open Record virtual camera component (Windows 11)

Open Record's virtual camera on Windows is a Media Foundation virtual
camera (`MFCreateVirtualCamera`). Windows does not run the camera inside
Open Record: the Camera Frame Server service loads a *custom media source*
DLL, which reads the frames Open Record publishes in a shared-memory ring.
That DLL is `crates/virtual-camera-source`, and it must be installed once
by an administrator. The design, its security and what is not verified
are in [ADR-0016](../../docs/adr/0016-virtual-camera.md).

| Script | Rights | What it does |
|---|---|---|
| `install.ps1` | administrator | Copies the DLL to `%ProgramFiles%\OpenRecord\VirtualCamera`, registers its CLSID under HKLM and writes the allow-list of accounts that may feed the camera. |
| `uninstall.ps1` | administrator | Removes the registration, the allow-list and the installed DLL. |
| `status.ps1` | none | Read-only report of the installation; exits with 1 when something is missing. |

None of the scripts runs `regsvr32`, restarts a service or creates a
camera. Open Record creates a *session* camera when you turn it on, and
Windows removes it when Open Record stops.

## Build the DLL

The DLL is built with the static C runtime so that Frame Server does not
need the Visual C++ redistributable. A separate target directory keeps
the flag away from the rest of the workspace's build cache:

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build -p openrecord-virtual-camera-source --release --target-dir target\camera-source
Remove-Item Env:RUSTFLAGS
```

The result is
`target\camera-source\release\openrecord_virtual_camera_source.dll`,
which is where `install.ps1` looks by default (`-Dll` overrides it).

## Install

From an elevated PowerShell (64-bit), in the repository:

```powershell
.\tools\virtual-camera\install.ps1
```

The account running the script is allowed. If you elevate with another
administrator account, name the account that will run Open Record:

```powershell
.\tools\virtual-camera\install.ps1 -User "$env:COMPUTERNAME\alice"
```

Running the script again adds accounts; `-ResetUsers` replaces the list.
Only user accounts are accepted: groups would let every member write
frames into the camera.

To update the DLL, stop the camera in Open Record, close the applications
using a camera, rebuild and run `install.ps1` again. If Frame Server
still holds the old DLL, the copy fails with a message; restarting
Windows releases it.

## Check

```powershell
.\tools\virtual-camera\status.ps1
```

## Uninstall

Stop the camera in Open Record, then from an elevated PowerShell:

```powershell
.\tools\virtual-camera\uninstall.ps1
```

## Test plan

The owner's test plan (camera apps, browsers, formats, accounts and
failure cases) is in ADR-0016, section "Owner's test plan".
