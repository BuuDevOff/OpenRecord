# ADR-0412: The virtual camera shows the Open Record picture

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.5 and 7.9g; ADR-0016 (the virtual camera),
  ADR-0033 (the Linux device), ADR-0180 (its feed), ADR-0411 (an empty scene
  is black).
- **Code:** `crates/virtual-camera/src/shared/placeholder.rs`, `feed.rs` and
  `standby.bin`; `crates/virtual-camera/src/windows/mod.rs` (`RingSink`);
  `crates/virtual-camera/src/loopback.rs`; `tools/virtual-camera/standby.py`.

## Context

The shared memory of the Windows camera outlives the application that
watches it and, while one watches, Open Record itself. Its last frame stayed
there: an application that opened the camera saw the last picture of the
previous use until the first new frame, which may take seconds. On Linux a
program that opened the camera waited without a picture. When there was
nothing to show at all, the camera was dark grey with a bar.

## Decision

- One picture stands for "no program picture yet": the logo over the name on
  a dark frame. It is drawn once by `tools/virtual-camera/standby.py`, kept
  as 204 000 bytes of Y'CbCr compiled into both the app and the camera
  source, and made smaller for the smaller formats. The source runs inside a
  Windows service: it reads no file for it and gains no dependency.
- **The app** publishes that picture before it says that it runs, and each
  time the application that watched the camera leaves, so the next one finds
  it. Program frames are published only while an application watches.
- **The camera source** ignores a frame made before it started to show the
  picture, and shows the picture at once when the app says it stops. An app
  that only falls silent keeps its last frame for two seconds, as before.
- On Linux the app writes the picture when the camera starts, again every
  tenth of a second until the first program picture, and once when the camera
  stops.
- A canvas made again while an application watches keeps its last picture
  meanwhile, instead of flashing the logo.

The app and the source fix the stale picture each on its own, so an app that
is updated before its camera source shows it no more either.

## Consequences

- The source of an older installation still shows the grey bar while the app
  is closed, until the camera is installed again.
- On Linux the picture is written at 1920 x 1080 before the size of the
  program is known. Whether every version of v4l2loopback then accepts
  another size is not tried on a real device; when it refuses, the program is
  fitted into that size.
- The camera still leaves the system's list when Open Record closes on
  Windows. Keeping it there is a decision of its own.
