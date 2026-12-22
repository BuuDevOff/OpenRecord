# ADR-0167: Capability report and graceful fallbacks

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.2 (capability detection and graceful fallback
  for unsupported GPU, OS version, capture or transparency features);
  ADR-0002 (ports and adapters), ADR-0008 (WGC display capture), ADR-0015
  (`unsafe` in FFI modules only), ADR-0017 (the shared Direct3D 11
  device), ADR-0018 (NVENC), ADR-0032 (the window's blurred backdrop),
  ADR-0077 (DXGI Desktop Duplication fallback).
- **Code:** `crates/application/src/ports/system_capabilities.rs`
  (`PlatformCapabilities`, `CaptureCapabilities`, `EncoderCapabilities`,
  `FixedCapabilities`), `crates/application/src/services/capabilities.rs`
  (`CapabilityFacts`, `plan`, `notices`, `CapabilityReport`,
  `CapabilityService`), `crates/platform/src/capabilities.rs` and
  `capabilities/win32.rs` (`SystemPlatformCapabilities`),
  `crates/gpu/src/d3d11/device.rs` (`probe_feature_level`),
  `crates/capture/src/windows/capabilities.rs`
  (`WindowsCaptureCapabilities`), `crates/nvenc/src/presence.rs`
  (`NvencDriverProbe`), `crates/ui/src/views/settings/system_report.rs`.

## Context

Each adapter already checked what it needed on its own: the recording
path asks `GraphicsCaptureSession::IsSupported` and creates an NVIDIA
device to probe NVENC, `display_capture_port` picks duplication when WGC
is missing, tests create WARP devices. Nothing gathered these facts in
one place, nothing told the user which path a part takes on their
machine, and the rules ("no WGC means duplication") lived inside adapter
code where they could not be tested without the hardware.

## Decision

1. **Three ports, one per adapter crate that already makes the calls.**
   `PlatformCapabilities` (platform crate): the OS version and whether the
   system composes translucent windows. `CaptureCapabilities` (capture
   crate, which holds the Direct3D 11 and DXGI calls): the adapters, the
   Direct3D 11 feature level of the default hardware adapter and whether
   WARP is there, and whether WGC and Desktop Duplication are available.
   `EncoderCapabilities` (NVENC crate): whether the driver library loads
   and which API version it supports. `FixedCapabilities` implements all
   three for tests and for builds that probe nothing; every probe answers
   "unknown" there.
2. **Probes create nothing the pipeline keeps.** The Direct3D level is
   read with `D3D11CreateDevice` without device and context
   out-parameters, so no device is created. Duplication is "available"
   when an output attached to the desktop has `IDXGIOutput1`; no
   duplication is opened. NVENC is the library loader only: no encode
   session, no encoder. The OS version comes from `RtlGetVersion`, which,
   unlike `GetVersionExW`, ignores the executable's compatibility
   manifest. Transparency is `DwmIsCompositionEnabled`.
3. **The fallbacks are pure functions of the facts.** Display capture:
   WGC, then duplication (warning: windows cannot be captured), then
   none (error). Drawing: hardware Direct3D 11, then WARP (warning:
   slow), then none (error). Encoder: NVENC only with its driver, a
   hardware NVIDIA adapter and a hardware device; the software encoder
   otherwise. Surfaces: opaque is advised only when the system surely
   cannot compose translucent windows. An unknown fact never triggers a
   fallback by itself: on a platform without probes the plan says "not
   checked" rather than guess.
4. **Notices carry a severity** (error, warning, note) and come the most
   severe first. Windows older than 10 is an error; Windows 10 notes that
   the virtual camera needs Windows 11.
5. **Settings > Advanced shows it in a System section**, probed on the
   background executor the first time the page is drawn and again on
   Check again. It lists the facts, the path each part takes and the
   notices; errors are announced to screen readers. The section changes
   nothing: transparency is a reported fact, and the backdrop keeps its
   own settings (ADR-0032). Adapter names are shown there and never
   logged; the service logs the plan, the notices and the adapter count.

## Options considered

- **One port for everything, implemented in the desktop app.** Rejected:
  the composition root would hold Direct3D, DXGI and loader calls, and
  the GPU crate does not depend on the application crate.
- **Apply the fallbacks directly (switch the backdrop to opaque, move the
  recorder to duplication).** Not in this change: the backdrop and the
  recording wiring belong to other lanes. The plan is the single place
  their wiring can read later.

## Consequences

- The rules are tested with fakes on every platform; the Windows probes
  are tested on WARP and DXGI enumeration only, never on the hardware
  adapter or NVENC.
- The section's texts are English constants, like the Settings backup
  section; moving them to the catalog (ADR-0118) is left for later.
- macOS answers "unknown" for every fact, Linux only reads its kernel
  version; their probes come with their capture backends.
- The composition root must wire `UiServices::capabilities` with the
  three adapters; until it does, the section says this build does not
  check the computer.
