# ADR-0164: Video device source settings and polled hotplug

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4 (camera and capture card enumeration,
  format negotiation, hotplug and reconnect), 5.2a (the video device
  source kind); ADR-0026 (source kinds), ADR-0028 (source settings in the
  item menu), ADR-0108 (the device catalog port, mode negotiation and the
  reconnect link this builds on).
- **Code:** `crates/application/src/services/video_devices/picker.rs`
  (choices and their resolution), `.../video_devices/watch.rs` (polling),
  `.../video_devices/link.rs` (stable sessions),
  `crates/application/src/ports/video_devices.rs` (`NoVideoDevices`),
  `crates/ui/src/views/production/scenes/device_settings.rs` (the menu),
  the `video_device` kind of the scenes file.
- **Supersedes / superseded by:** none.

## Context

ADR-0108 gave a `VideoDeviceCatalog` port, mode negotiation and a link
that follows a device across unplug and replug, but a video device
source still said "Not available yet." in its menu: nothing listed the
devices for the user, nothing chose or kept a mode, and the link was not
driven by anything. Its known limit was also open: a device that opens
and loses its session at once was retried without bound.

A webcam lists dozens of modes: every size at several frame rates, often
twice (raw and Motion JPEG), sometimes with an H.264 stream. Offering
every one of them is a wall of near-duplicates, and the pixel format is
not something most users can judge.

## Decision

### 1. The source keeps a size and a frame rate, never a format

`SourceKind::VideoDevice` gains `mode: Option<VideoModeChoice>` (width,
height, frame rate). `None` is Automatic: ADR-0108's default request,
near 1920×1080 at near 30 frames per second. A choice is resolved by
`resolve_mode` as near its size and near its rate with the best format,
so the pixel format is always negotiated, and a device that no longer
offers the choice (another device in its port, a new driver) still opens
in the closest mode, flagged so the menu says so. The domain checks the
size (1 to 16384 pixels) and the rate (valid, at most 1000 frames per
second). The scenes file gains `mode` (`null` or `{ "width", "height",
"fps_num", "fps_den" }`) in a new version whose migration writes `null`.

### 2. The menu

A video device source's menu lists the devices from `devices()` (no
device activated), the one in use marked, with the captions of the
display and window lists: looking, none found, and "The chosen device is
not connected." when it is gone. When the chosen device is listed, a
Format section offers Automatic and one entry per distinct size and
frame rate in a readable format (`mode_choices`: largest area first, then
the wider, then the faster; 12 at most plus the one in use, with a count
of the rest), and a caption says what the source runs in, format
included. Choosing another device resets the choice to Automatic.

`modes()` activates the device, so the menu reads them for the chosen
device only, once per device while the rail lives, and again after a
failed read; never for every listed device. Failures are shown as one
sentence without user content (not supported, not connected, privacy
settings, busy, could not be read).

The views reach the catalog through `UiServices::video_devices`, which
defaults to `NoVideoDevices` (every call answers "not supported"). The
composition root is to wire the Media Foundation catalog on Windows; that
line in `apps/desktop/src/main.rs` is pending, so until then the menu
says cameras are not supported.

### 3. Polled hotplug

`VideoDeviceWatch::poll` lists the devices and diffs them with the
previous successful poll (the first poll is the baseline; a failed poll
keeps the last list). `follow_poll` feeds a poll's events and list to a
link, carries out the mode reads the link asks for through the catalog
(at most 4 per poll), and returns only the session actions (close, open)
for the session owner. A notification source can replace the poll later
and produce the same events.

### 4. A session counts as a success once it is stable

`on_opened` no longer resets the failure count. The session owner calls
`on_session_stable` after the session's first frames; a session lost
before that counts as a failed attempt, bounded like failed opens. Losing
the device itself (a `Removed` event or a poll without it) is never
counted. This closes ADR-0108's known limit.

## Options considered

- **Save the exact mode, format included.** Rejected: a format the user
  cannot judge would be saved, and a device that changes its list would
  refuse the source instead of opening in the closest mode.
- **List every mode.** Rejected: dozens of near-duplicate lines.
- **Read every device's modes when the menu opens.** Rejected: it would
  activate every camera each time.
- **A method on `CaptureTargets`.** Rejected: that port is frozen and
  used by the UI; the catalog port already exists.

## Consequences

- Once the composition root wires the Media Foundation catalog (pending
  in `main.rs`), a video device source can be given a device and a size
  and rate in the app, and says when its device is gone. Until then its
  menu says cameras and capture cards are not supported.
- The menu compares device keys exactly, like the reconnect link, while
  the Media Foundation catalog matches symbolic links without regard to
  ASCII case: a replug that changed the link's case would read as another
  device.
- Not done: the camera capture session and its frames (so nothing is
  drawn yet), the session owner calling the link and the watch, a
  notification source, Motion JPEG decoding, V4L2 and AVFoundation.
- Tested with fakes only: no camera was listed or opened. The Media
  Foundation catalog behind the menu has still never run.

## Owner test plan

Once `main.rs` wires the Media Foundation catalog (opening the menu of a
source with a chosen device then activates the real camera for the first
time):

1. With a webcam plugged in, add a Video device source and open its
   menu: the webcam is listed; choose it, open the menu again: the Format
   section lists its sizes and rates and says what Automatic runs in.
2. Choose 1280×720 at 30 fps, save, restart: the choice is kept.
3. Unplug the webcam and open the menu: "The chosen device is not
   connected." and no Format section.
