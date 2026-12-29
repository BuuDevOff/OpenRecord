# ADR-0426: The virtual camera is listed before it is turned on

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.9h; ADR-0016 (the virtual camera), ADR-0033 (its
  installation), ADR-0371 (the installer), ADR-0412 (the Open Record picture),
  ADR-0415 (the camera stays listed).
- **Code:** `VirtualCameraPort::list`;
  `crates/application/src/services/virtual_camera.rs`;
  `crates/virtual-camera/src/windows/` (`mod.rs`, `session.rs`);
  `list_camera` in `apps/desktop/src/main.rs`.
- **Supersedes / superseded by:** once accepted, amends ADR-0415: the camera
  appears at the first launch with its component, not at its first start.

## Context

The owner reported on 2026-12-29 that a program opened before the virtual camera
was turned on has to be started again to find it.

- **The camera does not exist before its first start.** Microsoft says so of
  `IMFVirtualCamera::Start`: until it succeeds, "the underlying virtual camera
  does not yet exist". Installing the component only registers the source of its
  pictures. Open Record called `Start` only when the user turned the camera on.
- **The version installed on the owner's PC also takes it away.**
  0.8.3-alpha.3 comes before ADR-0415: its camera has the session lifetime, and
  Windows removes it at each stop. On that PC, the list of kept cameras of
  ADR-0415 was never written and Windows knew no virtual camera. If the report
  is about that version, every start made a new device.
- **A program that looked for cameras earlier does not know the new one** until
  it looks again. Windows lets programs be told of new devices
  (`RegisterDeviceNotification`), and Chromium asks for it for
  `KSCATEGORY_VIDEO`, one of the three categories the camera is registered in by
  default. Whether a program asks, and then refreshes its list, is its choice.

Not known: whether Windows sends that notification for a virtual camera, and
what Discord does with it. No camera was created for this work.

## Decision

- At each launch, when the component is installed and this account may use it,
  Open Record puts the camera in Windows' list under its saved name, off:
  created or found again, started, then released. Applications get the Open
  Record picture from the camera source.
- It is done at each launch, not once: a camera Windows lost comes back.
- It runs on a thread of its own that neither the window nor the exit waits for.
  A failure is a line in the log; turning the camera on tries again.
- Only a launch with the user's own settings does it. Not a safe start, nor one
  whose saved preferences could not be opened, nor one with `OPENRECORD_CONFIG_DIR`
  set, as the measurements have: the list belongs to the account, and the camera
  would lose the name the user gave it.
- Nothing is listed without the component. Removing it in Settings takes the
  camera out, and the next launches leave it out.
- Renaming lists the camera under its new name in every case. Permission refused
  for the removal lists it again.
- Where Windows refuses to keep a camera, none is listed: one for the session
  would leave at once.

## Consequences

- Who kept the camera in the installer sees it in other applications without
  having turned it on. An application that takes the first camera it finds, on a
  computer without another, shows the Open Record picture. To take it out,
  remove its component.
- An application already open the very first time the camera appears, or when it
  is renamed, may still have to be started again.
- After an installation the camera is there once Open Record has opened, not
  before. Each account of the PC lists its own.
- A component from before ADR-0412 shows its grey bar while the camera is off,
  until it is installed again.
- Nothing changes on Linux, where the device belongs to v4l2loopback.

## Alternatives considered

- **Telling the other programs ourselves** with a `WM_DEVICECHANGE` message.
  Windows tells of its devices; a false message would not reach the programs that
  do not listen, and would hide the real cause.
- **Listing it from the installer.** The installer does not read the name the
  user gave the camera, and the installed app does it at its first launch.
- **A switch in Settings.** The component is that switch already.

## Verification

- Tests over a fake Media Foundation and a fake registry: listed before any
  start and still off, the name remembered for the removal, the same camera at
  the next start, another name in place of the former one, nothing without the
  component, for another account or before Windows 11, nothing remembered when
  Windows refuses; the program is not composed for a camera that is only listed;
  removed, it stays out; which launches list it.
- Not verified: everything with a real camera, and whether finding the camera
  again at a launch disturbs a program that shows it at that moment.

## Steps to try it

Use the new version only: 0.8.3-alpha.3 makes a camera of the other kind. From
the sources, `cargo build -p openrecord-desktop`, then
`cargo run -p xtask -- camera-source`. Do step 1 first: the camera appears for the
first time only once.

1. With the component installed and Open Record closed, open Discord, a browser
   page that lists cameras and the Windows Camera app. Open the new version of
   Open Record without turning the camera on. Look at the list of each program,
   without closing it: this is the first appearance, which may need a restart of
   the program.
2. Close these programs and open them again, the camera still off. It is in each
   list and shows the Open Record picture, or a grey bar if the component was
   installed by 0.8.3-alpha.3. Turn it on: the scene replaces it without a
   restart. To update the component, remove it in Settings, then press Virtual
   camera.
3. Restart Windows and do not open Open Record. Open Discord: the camera is
   listed. Then open Open Record while Discord shows the camera: its picture does
   not stop.
4. Check that Windows does not say that a camera is in use when Open Record
   opens.
5. Settings > Virtual camera > Remove the camera component. Close and open Open
   Record: the camera stays out of the lists.

## References

- [IMFVirtualCamera::Start](https://learn.microsoft.com/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-imfvirtualcamera-start),
  [MFCreateVirtualCamera](https://learn.microsoft.com/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-mfcreatevirtualcamera)
  and [MFVirtualCameraLifetime](https://learn.microsoft.com/windows/win32/api/mfvirtualcamera/ne-mfvirtualcamera-mfvirtualcameralifetime).
- [Handling Video Device Loss](https://learn.microsoft.com/windows/win32/medfound/handling-video-device-loss),
  for the notifications of capture devices.
- [Chromium, `system_message_window_win.cc`](https://chromium.googlesource.com/chromium/src/+/main/media/device_monitors/system_message_window_win.cc).
