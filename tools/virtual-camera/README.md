# Open Record virtual camera component (Windows 11)

Open Record's virtual camera on Windows is a Media Foundation virtual
camera (`MFCreateVirtualCamera`). Windows does not run the camera inside
Open Record: the Camera Frame Server service loads a *custom media source*
DLL, which reads the frames Open Record publishes in a shared-memory ring.
That DLL is `crates/virtual-camera-source`. The design and its security
are in [ADR-0016](../../docs/adr/0016-virtual-camera.md); the installation
from the app is [ADR-0033](../../docs/adr/0033-virtual-camera-self-install.md).

## How it gets installed

There is no script to run. The first time you click **Virtual camera**
in Open Record, a small dialog asks for the camera's name (prefilled with
"Open Record") and says that Windows will ask for permission once. Click
**Install**: Windows shows its permission prompt, then Open Record

- copies the DLL from next to `openrecord.exe` to
  `%ProgramFiles%\OpenRecord\VirtualCamera`,
- registers its CLSID under `HKLM\SOFTWARE\Classes\CLSID`,
- adds your Windows account to the allow-list under
  `HKLM\SOFTWARE\OpenRecord\VirtualCamera`,

and starts the camera under the name you chose. Applications list it
under that name; ADR-0016 expects Windows to add "Windows Virtual Camera"
after it, which has not been seen yet. Another Windows account that uses Open
Record on the same PC clicks Virtual camera once too: the same prompt adds
it to the list.

Administrator rights are needed because Frame Server runs in Session 0
and only loads machine-wide registrations from a folder standard users
cannot write. The camera itself needs no rights. Open Record lists it
when it opens with the component installed (ADR-0426), and Windows keeps it
listed, Open Record running or not, until it is renamed or its component is
removed (ADR-0415).

**Settings > Virtual camera** changes the name (a running camera restarts
under the new one) and removes the component, after a confirmation and the
same permission prompt.

## Put the DLL next to the app

A release of Open Record ships the DLL next to the executable. When you
build from source, build it with the static C runtime (so that Frame
Server does not need the Visual C++ redistributable) and copy it next to
the app:

```powershell
cargo run -p xtask -- camera-source
```

This builds `openrecord-virtual-camera-source` in its own folder,
`camera-source` inside cargo's build folder, which keeps the flag away
from the rest of the build cache, and copies
`openrecord_virtual_camera_source.dll` into that build folder's `debug`
and `release`, whichever exist. The build folder is the one cargo uses:
`target` by default, or the one `CARGO_TARGET_DIR` or a
`.cargo/config.toml` names. For an executable
somewhere else:

```powershell
cargo run -p xtask -- camera-source --next-to path\to\openrecord.exe
```

Without the DLL next to the app, the dialog says that this build of Open
Record has no camera component, and nothing is installed.

To update the installed DLL, stop the camera, close the applications using
a camera, rebuild with the command above, remove the component in
Settings > Virtual camera, then click Virtual camera again. If Frame Server
still holds the old DLL, Open Record says that an app is using the camera;
restarting Windows releases it.

## Check

`status.ps1` is a read-only report of the installation, for diagnosis. It
needs no rights and changes nothing; it exits with 1 when something is
missing:

```powershell
.\tools\virtual-camera\status.ps1
```

## Test plan

The owner's test plan is in ADR-0033, section "Owner's test plan", which
replaces the installation steps of ADR-0016's plan.
