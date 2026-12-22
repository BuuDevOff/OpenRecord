# ADR-0016: Virtual camera through the OS camera frameworks and a shared frame ring

- **Status:** accepted (2026-12-22, by the owner; the Windows path has not yet run under Frame
  Server; see "Not verified")
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `openrecord_application::ports::virtual_camera`;
  `crates/virtual-camera`, `crates/virtual-camera-source`,
  `tools/virtual-camera`. Layer rules of
  [ADR-0002](0002-hexagonal-architecture.md). `TASK.md` has no item for
  the virtual camera yet.
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0033 (what needs administrator rights, and the
  installation steps of the owner's test plan).

## Context

Meeting applications, browsers and streaming tools read webcams. Showing
Open Record's program output as a webcam lets them use it without screen
sharing. No OS lets an application register a camera that it serves from
its own process.

- **Windows 11.** Windows 11 (build 22000) adds `MFCreateVirtualCamera`.
  An application declares a camera backed by a COM *custom media
  source* identified by a CLSID. The Windows Camera Frame Server service
  then loads that source in its own process, which runs as Local Service
  in Session 0 and cannot interact with the desktop. Such a source "must
  not attempt to access protected parts of the file system nor the
  registry", and generally gets read access but not write access. So the
  frames must cross a process boundary, a session boundary and an
  account boundary, and the source must be registered machine-wide by an
  administrator.
- **Linux.** The v4l2loopback kernel module creates video devices that
  a program writes to and every camera application reads from.
- **macOS.** A virtual camera is a Core Media I/O camera extension
  (a system extension), shipped inside a signed application bundle.

Constraints:

- The adapter layer rules of ADR-0002: an adapter never depends on
  another adapter.
- `unsafe` code stays in adapters, minimal, with a `// SAFETY:` comment
  on every block.
- No downloaded SDKs or binaries.
- Development tooling must never change the system (no registration, no
  services).
- The source runs inside a system service, shared by every camera
  application on the machine, so a fault there is not contained to Open
  Record.

## Decision

### Windows 11: a session camera and a Frame Server media source

**The application** (`crates/virtual-camera`, module `windows`):

- It creates a session camera:
  `MFCreateVirtualCamera(SoftwareCameraSource, Session, CurrentUser,
  "Open Record", "{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}")`.
  - A session camera needs no administrator rights.
  - It disappears when it is shut down or when Open Record exits, so no
    stale camera is left behind.
  - Windows appends "Windows Virtual Camera" to the friendly name.
- The control thread does this in the multithreaded apartment, after
  claiming the single-writer mutex `Global\OpenRecord.VirtualCamera.v1.Writer`.
- The status is computed on demand:
  - `Unsupported` before build 22000, or without the Media Foundation
    virtual camera API.
  - `NotInstalled` when the CLSID is not registered under HKLM, the DLL
    is missing, or this account is not in the allow-list.
  - `Ready` or `Running` otherwise.
  - `status` never waits for a `start` or `stop` that is inside Media
    Foundation: while `start` runs it still reports the stopped status.
- `start` refuses to go further unless the status is `Ready`.
- The application converts every frame to the format the consumer
  negotiated, fitting the aspect ratio on black, in BT.709 limited range.
  It then publishes the frame in the frame ring from a worker thread that
  drops the newest frame when busy.

**The media source** (`crates/virtual-camera-source`, a `cdylib`, an
adapter in the layer table):

- **Exports.** It exports only `DllGetClassObject` and
  `DllCanUnloadNow`. `DllRegisterServer` is absent: registration is the
  installer's job.
  - `DllGetClassObject` answers only the CLSID above.
  - `DllCanUnloadNow` returns `S_OK` once no object is alive and no
    `LockServer` lock is held.
- **Class factory.** It creates an `IMFActivate` (Windows 10 1809
  extension). Aggregation is refused.
  - `ActivateObject` builds the source and copies every activation
    attribute into the source's attribute store, as the documentation
    requires.
  - The source is cached until it is shut down.
  - `DetachObject` and `ShutdownObject` return `E_NOTIMPL`. The
    documentation requires this. Microsoft's sample returns `S_OK` and
    releases its sources; we follow the documentation.
- **The source.** It implements `IMFMediaSourceEx`, `IKsControl` and
  `IMFGetService`, with one `IMFMediaStream2`. The source and the stream
  each have their own `MFCreateEventQueue` queue.
  - `GetService` returns `MF_E_UNSUPPORTED_SERVICE`.
  - The `IKsControl` methods return `ERROR_SET_NOT_FOUND` as an
    HRESULT.
  - `Pause` returns `MF_E_INVALID_STATE_TRANSITION`.
  - The source never queues end-of-stream, end-of-presentation or seek
    events.
  - After `Shutdown`, every call returns `MF_E_SHUTDOWN`.
  - The stream holds only a weak reference to the source, so there is no
    reference cycle.
- **Stream descriptor and attributes.**
  - The descriptor advertises the 12 types of the shared format table:
    1920x1080, 1280x720, 960x540 and 640x360, in NV12 and YUY2, at 30
    fps. 1920x1080 and 1280x720 also come at 60 fps, in both formats.
  - The default is 1920x1080 NV12 at 30 fps.
  - The types are progressive, 1:1 pixel aspect, BT.709, 16-235.
  - The stream carries `MF_DEVICESTREAM_STREAM_CATEGORY =
    PINNAME_VIDEO_CAPTURE`, `MF_DEVICESTREAM_STREAM_ID = 0`,
    `MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES = Color` and
    `MF_DEVICESTREAM_FRAMESERVER_SHARED = 1`.
- **Start.**
  1. It rejects any time format other than the null GUID.
  2. It mirrors the stream selection of the presentation descriptor.
  3. It creates the frame ring the first time (below) and asks the
     writer for the negotiated format.
  4. It starts the pacing thread.
  5. Only then does it queue, in the order of the documentation's
     sample: `MESourceStarted` (value: `MFGetSystemTime`), then
     `MENewStream` or `MEUpdatedStream` on the source queue, then
     `MEStreamStarted` on the stream queue. A failed start queues
     nothing.
  - If the ring cannot be created (no allow-list, an OS error), the
    camera still streams the placeholder.
- **Samples.**
  - The pacing thread (`openrecord-camera-pacing`) answers
    `RequestSample` at the negotiated rate.
    - It sleeps on a high-resolution waitable timer, or a normal one on
      older builds, together with a stop event.
    - Its pacer never drifts. A late wake-up resynchronises instead of
      bursting.
    - At most 8 requests wait; more get `MF_E_NOTACCEPTING`.
  - Each sample is an `MFCreate2DMediaBuffer` buffer. Its time and
    duration are on the QPC clock (`MFGetSystemTime`). The request's
    token is set as `MFSampleExtension_Token`.
  - The content follows the feed policy (`shared::feed`):
    - the latest frame while the writer's heartbeat is fresh (1 s);
    - the last good frame for 2 s after it goes stale or a read is torn;
    - then a placeholder, a dark frame with a dim bar in the middle,
      generated in code.
- **Stop and Shutdown.** `Stop` and `Shutdown` join the pacing thread
  before returning, and `Shutdown` releases the ring. `Shutdown` shuts
  the stream down under the source's state lock, and `Start` and `Stop`
  check the shutdown flag again under that lock, so a `Start` racing a
  `Shutdown` cannot leave a pacing thread behind. The pacing thread holds
  no COM reference to the source or the stream (it only releases the
  pipeline's request tokens), so the object counters reach zero only
  after it has exited.
- **No conversion in the service.** The source only copies bytes. It
  copies rows into the buffer's pitch, with NV12 chroma at
  `pitch * height`. The in-process test checks this layout byte for
  byte for all 12 formats.

**Shared code.** The ring protocol, the format table, the pacer, the
feed policy and the placeholder live once, in
`crates/virtual-camera/src/shared`. The DLL compiles the same files
through `#[path]`. That module is std-only: no `unsafe`, no logging and
no panicking constructs, because it runs inside a system service and
everything it reads from shared memory is untrusted.

### The frame ring (protocol version 1)

- **Layout.** The ring is one 12,452,032-byte section of `u64` words,
  accessed only atomically.
  - A 4 KiB header holds the magic, the version and the sizes; a reader
    block with the state, heartbeat, requested format (a seqlock) and
    pid; and a writer block with the state, heartbeat, latest sequence
    and pid.
  - Three slots follow, each sized for a 1920x1080 frame.
- **Writing and reading.**
  - The writer never waits. Each slot is a seqlock.
  - The reader takes the latest frame and checks it is not torn.
  - The reader bounds every field against its own copy of the layout and
    against the format it negotiated.
- **Who creates it.** The source creates the section in Session 0, as
  `Global\OpenRecord.VirtualCamera.v1`, with `CreateFileMappingW`
  (`PAGE_READWRITE | SEC_COMMIT`). It checks the view's size with
  `VirtualQuery`. The application only opens the section.
  - Creating a file mapping in the global namespace from a session other
    than Session 0 needs `SeCreateGlobalPrivilege`. Opening an existing
    one does not. That is why the creator is the service.
- **Tests.** A test ring name, `Local\OpenRecord.VirtualCamera.test.*`,
  can be passed as an activation attribute. Any other name is refused
  with `E_INVALIDARG`. The test ring has default security.
  - The attribute is set by whoever creates the camera, and inside Frame
    Server the source runs in Session 0, where services create their
    objects in the global namespace by default. So a `Local\` name would
    not stay private there. The source therefore refuses the test ring
    when it runs as SYSTEM, LOCAL SERVICE or NETWORK SERVICE, or when it
    cannot read its account, and then shows the placeholder only.
  - A consequence: the in-process test needs the test ring, so it prints
    `SKIPPED` when the test runner itself runs as one of these accounts
    (a self-hosted CI runner installed as a service, for example).

### Shared-memory security

- **Descriptor.** The section is created with:

  ```text
  D:P(A;;0xF001F;;;SY)(A;;0xF001F;;;LS)(A;;0x6;;;<allowed SID>)...S:(ML;;NWNR;;;ME)
  ```

  - SYSTEM and LOCAL SERVICE have full access. On the development
    machine `FrameServer` runs as `NT AUTHORITY\LocalService` with an
    unrestricted service SID (`sc qsidtype FrameServer`), so the LOCAL
    SERVICE entry applies to it; `FrameServerMonitor` runs as
    `LocalSystem`.
  - Each allowed account gets `FILE_MAP_READ | FILE_MAP_WRITE` only.
  - The DACL is protected, so nothing is inherited.
  - The medium mandatory label stops low-integrity and AppContainer
    processes from reading or writing, even under an allowed account.
- **Allow-list.** The allowed accounts come from `AllowedUsers`, a
  `REG_MULTI_SZ` value under `HKLM\SOFTWARE\OpenRecord\VirtualCamera`.
  - Only an administrator can write that value.
  - Every SID goes through a strict parser before it reaches the SDDL
    string, so a value cannot inject ACEs.
  - A missing, empty or invalid list fails closed: no ring is created,
    and the camera shows only the placeholder.
  - `install.ps1` accepts only user SIDs (`S-1-5-21-…`, `S-1-12-1-…`)
    and refuses local groups. A group would give every member write
    access.
- **Why not have the app say who may write.** Activation attributes or
  KS properties set by Open Record are controlled by user processes, so
  they cannot be the source of trust.
- **What the descriptor does not protect.**
  - Any medium-integrity process of an allowed account can read and
    write the frames. That is the same trust as the user's own desktop.
  - With several allowed accounts logged on at once, each can read the
    other's frames, and only one Open Record can hold the writer mutex.
  - SYSTEM and LOCAL SERVICE can read the frames.
  - The frames are the user's program output, which every camera
    application the user permits already receives.
- **Name squatting.** Creating the name first from a user session needs
  `SeCreateGlobalPrivilege`. The non-elevated token of the development
  account does not hold it (`whoami /priv`); which accounts hold it by
  default was not checked against documentation. Administrators and
  services are trusted.
  - If the section already exists, for example while Open Record still
    holds the previous instance's mapping, the source re-initialises the
    header and keeps the existing section.
  - A section that is too small is refused.
- **The DLL.** It lives in `%ProgramFiles%\OpenRecord\VirtualCamera`,
  which standard users cannot write to, because it runs inside a
  service. It is built with the static C runtime, so it needs no
  redistributable.

### What needs administrator rights, and why

| Step | Administrator | Why |
|---|---|---|
| Register the CLSID (`HKLM\SOFTWARE\Classes\CLSID\{…}\InprocServer32`, `ThreadingModel = Both`) | yes | Frame Server runs as Local Service and cannot see a per-user (HKCU) registration. |
| Copy the DLL to Program Files | yes | Code loaded by a service must not be writable by users. |
| Write `AllowedUsers` and `ProtocolVersion` under HKLM | yes | The source trusts the list. A user-writable list would let any account grant itself access. |
| Create the session camera, run Open Record, open the ring | no | `CurrentUser` and `Session` need no rights; opening a global section needs none. |
| `AllUsers` access or `System` lifetime | yes (not used) | Documented as administrator-only. |

`install.ps1`, `uninstall.ps1` and `status.ps1` are in
`tools/virtual-camera`. They never run `regsvr32`, restart a service or
create a camera.

### Linux: v4l2loopback

The user loads v4l2loopback (GPL-2.0, never linked or shipped), for
example `sudo modprobe v4l2loopback exclusive_caps=1 card_label="Open
Record"`. Only that step needs root.

- Open Record finds the device through sysfs, with no side effect. It
  prefers the device named "Open Record".
- It checks with `VIDIOC_QUERYCAP` that the device is a loopback output.
- It sets YUYV (even size up to 1920x1080, BT.709 limited range) with
  `VIDIOC_S_FMT` on the first frame, then writes frames.

### macOS: unsupported for now

The status is `Unsupported` with a reason. A Core Media I/O camera
extension needs a signed application bundle installed in
`/Applications`, which Open Record does not have yet.

## Options considered

### Option A — DirectShow virtual camera filter

- Pros: works on Windows 10; widely used by older tools.
- Cons:
  - Only DirectShow applications see it. Media Foundation and Frame
    Server applications (the Windows Camera app, packaged apps) do not.
  - It still needs an administrator to register it.
  - It needs 32-bit and 64-bit builds.
  - It runs inside every consumer process.
- Rejected.

### Option B — `MFCreateVirtualCamera` with `System` lifetime or `AllUsers` access

- Pros: the camera exists without Open Record running.
- Cons: administrator rights each time it is created; a camera that
  shows nothing useful while Open Record is closed.
- Rejected for `Session` and `CurrentUser`.

### Option C — Custom media source behind a stub driver package

- This is the documented device route, and it requires a WHQL-certified
  driver package.
- Rejected: the virtual camera API covers our case without a driver.

### Option D — Other transports for the frames

- **A section created by the application.** It needs
  `SeCreateGlobalPrivilege`, which the application's non-elevated token
  did not hold on the development machine.
- **A file-backed mapping or a file in a shared directory.** It means
  disk traffic, directory ACLs, and a writable location the service
  would read.
- **Named pipes or ALPC.** They add a copy, flow control and a server
  inside the service.
- Chosen: a pagefile-backed section created by the source in Session 0,
  opened by the application.

### Option E — Scaling and conversion in the source

- Pros: the application publishes one format.
- Cons: more code and CPU inside a system service shared by every camera
  application.
- Rejected: the source copies bytes; the application converts to the
  format the reader requests through the ring.

### Option F — A separate protocol crate instead of `#[path]`

- A crate both adapters depend on would need a new layer, or would put
  Windows-specific IPC into `media-core`, which holds media types only.
- Compiling one std-only module twice keeps ADR-0002 intact.
- The DLL's tests use the application crate only as a dev-dependency,
  which the architecture check exempts.

## Consequences

- An administrator runs `install.ps1` once per machine, and again to add
  each Windows account that will use the camera.
- Updating the DLL requires that no application be using the camera;
  otherwise the copy fails with a message.
- The source runs inside `svchost.exe -k Camera`, shared by all camera
  applications.
  - The crate denies `unwrap`, `expect`, `panic`, indexing and
    unreachable code.
  - Its `unsafe` blocks are FFI only, each with a `// SAFETY:` comment.
  - A panic would still abort that service process, because it cannot
    unwind through `extern "system"`. How Windows recovers from that is
    not verified.
- Every Windows camera application sees "Open Record Windows Virtual
  Camera" only while Open Record runs its camera.
- Follow-ups:
  - an installer (MSI or MSIX) and Authenticode signing of the DLL;
  - an ARM64 build;
  - checking `ProtocolVersion` on both sides when the protocol changes;
  - the macOS camera extension;
  - an end-to-end test under Frame Server once the owner has run the
    plan below.

## Verification on the development machine

Windows 11 Pro 10.0.26300, x64, rustc 1.100.1. Nothing was registered or
installed.

**`cargo test -p openrecord-virtual-camera-source --test in_process`**
loads the built DLL with `LoadLibraryExW`, calls `DllGetClassObject` and
drives the objects as Frame Server would. It checks:

- the refused CLSID and refused aggregation;
- the refused `Global\` test name and the cached source;
- the interfaces and their fixed answers;
- the copied attributes, the stream attributes and the 12 media types;
- the event order on each queue;
- placeholder samples for requests made until one is refused (at least
  8 accepted: the pacing thread may answer one meanwhile), at an average
  spacing of about 334,000 × 100 ns (expected 333,333), with the token
  returned on the right sample;
- the application's `RingMapping` and `RingWriter` opening the source's
  ring and seeing the requested format;
- a published frame delivered byte for byte;
- the held frame, then the placeholder after 2 s;
- `Stop`, then a restart in YUY2 with `MEUpdatedStream`;
- all 12 formats delivered byte for byte with the right durations, and
  8 queued requests answered one frame interval apart on average in each
  (within 0.3 % of 333,333 at 30 fps and of 166,666 at 60 fps in the
  recorded run; the test allows 25 %);
- `Shutdown` (`MF_E_SHUTDOWN` everywhere);
- a fresh source after shutdown;
- `DllCanUnloadNow` (`S_FALSE` under `LockServer`, `S_OK` once
  everything is released), then `FreeLibrary`.

It passed against the debug DLL and against the static-CRT release DLL
built as the README describes.

The pacing checks are timing tests. With 16 copies of the test binary
running at once on this 16-thread machine, 48 runs passed. With 64
copies at once, 6 of 128 runs failed the 60 fps spacing check (the
pacer resynchronises when it is late instead of bursting), as expected
when the CPU is oversubscribed four times.

The same test binary also checks the security descriptor. Windows
accepts the production SDDL, mandatory label included. The current user,
when listed, opens a full-size ring through `RingMapping::open` and
attaches the writer. With the same descriptor naming another account,
the open fails with access denied.

Other checks:

- `cargo test -p openrecord-virtual-camera` covers the feed policy and
  the ring. Its script test keeps the CLSID, the keys, the value names,
  the protocol version and the DLL name of the three scripts equal to
  the Rust constants.
- `dumpbin /exports` on the release DLL shows exactly the two exports.
  `dumpbin /dependents` shows no `VCRUNTIME140.dll`.
- `status.ps1` ran in PowerShell 7 and 5.1 and reported "not registered".
- `cargo run -p openrecord-virtual-camera --example status` (read-only)
  printed `not installed: The Open Record camera component is not
  installed: run tools\virtual-camera\install.ps1 as administrator.`, so
  `start` stops before Media Foundation on this machine.
- `install.ps1` and `uninstall.ps1` were only parsed (PowerShell 7.7 and
  5.1). Their read-only DLL checks (PE machine, exports, C runtime) were
  run by hand on the release DLL.

## Not verified

- **Frame Server.**
  - Frame Server loading the DLL.
  - The camera appearing in any application, and its name.
  - Frame Server accepting the event order, the `E_NOTIMPL` answers of
    `IMFActivate` and the source cache across activations.
- **The production ring path, end to end.**
  - The source reading `AllowedUsers` from HKLM.
  - Creating `Global\OpenRecord.VirtualCamera.v1` as Local Service in
    Session 0.
  - The branch where the section already exists.
  - The application opening the global ring from a user session.
  - Denial of an unlisted account across sessions; only the same-session
    `Local\` case was tested.
- **The scripts.**
  - `install.ps1` and `uninstall.ps1` never ran: no registry write, no
    copy to Program Files, no deletion.
  - Whether Local Service can read the DLL through the default Program
    Files ACL (`BUILTIN\Users` has read and execute; Local Service's
    membership was not checked).
  - Domain groups pass `install.ps1`'s `S-1-5-21-…` check; only local
    groups are refused.
- **Paths of the source that never ran.**
  - Start with the stream deselected.
  - `IMFMediaStream2::SetStreamState` driven by Frame Server.
  - `SetD3DManager` with a real manager.
  - Behaviour after Frame Server restarts, sleep and resume, or fast
    user switching with two Open Record instances.
  - The refusal of a test ring under a service account: only the
    branch for a normal user account ran (the in-process test).
  - A `Start` racing a `Shutdown`: the locking was reviewed, not
    exercised by a test.
- **Threading inside the service.** The pacing thread calls Media
  Foundation and releases the pipeline's request tokens without calling
  `CoInitializeEx`, so it relies on the host process having a
  multithreaded apartment it joins implicitly. In the in-process test
  the test thread had entered the MTA; in Frame Server this is not
  verified.
- **Other platforms and configurations.**
  - The new crate on Linux and macOS (it is Windows-only; elsewhere it
    builds as an empty library). CI covers these builds; they were not
    run here.
  - The Linux v4l2loopback path, which has never run against a real
    device here.
  - ARM64 Windows and Windows N editions.
  - Whether Frame Server requires signed DLLs. The documentation found
    does not say.
  - CPU cost inside the service at 1080p30.

## Owner's test plan

Run these on a Windows 11 machine you control, as yourself, with an
administrator account available.

1. **Build and offline test** (no administrator rights).
   1. Build the DLL as `tools/virtual-camera/README.md` describes.
   2. Run `cargo test -p openrecord-virtual-camera-source --test
      in_process -- --nocapture` with `OPENRECORD_CAMERA_SOURCE_DLL`
      set to the absolute path of the built DLL (Cargo runs tests from
      the crate directory, so a relative path does not resolve).
   3. Expect 2 passed, and the release path printed.
2. **Install.**
   1. Run `install.ps1` from an elevated 64-bit PowerShell.
   2. Run `status.ps1` as yourself: expect exit code 0 and "frame ring
      absent".
3. **First light.**
   1. Start Open Record and turn on the virtual camera. Its status
      should read Running.
   2. Open the Windows Camera app. Expect "Open Record Windows Virtual
      Camera" in the camera list, showing the program output.
   3. While it shows, run `status.ps1`: expect "frame ring present".
4. **Formats.**
   - In an application that lets you choose the format (for example a
     video capture source in a streaming tool), try each resolution in
     NV12 and YUY2, at 30 fps, and 1080p and 720p at 60 fps.
   - Check that there are no colour bands or shifted chroma, the aspect
     ratio is kept with black bars, motion is smooth, and the frame rate
     is right.
5. **Consumers.**
   - Chrome or Edge (`getUserMedia` test page), Firefox, and a meeting
     application.
   - Two of them at once (the stream is shared).
   - Note any application that lists the camera only after restarting.
6. **Placeholder and lifetime.**
   1. Pause or stop Open Record's output while the camera stays on. The
      last frame should hold for about 2 s, then the placeholder should
      appear.
   2. Close Open Record. The camera should disappear from the consumers
      (session lifetime) without the consumer or the `svchost.exe -k
      Camera` process crashing.
   3. End Open Record from Task Manager: same expectation.
7. **Accounts.**
   1. Sign in as a second account that is not allowed. Open Record
      should report the camera as not installed, with the `-User` hint.
   2. Run `install.ps1 -User <that account>` and check that it then
      works.
   3. Try both accounts at once with fast user switching, and note what
      the second Open Record reports.
8. **Failure cases.**
   - Start the camera with the allow-list emptied (`install.ps1 -User
     <other account> -ResetUsers`). Expect the placeholder only.
   - Run `uninstall.ps1` while a consumer uses the camera. Expect the
     "in use" message; run it again after closing the consumer.
   - Rename the installed DLL. Expect `status.ps1` and Open Record to
     report it missing.
   - Sleep and resume while streaming.
9. **Health.**
   - Check Event Viewer (Application log) and Reliability Monitor for
     `svchost.exe -k Camera` errors.
   - Note the CPU use of that process and of Open Record at 1080p30.
10. **Uninstall.** Run `uninstall.ps1`, then `status.ps1`. Expect "not
    registered" and the Program Files folder gone.

Report what each step showed. Any step that fails is an entry for the
"Not verified" list above to become a bug.

## Compliance and license notes

- `windows` and `windows-core` 0.101 are MIT OR Apache-2.0. They were
  already in the dependency tree through the capture and camera
  adapters.
- v4l2loopback (GPL-2.0) is a kernel module the user installs. Open
  Record only opens its device nodes and neither links nor ships it.
- Microsoft's documentation and Windows-Camera sample were read for
  behaviour; no code was copied.

## References

- Frame Server Custom Media Source (requirements, security, IMFActivate,
  events, samples):
  <https://learn.microsoft.com/en-us/windows-hardware/drivers/stream/frame-server-custom-media-source>
- `MFCreateVirtualCamera`:
  <https://learn.microsoft.com/en-us/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-mfcreatevirtualcamera>
- Kernel object namespaces (`Global\`, `SeCreateGlobalPrivilege`):
  <https://learn.microsoft.com/en-us/windows/win32/termserv/kernel-object-namespaces>
- Windows-Camera virtual camera sample, `VirtualCameraMediaSourceActivate.cpp`:
  <https://raw.githubusercontent.com/microsoft/Windows-Camera/master/Samples/VirtualCamera/VirtualCameraMediaSource/VirtualCameraMediaSourceActivate.cpp>
- V4L2 video output interface:
  <https://docs.kernel.org/userspace-api/media/v4l/dev-output.html>
- v4l2loopback: <https://github.com/umlaeute/v4l2loopback>
