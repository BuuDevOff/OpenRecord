# ADR-0132: Live pacing counters, protected content and capture consent

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.9 (frame pacing, dropped-frame accounting) and
  the item "Verify protected content is handled according to platform
  restrictions; do not bypass DRM or capture permissions". ADR-0006
  (capture abstraction and permission model), ADR-0012 and ADR-0050
  (canvas pacing), ADR-0088 (media pipeline metrics, `lost_frames`),
  ADR-0106 (preview device loss and throttling, `PressureGauge`).
- **Code:** `crates/application/src/services/canvas_loop.rs`
  (`PacingMeter`, `PacingStats::frames_lost`, `CanvasLoop::run_metered`),
  `crates/application/src/services/program_output.rs`
  (`ProgramPipeline::pacing_metrics`, `frames_lost_so_far`),
  `crates/application/src/ports/capture/consent.rs` (`open_with_consent`,
  `permission_for`), `crates/capture/tests/protected_content_policy.rs`.
- **Supersedes / superseded by:** none

## Context

### Pacing and dropped frames

The canvas pacer of ADR-0012 and ADR-0050 already puts captured frames on
a constant-rate grid and counts superseded, late, repeated and skipped
frames. ADR-0088 sums the frames lost between capture and encoder
(`lost_frames`). Two things were missing:

- The pacer's counters were readable only in the report a stopped
  pipeline returns. While a recording or a stream runs, only the capture
  queue's drops could be read (`ProgramPipeline::capture_metrics`), so
  frames the canvas lost were invisible until the stop, and ADR-0106's
  `PressureGauge`, which wants running totals of lost frames, had nothing
  complete to read.
- The pacer had been tested on regular sources with jitter, faster
  sources and stalls, but not on a source whose timestamps step back,
  burst, or jump far ahead while the canvas thread is held up.

### Protected content and permissions

ADR-0006 defines `PermissionKind`, `PermissionState`,
`VideoCapturePort::permission_state` and
`CaptureError::PermissionDenied`, and says the system prompts on the first
open. Nothing in the application read a permission before opening a
capture, and nothing stated or checked that the app never works around a
window's or a video's protection from capture.

## Decision

### 1. Live pacing counters

- `PacingMeter` holds the pacer's `PacingStats` behind a mutex.
  `CanvasLoop::run_metered` (and `spawn_metered`) publishes the counters
  each time the pacer was fed a frame or a tick and its decisions were
  delivered, and once more when the loop stops, so the meter ends equal to
  the report. A reading is one consistent set, never ahead of the frames
  actually sent. `run` and `spawn` keep their behaviour with a private
  meter.
- `PacingStats::frames_lost` is the canvas's share of ADR-0088's lost
  frames: late frames except those discarded by policy on arrival, plus
  skipped slots.
