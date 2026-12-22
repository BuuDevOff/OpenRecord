# ADR-0271: Camera and capture card capture sessions

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4 (cameras and capture cards: capture,
  hotplug and reconnect), 5.2a (the video device source kind);
  ADR-0108 (the device catalog port, mode negotiation and the reconnect
  link), ADR-0164 (the source's mode choice and polled hotplug),
  ADR-0193 (video files read through Media Foundation, whose conversion
  this reuses), ADR-0194 (captures shared by the studio's views),
  ADR-0197 (source statuses and Reconnect).
- **Code:** `crates/application/src/ports/video_devices/capture.rs`
  (the port), `crates/application/src/services/video_devices/feeds.rs`
  (the shared sessions),
  `crates/application/src/services/scene_sources/inputs/device.rs` (the
  scene input), `crates/capture/src/windows/device_capture.rs` (Media
  Foundation), `apps/desktop/src/preview_media/devices.rs` (the app's one
  table of sessions).
- **Supersedes / superseded by:** none.

## Context

A video device source could be added, its device chosen from the list
Media Foundation gives and its mode saved (ADR-0164), but nothing
captured it: the scene inputs answered "Video devices are not available
yet." ADR-0108's link, which follows a device through unplug and replug,
was not driven by any session.

A camera is one device for the whole system. The app draws a scene in
several places at once, each with its own scene inputs: the Production
preview, the studio's Program view, the recorded and streamed program,
and the virtual camera. Display captures open once per view, which
Windows allows; a camera may refuse a second open, or be held by another
application.

## Decision

### 1. An additive port opens one device in one mode

`ports::video_devices::capture` adds `VideoDeviceCapture::open(id,
mode)`, which returns a `VideoDeviceStream`; `next_frame` blocks until
the device's next picture and returns it as BGRA or RGBA on the CPU, the
form the compositor takes from every source. `Ok(None)` is a gap in the
stream. Errors reuse `VideoDeviceError`: `NotFound` for an unplugged
device, `Busy` for one held by another application, `AccessDenied` for
the privacy settings. `NoVideoDeviceCapture` refuses every open. The
existing catalog port is unchanged.

### 2. One session per device and mode, shared by every view

(Amended by ADR-0296 and ADR-0314: one session has the device at a time.
When two views ask for it in two formats, the format on air wins and the
other view shows that picture until a transition changes what is on air.)

`VideoDeviceFeeds` keeps a table of sessions keyed by device id and mode
choice. A view subscribes and gets a `DeviceFeed` that hands the latest
frame, or the problem in words; the first subscriber starts the session
on a thread of its own, the last one to go stops it. A new session waits
(at most three seconds) for the ended sessions of the same device, in
whatever mode, to let the device go, so Reconnect, which closes an input
and opens it again at once, or a change of format never meets the app's
own session as "another application". Nothing runs before a subscription.

Each session drives a `VideoDeviceLink` from a `VideoDeviceWatch` polled
every second while it has no stream: it negotiates the mode from the
source's choice, opens the device, counts the open as a success after
the first frame, waits for an unplugged device to come back and reopens
it in its last mode. A new subscriber to a session that stopped trying
makes it try again, which is how Reconnect reaches it.

A device can also stop sending without an error: a stalled driver, or a
capture card whose signal is cut. `next_frame` therefore gives `Ok(None)`
after a fraction of a second without a picture, and a session that got
none for five seconds (ten for the first one) closes the device, says it
stopped and opens it again on the next poll, for as long as something
shows it: such a stop is not a failed open, so it is not counted.

### 3. Problems are said in words and read as statuses

`DeviceProblem` names why a source shows nothing: not connected, used by
another application, camera access turned off in the privacy settings,
no usable format, several failed opens, a stream that stopped and is
being opened again, or a failure to open. The scene inputs report its
sentence like any other source that is not drawn; the source statuses
read "not connected" as `AwaitingDevice` and the others as `Lost`, so
the source tree offers Reconnect. A problem clears the last frame: a
stale picture is never drawn.

### 4. Media Foundation's source reader on Windows

`MediaFoundationVideoCapture` finds the device by its symbolic link,
activates its media source, sets the chosen native media type on the
video stream's handler, and reads it with a synchronous
`IMFSourceReader` created from that source, with video processing on.
It asks for NV12, else RGB32 from the reader's converter (YUY2, UYVY and
decoded Motion JPEG), and converts each picture to BGRA with the video
file reader's conversion. The reader is read on a thread of its own, so a
read the driver never answers holds neither the session nor the device:
the media source is shut down from the session's thread. Preempted,
failed-to-start-streaming, locked and sharing-violation errors are
`Busy`; device-invalidated and removed are `NotFound`. The media source is shut down when the stream drops.
Names and symbolic links are never logged.

### 5. One table in the app, built on first use

The desktop app keeps one `VideoDeviceFeeds` for the process, built on
first use over the Media Foundation catalog and capture, and gives it to
the previews (and, as the program canvas takes it, to the recorded
program and the virtual camera). Building it lists and opens nothing.

## Consequences

- A camera or capture card in a scene shows in the preview and the
  studio's Program view; an unplug shows "not connected" and the picture
  comes back on replug.
- A device held by another application says so, is retried five times,
  then waits for Reconnect or a replug.
- Each frame is converted to BGRA on the CPU, as video files are; a
  1080p camera costs a conversion per frame on the session thread. A GPU
  path (NV12 textures to the compositor) is left for later.
- The session reads frames on a blocking call: when the last view goes,
  the device is let go after the read in progress, within a frame
  interval for a working camera.

## Verification and limits

- Unit tests over a fake catalog and capture with synthetic frames: the
  negotiated and chosen modes, one session shared by two views and
  closed with the last, a new session waiting for the previous one,
  unplug and replug, a busy device retried then left, a privacy refusal
  never retried, a device plugged in later, a device without a usable
  format, a stream that fails, the sentences and the statuses; the scene
  inputs and the program preview drawing a camera from its session.
- Synthetic buffers laid out as a camera's samples (NV12 with a padded
  pitch, RGB32 stored bottom-up) convert to BGRA; error codes map to
  port errors.
- A composition test shows the app's table runs no session while no
  preview runs, and that a camera source reaches it.
- Not run: no real camera or capture card was opened. The owner can run
  `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`,
  which streams from the first device through a shared session. Linux
  and macOS have no camera capture yet.
