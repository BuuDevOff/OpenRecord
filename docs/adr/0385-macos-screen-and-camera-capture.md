# ADR-0385: macOS captures with ScreenCaptureKit and AVFoundation

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0006 (capture abstraction), ADR-0007 (timestamps),
  ADR-0107 (regions), ADR-0140 (finding a window again), ADR-0167 (what the
  system offers), ADR-0359 (the pace asked of a display). `TASK.md` 4.3, 4.4
  and 4.5c.
- **Code:** `crates/capture/src/macos/`.
- **Supersedes / superseded by:** none.

## Context

The capture crate had an empty stub for macOS. The ports it must answer
exist and are used on Windows: displays, windows, regions of them, cameras
and capture cards, and what the system offers. macOS adds permissions: one to
record the screen, one for the camera, each asked for once by the system.

## Decision

1. **Apple's frameworks through the `objc2` crates**, 0.6 and 0.3, with only
   the features used. They are MIT, or Zlib/Apache-2.0/MIT, and `objc2` 0.6
   was already in `Cargo.lock`. No C or Swift is compiled.
2. **macOS 13 is the oldest version meant to run it.** ScreenCaptureKit is
   linked, so nothing older than 12.3 could start the app; 13 is the first
   with the System Settings our sentences name. Nothing newer than 13 is
   meant to be linked, by the availability Apple documents: the type of external cameras, renamed in macOS 14, is looked up
   when it is needed, and what 14 adds is used where the system has it.
3. **Listing never prompts.** Displays and windows are listed by Core
   Graphics. Without the permission macOS hides the titles: a window then has
   its application's name, so that it can still be chosen, which leads to the
   prompt. A display is known by the UUID macOS keeps for it.
4. **Opening a source asks for the permission**, once per run. Core Graphics
   does not say whether the user was ever asked, so a missing permission
   reads "not determined" until this process has asked, and "denied" after.
   The first opening fails even when the user says yes: macOS may count it
   only once the app is opened again, and the sentence says so.
5. **Frames are BGRA on the CPU**, tightly packed, in sRGB, which the
   compositor takes as they are. Each is copied on ScreenCaptureKit's queue
   and its buffer given back at once; a full queue drops the new frame. Only
   the part of the buffer macOS says holds the content is kept.
6. **The time of a frame is its own**, moved from the host clock to the media
   clock by an offset read when the source is opened. For the screen it is
   the moment the display shows the picture, up to 27 ms after macOS handed it
   over on the machines below. It is kept, because it is regular; the capture
   delays the app measures read shorter by as much.
7. **The shortest wait asked for ends half a refresh early**, so that a
   display whose rate is not a multiple of the one asked for is not captured
   slower than asked (as ADR-0359).
8. **A thread follows the source's size** ten times a second for a window and
   four for a display, gives the stream the new one, and says that the source
   is gone. An end of the stream that macOS reports says the same, once in
   all, including when the user stops the capture from the menu bar: it is not started again behind
   their back.
9. **Cameras and capture cards** are listed with their modes without a
   permission. Opening one asks, waits 15 seconds for the answer, sets the
   format and the rate chosen, and asks for BGRA. In a bundle whose
   `Info.plist` does not say why the camera is used, macOS would end the app:
   it is then not asked, and the device does not open.
10. **Errors carry codes**, never the system's words, which may name a window
    or a device.

## Consequences

- The bundle needs `LSMinimumSystemVersion` 13.0,
  `NSCameraUsageDescription` and `NSScreenCaptureUsageDescription`, and for
  the sound `NSMicrophoneUsageDescription` and
  `NSAudioCaptureUsageDescription`. `tools/release` writes none of them yet.
  Apple's overview of ScreenCaptureKit asks for the screen's key; which
  versions read it, and what they do without it, is not documented there and
  was not tried in a bundle.
- With an ad-hoc signature macOS ties a permission to the exact build: it may
  ask again after each update, until the app has a Developer ID.
- Every frame crosses to the CPU and back to the GPU. Keeping the
  `IOSurface` on the GPU would avoid it, and is left for later.
- `ScreenCaptureFacts` names only the two ways of Windows. The answers for
  macOS are methods of `MacOsCaptureCapabilities` until the port has a place
  for them.
- Wide gamut and HDR displays are converted to sRGB.

## Alternatives considered

- **The system's own picker (`SCContentSharingPicker`):** no permission to
  give, but macOS 14 only, and a source could not be found again at the next
  launch.
- **`CGDisplayStream` and `CGWindowListCreateImage`:** deprecated by Apple.
- **The `screencapturekit` crate:** builds a Swift bridge, for one of the
  frameworks needed here.
- **NV12 frames:** half the memory, but the compositor's CPU path takes RGB.

## Verification

On GitHub's hosted Macs, which allow recording the screen: macOS 26.7.3 and
15.8.3 on Apple silicon (a display of 1024 x 768), and 15.8.3 on Intel (1920 x
1080), each with one virtual display at scale 1. On all three:

- the display is listed, and captured in its own size with rising times on
  the media clock; a region of it is captured in the region's size;
- a window of another process is captured without shadow, followed when it
  grows and when it shrinks, and its closing is reported;
- the session and the output of the cameras give pictures of the size asked
  for, with the screen as their input: these machines have no camera, and
  their camera permission was never asked for.

Not verified: a real camera or capture card, both prompts and what follows a
refusal, a Retina display, several displays, one unplugged during a capture,
a capture stopped from the menu bar, and macOS 13 and 14 (GitHub no longer
has a machine with either).
