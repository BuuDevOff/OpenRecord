# ADR-0108: Video device enumeration, mode negotiation and reconnect

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4 (camera and capture card enumeration,
  format negotiation, hotplug and reconnect), 5.2a (the video device
  source kind); ADR-0006 (capture abstraction), ADR-0019 (audio device
  ports, whose endpoint resolution this mirrors), ADR-0026 (source kinds:
  webcams and capture cards are one `VideoDevice` kind).
- **Code:** `crates/application/src/ports/video_devices.rs` (new port),
  `crates/application/src/services/video_devices.rs` and
  `crates/application/src/services/video_devices/` (negotiation, list
  diff, reconnect link), `crates/capture/src/windows/video_devices.rs`
  (Media Foundation catalog), `crates/capture/tests/mf_video_devices_live.rs`
  (ignored live tests).
- **Supersedes / superseded by:** none.

## Context

A video device source (ADR-0026) holds an opaque `CaptureTarget` key, but
nothing lists webcams or capture cards, chooses one of their modes, or
follows a device that is unplugged and plugged back. Webcams and capture
cards are the same device class in Media Foundation, V4L2 and
AVFoundation, so one design covers both.

Two facts of Media Foundation shape the port:

- `MFEnumDeviceSources` returns activation objects whose attributes give
  the friendly name and the symbolic link without touching the device.
- The modes (media types) of a device can only be read from its media
  source, which means activating the device. No stream has to be started,
  but Windows may count the activation as camera access in its privacy
  settings.

The capture port of ADR-0006 (`VideoCapturePort`) describes sources with
one native size and frame rate and opens sessions; it has no place for a
mode list and must not change for this.

## Decision

### 1. A separate, additive port

`ports/video_devices.rs` adds `VideoDeviceCatalog` with two calls:

- `devices()` lists `VideoDeviceInfo { id, name }` from attributes only.
  It never activates a device, so it may be polled to notice hotplug.
- `modes(id)` lists the device's `VideoDeviceMode`s (width, height,
  `FrameRate`, `DevicePixelFormat`) in the backend's order. It may create
  the device's source but never starts a stream.

`VideoDeviceId` is the stable id: on Windows the symbolic link, which
survives an unplug and replug into the same port. A USB device without a
serial number can get another id on another port; it is then another
device. `VideoDeviceError` names the cases the caller acts on: not
supported, not found, access denied (privacy settings), busy (another
application), and a backend failure without user content.

`DevicePixelFormat` is separate from `media_core::PixelFormat`: devices
deliver packed 4:2:2, RGB24, Motion JPEG and their own H.264, which the
pipeline formats do not include. Each format has a preference rank: NV12,
YUY2, UYVY, I420, P010, RGB32, RGB24, then Motion JPEG. H.264 from the
device and unknown formats have none.

### 2. Mode negotiation as pure logic

`negotiate_mode(modes, request)` takes a `ModeRequest` (size: largest,
near or exact; frame rate: highest, near or exact; format: best,
preferred or exact; priority: size or frame rate) and returns the chosen
mode with its index and whether size, rate and format match, or a
`NegotiationError` whose message is a sentence for the user.

1. Modes with a zero size or an invalid rate are ignored; none left is
   "The device lists no video modes."
2. An exact format, then an exact size, then an exact rate filter the
   modes; the first filter that leaves nothing is the refusal. Without an
   exact format, formats without a rank are dropped unless preferred by
   name; none left is "The device only offers formats Open Record cannot
   read."
3. The rest are ranked by size and rate in the priority's order, then by
   format. A near size prefers modes that cover it, then the same aspect
   ratio (within 1 %), then the smallest; failing that the largest below.
   A near rate prefers rates that reach it (0.2 % below counts, so 29.97
   reaches 30), the closest first; failing that the highest below. An
   exact rate is compared as a fraction. Ties keep the device's order.

