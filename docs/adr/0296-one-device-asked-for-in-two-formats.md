# ADR-0296: One device asked for in two formats

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.4 and 5.2a; ADR-0271 (camera and capture card
  sessions, whose defect this closes), ADR-0164 (a source's mode choice),
  ADR-0197 (source statuses and Reconnect), ADR-0201 and ADR-0285 (audio
  device periods and buffer sizes).
- **Code:** `crates/application/src/services/video_devices/holders.rs`,
  `feed.rs` and `feeds.rs`, `ports/program.rs` (`other_formats`),
  `ports/source_status.rs` (`OtherFormat`),
  `crates/ui/src/views/production/scenes/source_status.rs`,
  `apps/desktop/src/preview_media/devices.rs`,
  `crates/audio/src/device_settings/shared.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0271 runs one capture session per device and format. Two sources, or
two views during a change of format, may ask for one camera in two formats:
two sessions, so the device was opened twice. The second open was refused,
and its view said "Another application is using the camera or capture
card", which was false, and showed nothing for good after five tries. A
driver may also give the device to the last one that opens it: a preview
could then take the camera from the recorded program.

Which format should win when two are asked for is the owner's decision. It
is not taken here, and nothing below depends on it. The owner took it on
2026-12-22: the format on air wins (ADR-0314, decision 4).

## Decision

### 1. A session holds its device before it opens it

`Holders` keeps, per device, the session that holds it. A session asks for
the device before it opens it, and only the holder may. The first to ask
holds it until its last view goes, whatever happens to the device in
between: a camera unplugged and plugged back returns to the same session.
So a running session never loses its device to another view, the program's
to a preview included. This is what happened before for a device that
refuses a second open; it is now so for every device.

A holder that no view on air shows also passes its device to a session on
air that wants another format (ADR-0314). Two more exceptions keep a device
usable:

- a session that stopped trying (five failed opens, a privacy refusal)
  yields to one in another format that has not tried yet, and does not ask
  for the device back on its own, on air or not: a format the device refuses
  would interrupt the picture at every round. A new view of it, as the next
  recording opens, asks again;
- a holder without views is waited for until it closed the device, at most
  three seconds, as before.

Reconnect closes a source and opens it again at once. The new session asks
for the device as it is created, not on its thread, and a session that was
waiting leaves the device alone for a quarter of a second after the holder
ended. A source that reconnects gets its own device back.

### 2. The other view is lent the running picture

A session that does not hold the device publishes who does. Its views read
the holder's pictures, or its problem in words, without keeping it alive.
When the holder ends, the session opens the device in its own format; the
last picture stays meanwhile, for at most three seconds, instead of going
off the air.

The picture lent has the size of the running format. An item placed for
another size is drawn at that size until its own format runs.

### 3. The status says so, and in which format

`SourceStatus::OtherFormat` is a source that is drawn, in a format Open
Record already runs the device in for someone else: "Open Record already
uses this device in 1920×1080, 30 fps. This source shows that picture
meanwhile." The source tree and the inspector show it, in English and
French. Nothing is said when the source would run in that format anyway,
as Automatic does beside the same mode chosen by hand. "Another
application" is no longer said for a device a session of ours holds, but
for one that took more than three seconds to close it. The log gives the format, never the device.

### 4. The settings read the modes from the running session

`VideoDeviceFeeds` is the catalog the app gives the source's menu. A device
that runs answers with the modes its session read, so opening the Format
menu neither activates the device a second time nor says that another
application uses it.

### 5. Capture cards and audio devices

- **Capture cards** are the same device class as cameras (ADR-0108) and go
  through the same sessions: all of the above holds for them.
- **An audio device** is opened in shared mode, one stream per input, always
  in the device's own mix format. Two inputs of one device both run, and
  neither can take it from the other. What differs is the buffer size: the
  device keeps one short period at a time, so the second size is refused
  and that stream runs at the device's default (ADR-0201). Settings > Audio
  gave the chosen size as the one in use. It now adds the size the stream
  runs at, and the one the other input holds the device at.

## Consequences

- The camera of the program cannot be taken by a preview, and a preview
  shows it instead of nothing.
- A view in another format keeps the first format for as long as the first
  view stays. That was the open question for the owner: the program, the
  largest format, or the first one. The program's wins since ADR-0314, also
  over a preview that came first.
- `ProgramPreview` gains `other_formats`, with an empty default.

## Evidence

- `video_devices::feeds::one_device_tests`: the running picture and its
  format in the second view, one open, the first one undisturbed; its own
  format once the first goes; Reconnect and a replug return the device to
  the session that had it; a session that gave up yields; another
  application is still named for both; the same format asked in two ways;
  the modes read without a second open.
- `video_devices::feed::tests`: the picture kept during a handover, and
  dropped after three seconds.
- `program_preview::tests::devices` and the source tree's tests: both
  sources drawn, the status and its words in both languages.
- `apps/desktop/src/preview_media/one_camera_tests.rs`: the app's program
  canvas and preview over a camera that the last one to open it would
  take; every program frame shows the camera while the preview says which
  format runs, and the preview gets its own when the program ends.
- `device_settings::tests` in `openrecord-audio` and the Audio page's
  tests: two inputs of one device at two sizes.

Nothing was run on a real camera, capture card or audio device.

## Options considered

- **Open the device in the format of the program when it starts.** That is
  the rule the owner chose afterwards (ADR-0314).
- **Two opens where the driver allows it.** Windows does not say in advance
  whether the second open is refused, shared or takes the device.
- **Convert the running picture to the size asked for.** It would hide which
  format runs, at the cost of a scaling per frame.
