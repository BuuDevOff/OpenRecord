# ADR-0180: Feeding the virtual camera from the program

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.9g ("Feed the virtual camera from the program
  output once the scene compositor is wired"). Code in
  `crates/application/src/ports/virtual_camera.rs`
  (`CameraFeedFormat`, `VirtualCameraPort::feed_format`),
  `crates/application/src/services/virtual_camera/feed.rs`
  (`CameraFeed`, `FeedStatus`, `FedVirtualCamera`, `CameraCanvas`),
  `crates/virtual-camera/src/windows/mod.rs` (`feed_format` read from
  the frame ring) and `apps/desktop/src/recording/windows/camera.rs`
  (`fed_camera`, the canvases on Direct3D 11 with one readback). Tests
  in `crates/application/src/services/virtual_camera/feed/tests.rs`,
  `crates/virtual-camera/src/windows/tests.rs`
  (`the_program_feed_reaches_the_ring_at_the_format_the_reader_asked_for`)
  and `apps/desktop/src/recording/windows/camera.rs`. Builds on
  [ADR-0016](0016-virtual-camera.md) (the camera, the frame ring, the
  writer that converts and publishes),
  [ADR-0033](0033-virtual-camera-self-install.md) (installation and the
  camera name) and ADR-0061 section 14 (the program canvas composing the
  active scene).
- **Supersedes / superseded by:** none

## Context

The virtual camera (ADR-0016) has a writer that converts any CPU frame
offered to `VirtualCameraPort::push_frame` to the format the consumer
negotiated and publishes it in the frame ring, and the Virtual camera
control of the transport bar starts and stops it. Nothing called
`push_frame`: a running camera showed only the placeholder of the
media source.

The program is composed in two places today:

- the program preview (ADR-0028) draws the active scene at the size of
  the preview well, only while the Production tab shows it;
- the program canvas (`ProgramCanvas`, ADR-0061 section 14) composes the
  active scene at the canvas size on every slot of a frame rate, as a
  capture source; the program pipeline runs it on the NVIDIA device,
  as an NV12 texture handed to NVENC with no readback, but only while
  Record or Go Live runs.

A camera is expected to show the program whenever it runs, as other
streaming tools do, not only while recording or streaming, and at the
size and rate the watching application asked for (1920 x 1080, 1280 x
720, 960 x 540 or 640 x 360, at 30 or 60 frames per second).

## Decision

1. **The port says what to compose.** `VirtualCameraPort` gains
   `feed_format() -> Option<CameraFeedFormat>`: the size and rate an
   application watching the camera asked for, or `None` while none
   watches or the camera is stopped. It has a default (1920 x 1080 at
   30 frames per second while the camera runs), so every existing
   implementation and fake keeps compiling; the change is additive.
   The Windows camera overrides it: the format the reader requested in
   the frame ring while the reader streams, read without waiting for a
   `start` or `stop`.
2. **The feed is an application service.** `CameraFeed` runs one thread
   between `start` and `stop`. Every 250 ms it reads `feed_format`:
   - `None`: no canvas is open, so a camera nobody watches costs no
     composition and no capture;
   - a format: a canvas (a `VideoCapturePort` with one source, made by a
     `CameraCanvas` factory) is opened at that size and rate with a
     two-frame queue, and each of its frames is pushed to the camera;
     another format closes it and opens a new one.
   A canvas that cannot be opened, that ends, or that sends no frame
   for ten seconds (its graphics device was reset) is reported as
   `FeedStatus::Failed` with a sentence for the user and opened again
   after 2 s. `FeedStatus` is `Stopped`, `Idle`, `Feeding { format }` or
   `Failed { reason }`; frames handed and frames refused are counted.
   The reason is `VirtualCameraPort::problem`, which the Production tab
   reads with its other figures and says in the transport bar's status
   line: the camera still runs then, and its watcher sees the
   placeholder. It is said until a frame of another canvas is handed on.
   The feed never waits for the camera: `push_frame` only offers the
   frame to the writer's one-slot mailbox.
3. **The camera starts and stops its feed.** `FedVirtualCamera` wraps the
   platform camera: `start` starts the camera, then the feed (a feed that
   cannot start stops the camera again and returns the error); `stop`
   stops the feed first, so its canvas and captures are closed, then the
   camera. Everything else is the camera's. The Virtual camera control,
   the rename (a stop and a start) and the removal (a stop first) drive
   the feed through it without change.
4. **On Windows the camera has a canvas of its own.** `fed_camera` in the
   desktop app makes `ProgramCanvas`es over the scene service, the
   images and the media clock the program pipeline uses, so the camera
   shows what Record records with NVENC once the active scene holds an
   item: the active scene, composed by the same layout code. Each canvas runs on a Direct3D 11 device of the
   default adapter, with display and window captures on the same device;
   each composed NV12 frame is read back once (`read_texture`) and handed
   on as a CPU NV12 frame with the texture's row pitch. The writer copies
   NV12 of the requested size row by row, so no second conversion
   happens. Without a device the CPU compositor composes instead.

## Options considered

- **Tap the program pipeline** (a tee on its frame converter). It would
  compose once for Record, Go Live and the camera. Rejected for now: the
  pipeline runs only while Record or Go Live runs, so the camera would
  show its placeholder the rest of the time; its frames are textures on
  the NVIDIA device at the canvas size, which would need a readback on
  the pipeline's path or a second thread, and a scale to the camera's
  size; and a pause of a recording must not freeze the camera. A later
  change can feed the camera from the pipeline while it runs, at the
  cost of following the pipeline's start and stop.
- **Use the program preview's frames.** Rejected: the preview runs only
  while the Production tab shows it, at the size of the preview well,
  and draws only when something changed.
- **Compose at 1920 x 1080 always and let the writer scale.** Rejected:
  the writer scales on the CPU; composing at the requested size scales
  on the GPU and composes fewer pixels for smaller formats.

## Consequences

- A running camera shows the program while an application watches it,
  whether or not Record or Go Live runs, and nothing is composed for it
  otherwise.
- The camera always shows the active scene. Record does not always
  record it: with no active scene, or an active scene with no item, and
  on every machine without NVENC (rav1e), Record captures the primary
  display instead. There the camera shows the scene (black when it is
  empty) while the recording shows the display.
- While Record or Go Live runs and an application watches the camera,
  the scene is composed twice and its display and window sources are
  captured twice (once on the NVIDIA device for the pipeline, once on
  the default adapter for the camera). Windows.Graphics.Capture allows
  several sessions on one display; the cost was not measured.
- Each camera frame costs one readback of an NV12 frame (about 3 MB at
  1920 x 1080), on the canvas thread, never on the pipeline's.
- The CPU compositor fallback is slow (it is the reference compositor);
  on a machine without any Direct3D 11 device the camera may get few
  frames per second.
- Linux and other systems keep the default `feed_format`: the loopback
  camera gets 1920 x 1080 at 30 frames per second while it runs. No
  desktop canvas is made for them yet, so `fed_camera` is Windows only.

## Verification

- `crates/application/src/services/virtual_camera/feed/tests.rs`, with
  a fake camera and a fake canvas: nothing is opened while nobody
  watches; frames reach the camera at the size and rate asked for;
  another format opens another canvas and closes the first; the last
  viewer leaving closes it; a canvas that does not open or ends is
  reported and opened again; refused frames are counted; stopping the
  camera closes the canvas before the camera stops.
- `crates/virtual-camera/src/windows/tests.rs`: a real `ProgramCanvas`
  (its composer a fake that pads NV12 rows as a readback does) feeds a
  `WindowsVirtualCamera` (fake environment and Media Foundation) through
  `FedVirtualCamera`; the test plays the media source with a `Local\`
  test ring and the same `RingReader` the camera DLL uses, with no DLL
  loaded: nothing is composed before the reader streams, the canvas is
  opened at 640 x 360 and 30 frames per second, the frame read back is
  the program's picture without the padding, and the feed goes idle
  when the reader stops streaming.
- `apps/desktop/src/recording/windows/camera.rs`, on WARP only: the
  camera's canvas composes an empty scene on Direct3D 11 and reads it
  back as CPU NV12 at 640 x 360, limited-range black with neutral
  chroma; `fed_camera` starts and stops with its camera and composes
  nothing while unwatched.

Not verified: a real camera (Frame Server loading the DLL, an
application opening the camera) never ran, as for ADR-0016 and
ADR-0033; the canvas was never run on a hardware adapter, with real
captures or at 1920 x 1080 and 60 frames per second; the cost of the
second composition while recording was not measured. The composition
root does not call `fed_camera` yet: `apps/desktop/src/main.rs` and
`apps/desktop/src/recording.rs` belong to another lane, which wires it.