The default request is near 1920×1080 at near 30 frames per second, best
format, size first. On a typical webcam it takes Motion JPEG 1080p30 over
YUY2 1080p5: the rate is ranked before the format.

### 3. Hotplug and reconnect as a state machine

`diff_device_lists(before, after)` turns two polls into `Removed` then
`Added` events, by id.

`VideoDeviceLink` follows one chosen device without I/O or timers. Its
states are idle, opening, active, lost and stopped; each call returns the
action to carry out (nothing, close, read modes, open).

- The device is followed by its id only. A device with the same name is
  never taken in its place.
- When the device goes (an event, a poll, or the session reporting it
  lost), the session is closed and the link waits.
- When the device is back, the link asks for its modes and reopens it in
  the mode it last ran in when that mode is still offered, otherwise in a
  mode negotiated again from the original request, flagged as changed so
  the user can be told.
- Failed opens (and failed mode reads) count; after a bound (5 by
  default) the link stops. The caller's poll interval paces the tries. A
  privacy refusal stops at once. A stopped link starts again on the
  user's retry, or on a replug unless it stopped on a privacy refusal. A
  replug is an `Added` event, from a notification or from
  `diff_device_lists` over two polls; a poll that merely still lists the
  device does not restart a stopped link.

### 4. The Media Foundation catalog

`MediaFoundationVideoDevices` joins the process MTA and starts Media
Foundation (lite) for each call. `devices()` filters
`MFEnumDeviceSources` to video capture sources and reads the friendly
name and symbolic link. `modes(id)` finds the activation object by its
symbolic link, activates the `IMFMediaSource`, reads the native media
types of every stream descriptor (FOURCC subtype, `MF_MT_FRAME_SIZE`,
`MF_MT_FRAME_RATE`), drops duplicates, and shuts the source down.
HRESULTs map to the port errors: `E_ACCESSDENIED` to access denied,
`MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED` to busy, device removed, not
connected, file not found and `MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED`
to not found. Names and ids are never logged or put in errors.

## Options considered

- **Extend `VideoCapturePort` with modes.** Rejected: `ports/capture.rs`
  items are used by other adapters, and a mode list does not fit its
  one-size descriptor.
- **List modes during `devices()`.** Rejected: it would activate every
  device on every poll.
- **Reconnect by a unique friendly name as a fallback, as audio
  endpoints do (ADR-0019).** Not taken for now: two identical webcams are
  common, and taking the wrong camera on air is worse than waiting. It
  can be added later with a flag the user confirms.
- **Hotplug through `CM_Register_Notification` or `IMFDeviceWatcher`
  rather than polling.** Left for the capture session work: the link
  accepts events and polls alike, so a notification source can be added
  without changing it.

## Consequences

- The application can list cameras and capture cards, choose a mode and
  follow a replug with pure, tested logic.
- Not done: opening a camera session and delivering frames, a hotplug
  notification source, wiring into the source picker and the program
  pipeline, Motion JPEG decoding, and V4L2 and AVFoundation catalogs.
- The Media Foundation catalog has unit tests for its pure parts only
  (subtype mapping, unpacking, error mapping). Its live tests are ignored
  and have not been run: no device was listed or activated, and that the
  symbolic link survives a replug is not verified on hardware. The
  catalog matches symbolic links without regard to ASCII case.
- Known limits: a successful open resets the failure count, so a device
  that opens and then loses its session at once is retried without
  bound; modes from several streams of one device are merged without
  their stream index, which the session work will need as an additive
  field.

## Owner test plan

1. With a webcam plugged in, run
   `cargo test -p openrecord-capture --test mf_video_devices_live -- --ignored lists_video_devices`:
   the count printed matches the cameras in Device Manager.
2. Run the second ignored test: the modes printed match the camera's
   documented modes, and the default request names one; Windows' privacy
   page may list the test binary as having used the camera.
3. With camera access off in Settings, the second test prints that access
   is off instead of failing.
