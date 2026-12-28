# ADR-0415: The virtual camera stays listed while Open Record is closed

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.5 and 7.9; ADR-0016 (the virtual camera; this
  replaces its choice of a session lifetime), ADR-0033 (its installation),
  ADR-0371 (the installer), ADR-0412 (the Open Record picture).
- **Code:** `crates/virtual-camera/src/windows/` (`session.rs`, `mod.rs`,
  `registry.rs`); `VirtualCameraPort::forget`;
  `crates/application/src/services/virtual_camera.rs`;
  `apps/setup/src/start.rs`.

## Context

On Windows the camera left the system's list when Open Record stopped it or
closed. An application that had it selected lost it and often fell back to
another camera. Other recording programs keep theirs listed and show a
picture of their own instead.

ADR-0016 set the `System` lifetime aside because Microsoft documents it as
reserved to administrators. Tried on the owner's PC on 2026-12-28, with the
component installed and without administrator rights, a `System` camera with
`CurrentUser` access:

- is created and started;
- stays listed for other programs after its own ended, and gives them
  pictures (19 were read, 1920 x 1080);
- is found again, not doubled, when it is created with the same values;
- stays listed after `Shutdown`, leaves the list after `Stop`, and is gone
  after `Remove`.

## Decision

- The camera is created with the `System` lifetime for the current user.
  Stopping it, or closing Open Record, only releases it: applications then
  get the Open Record picture from the camera source (ADR-0412).
- It appears the first time it is started, not when its component is
  installed.
- Windows finds a camera again by its values, its name among them. The names
  in use are kept in the account's registry, in `KeptCameras` under
  `HKCU\SOFTWARE\OpenRecord\VirtualCamera`, written before the camera is
  created. The uninstaller reads them there without the app's settings.
- `VirtualCameraPort::forget` stops the camera and removes every one of
  them. Renaming calls it, then lists the camera under its new name.
  Removing the component calls it first; when Windows gets no permission,
  the camera is listed again, off. A name that could not be removed is tried
  again at the next start.
- The uninstaller, and an installation without the camera, remove the
  account's cameras before the step with administrator rights: that step may
  run as another account, whose cameras are others.
- Where Windows refuses to keep a camera, it is created for the session, as
  before.

## Consequences

- To take the camera out of the list, remove its component in Settings >
  Virtual camera.
- Another account of the same PC that started the camera keeps its entry
  after an uninstall, without a picture.
- Permission refused to the installer leaves the camera out of the list until
  it is started again.
- On Linux the device belongs to v4l2loopback: it stays there, but no program
  writes to it once Open Record has closed, so it has no picture.
- An older camera source shows its grey bar while the app is closed, until
  the camera is installed again.
- Not tried yet: the list after a restart of Windows, the app itself doing
  all this, and an uninstall. The trial was a small program using the same
  calls.