- The program pipeline runs its canvas metered and offers
  `pacing_metrics()` and `frames_lost_so_far()` (capture queue drops plus
  the canvas's lost frames). Frames a busy encoder skipped are still
  counted in the stop report only, as before.
- The pacer itself is unchanged. A source whose clock steps back is not
  re-anchored: its frames are counted late until its timestamps reach the
  grid again, while repeats keep the grid going on the media clock. This
  keeps the output timestamps tied to the media clock, which the audio
  follows. Capture backends stamp frames on that clock, so a step back is
  a backend fault, and counting it shows it.

### 2. Capture consent

`open_with_consent(port, source, config)` is how the program pipeline and
a recording open their capture:

- the permission a source needs comes from its kind (`permission_for`):
  screen capture for displays, windows and games, the camera for cameras
  and capture cards, none for synthetic test sources;
- `Denied`: nothing opens; `CaptureError::PermissionDenied(kind)`;
- `Granted` or `NotDetermined`: the source opens once. Where the system
  asks the user (the macOS Screen Recording prompt, the Linux ScreenCast
  portal's picker), it does so during that open;
- the system cannot say (`permission_state` fails): the source opens
  once and the system's own check at open time stays the gate;
- a refusal at open time is returned as it is: no retry, no other source,
  backend or capture method in its place;
- Windows may refuse one open window though it captures others: Windows
  Server 2025 (26100) does so for a window that is never activated
  (`WS_EX_NOACTIVATE`), and Windows 11 (26300) captures it. Such windows
  stay listed; opening one gives `CaptureError::WindowRefused`, and the source
  says that this version of Windows does not allow it.

The preview's capture is opened by the program preview service, which is
being changed on another branch; it should call `open_with_consent` too.

### 3. Protected content

Open Record records what the platform's capture APIs deliver and never
works around a protection:

- **Windows.** A window that set `WDA_MONITOR` with
  `SetWindowDisplayAffinity` is rendered black for capture; one that set
  `WDA_EXCLUDEFROMCAPTURE` (Windows 10 version 2004 and later) is left out
  of the captured picture. Content protected by hardware DRM is likewise
  rendered black for capture. These frames go through the canvas, the
  encoder and the file like any other picture: a black frame is not a lost
  source and starts no recovery. The yellow capture border Windows 11
  draws around a captured window or display is left on (the backends do
  not ask for borderless capture).
- **macOS and Linux** (not built yet): capture goes through
  ScreenCaptureKit after the user's Screen Recording permission, and
  through the ScreenCast portal after the user picks what to share.
  Nothing reads the screen around them.
- `crates/capture/tests/protected_content_policy.rs` reads every Rust
  source and manifest of the workspace and fails on any name in its list:
  `SetWindowDisplayAffinity`, the Magnification API's screen-reading
  calls and its `windows` feature, `DwmGetDxSharedSurface`, code or memory
  injection into other processes (`CreateRemoteThread`,
  `WriteProcessMemory`, `VirtualAllocEx`, `SetWindowsHookEx`), edits to
  macOS's permission store (`TCC.db`, `tccutil`), and scan-out reading on
  Linux (`kmsgrab`, `drmModeGetFB`, `CAP_SYS_ADMIN`). Adding one takes a
  change to this ADR first; setting the affinity of Open Record's own
  windows, for example, would be a reason to narrow the rule rather than
  remove it.
  **Amended 2026-12-28:** one file may name `SetWindowDisplayAffinity`,
  `crates/capture/tests/window_affinity.rs`: a test that protects a window
  of its own to see what is captured of it. The application still never
  names it.

## Options considered

### Live counters

- **Atomics per counter.** Lock-free, but a reader could see repeats
  counted before the frames presented with them. The canvas thread is not
  a real-time thread and takes the lock once per frame or tick; a mutex
  gives consistent readings.
- **Feed `MediaMetrics` live.** Its video figures are added once per
  stopped pipeline; adding running totals too would count frames twice.
  The pipeline offers the running figures, and the stop report still
  feeds `MediaMetrics`.

### Consent

- **Open without asking first.** Leaves a refused permission to each
  backend's error and opens, and starts threads for, a source the system
  has already refused.
- **Refuse unless `Granted`.** A permission never asked would never be
  asked: the system prompts on the first open.
- **A `request` call on the capture port.** ADR-0006 refused it: the
  system prompts on open, or the user is sent to the system settings.

### Protected content

- **Detect protected windows and warn.** Windows offers
  `GetWindowDisplayAffinity`, which only reads a window's own setting, not
  DRM content; a warning in the UI is left for later and needs no change
  to the rule here.

## Consequences

- A running program pipeline reports the frames its canvas lost, so the
  UI or ADR-0106's `PressureGauge` can react before the stop.
- A capture whose permission the system refused fails at once with
  `PermissionDenied`, before any thread starts.
- Recordings of a protected window or of DRM video hold black (or
  missing) pictures where the platform hides them; this is intended.
- Game capture by injecting into the game's process is ruled out by the
  policy test unless this ADR changes.

## What is not verified

- No real protected window, DRM video or permission prompt was captured:
  the behaviour of each platform in section 3 is taken from the platform's
  documentation, and the tests use fake capture ports. No window of the app
  was opened.
  Since 2026-12-22 one protection is captured for real on Windows:
  `crates/capture/tests/protected_surface.rs` shows a swap chain created
  with `DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY` in a window of the test's own,
  and its frames are black without any loss reported. DRM video is still
  not captured by any test.
  Since 2026-12-28 `crates/capture/tests/window_affinity.rs` does the same
  with both display affinities, on a window of its own that is far outside
  the desktop. On Windows 11 build 26300 a window protected before its
  capture opens delivers no picture at all, not a black one. Protected
  while it is captured, a `WDA_MONITOR` window turns black and a
  `WDA_EXCLUDEFROMCAPTURE` one delivers nothing more, so the last picture
  taken before the protection stays. The source tree says the window is
  protected in each case; before that date it said the window was waiting
  when no picture ever came. What a capture of the whole display shows of
  such a window is not tested: the test's window is never on a display.
- macOS and Linux capture backends do not exist yet; their part is the
  rule they must follow.
- `frames_lost_so_far` is not read by the UI or the gauge yet.
