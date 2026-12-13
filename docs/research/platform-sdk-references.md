# Official platform SDK and documentation index

`TASK.md` section 2 asks us to prefer official platform SDKs and upstream
documentation (item 2.3, a standing rule). This index is the starting
point for that rule (`TASK.md` 2.3a): for each platform API that Open
Record uses or plans to use, it gives the official documentation entry
point, what version or date the page showed, and whether the API is used
today.

- **Read on:** 2026-12-13, with a web fetch. Nothing was downloaded or
  installed; no SDK is on disk.
- **Version or date shown** is what the page itself showed: the update
  date in a Microsoft Learn page's metadata, the availability listed in
  the data behind an Apple documentation page, the release in a docs
  site's header, or the interface version a portal page documents.
  "None shown" means the page showed none.
- **Status.** *Used* means code in this repository calls the API today;
  the ADR and the `TASK.md` item hold the evidence and its limits.
  *Planned* means a `TASK.md` item or an ADR names the API and no code
  calls it yet. Use through a dependency, such as GPUI, is noted
  separately and does not count as *used*.
- **Encoder SDKs.** The versions and API levels Open Record requires of
  hardware encoder SDKs belong to
  [ADR-0018](../adr/0018-nvenc-hardware-encoding.md) (NVENC) and to
  [ADR-0062](../adr/0062-hardware-encoder-backends-selection-probing-and-loading.md)
  (the other hardware encoder backends, proposed). This index points
  there and does not repeat those numbers.
- **Bindings.** On Windows the official `windows` crate from Microsoft
  is the binding (ADR-0008 rejected a third-party capture wrapper for
  that reason).
- **Not legal advice.** The licence notes below are an analysis for the
  owner, not legal advice. Licences of SDKs and their redistribution
  terms belong to the licensing work of `TASK.md` 2.4, in
  [`docs/licensing/`](../licensing/codec-patents-and-redistribution.md).

## Windows

| API | Official entry point | Read | Version or date shown | Status in Open Record |
|---|---|---|---|---|
| Windows.Graphics.Capture | Namespace: <https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture>. Guide: <https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture>. Session: <https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession> | 2026-12-13 | Namespace page updated 2020-09-26, reference view `winrt-28000`. `GraphicsCaptureSession`: Windows 10 version 1803 (10.0.17134.0), UniversalApiContract v6.0; `IsCursorCaptureEnabled` added in version 2004 (19041). Guide updated 2026-12-03. | Used: display capture ([ADR-0008](../adr/0008-windows-display-capture.md), `crates/capture/src/windows/`, `TASK.md` 4.1a) and GPU frames ([ADR-0017](../adr/0017-gpu-texture-interop.md), 4.6b.1). Window capture planned (4.1b). |
| DXGI Desktop Duplication | <https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api> | 2026-12-13 | Updated 2025-04-15. Introduced with Windows 8; the interfaces it links are the `dxgi1_2` ones. | Planned as a fallback only (ADR-0008, `TASK.md` 4.1d); not implemented. DXGI itself is used to read VRAM ([ADR-0015](../adr/0015-resource-monitoring.md)). |
| Direct3D 11 | <https://learn.microsoft.com/en-us/windows/win32/direct3d11/atoc-dx-graphics-direct3d-11> | 2026-12-13 | Updated 2026-04-15. Minimum client Windows 7. | Used: the shared device, the compositor and NVENC's input textures (ADR-0017, ADR-0018), and the WGC readback (ADR-0008). |
| WASAPI | <https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi> | 2026-12-13 | Updated 2025-07-26. | Used: shared-mode capture and loopback in `openrecord-audio-devices` ([ADR-0019](../adr/0019-real-time-audio-engine-and-threading.md), `TASK.md` 2.1f). |
| Media Foundation | <https://learn.microsoft.com/en-us/windows/win32/medfound/microsoft-media-foundation-sdk> | 2026-12-13 | Updated 2025-04-15. Windows Vista and later. | Used: AAC encoder and decoder (`crates/audio-codecs/src/mf.rs`, [ADR-0022](../adr/0022-multitrack-audio-encoding-and-output.md), 7.4a). The virtual camera calls `MFCreateVirtualCamera` ([ADR-0016](../adr/0016-virtual-camera.md), proposed); a real call has never been made (7.9c). Video encoding through Media Foundation is planned (2.1e.2b, 7.2b; ADR-0062). |
| Credential Manager | <https://learn.microsoft.com/en-us/windows/win32/secauthn/credentials-management> | 2026-12-13 | Updated 2025-04-15. | Used through `keyring-core` and `windows-native-keyring-store` ([ADR-0014](../adr/0014-destinations-platform-catalog-and-credential-storage.md)); the live OS-store tests have not been run (9.3a). ADR-0014 lists the API pages behind its target-name and persistence choices. |

## Apple

No Open Record code calls an Apple framework today; the macOS build is
compiled and tested in CI only (`TASK.md` 3.1c). GPUI's macOS platform
crates bring Metal bindings: `cargo tree -i objc2-metal@0.3.2 --target
aarch64-apple-darwin -e normal` shows `objc2-metal` under
`gpui_platform_apple` and `gpui_platform_macos`.

Apple's pages render in the browser from a JSON document. The JSON
behind each page was read; its address is the page path under
`https://developer.apple.com/tutorials/data/documentation/` with a
`.json` suffix. The pages show availability, not an update date.

| API | Official entry point | Read | Version or date shown | Status in Open Record |
|---|---|---|---|---|
| ScreenCaptureKit | <https://developer.apple.com/documentation/screencapturekit> | 2026-12-13 | macOS 12.3+, Mac Catalyst 18.2+; also iOS, iPadOS, tvOS and visionOS 27.0+. | Planned: macOS capture (`TASK.md` 4.3; [ADR-0006](../adr/0006-capture-abstraction.md)). |
| Metal | <https://developer.apple.com/documentation/metal> | 2026-12-13 | macOS 10.11+. | Planned: IOSurface/Metal interop (4.6b.2). Through GPUI only today (above). |
| VideoToolbox | <https://developer.apple.com/documentation/videotoolbox> | 2026-12-13 | macOS 10.8+ (framework availability). | Planned: hardware encoding on macOS (2.1e.2b, 7.2b; ADR-0062). |
| Core Audio | <https://developer.apple.com/documentation/coreaudio>. Process taps: <https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps> | 2026-12-13 | Framework: macOS 10.0+. The taps sample says to use macOS 14.2 or later while its data lists 26.0; the difference was not resolved. Taps need an `NSAudioCaptureUsageDescription` and the user's permission. | Planned: device capture and system or per-application audio (6.2c). |
| AVFoundation | <https://developer.apple.com/documentation/avfoundation> | 2026-12-13 | macOS 10.7+. | Planned: camera capture (4.4; ADR-0006). |
| Camera Extensions (Core Media I/O) | <https://developer.apple.com/documentation/coremediaio/creating-a-camera-extension-with-core-media-i-o>. Framework: <https://developer.apple.com/documentation/coremediaio> | 2026-12-13 | Extension model from macOS 12.3 (framework from 10.7). Needs a system extension inside the app bundle, the System Extension and App Groups entitlements, the app in `/Applications`, and an administrator's approval. | Planned: macOS virtual camera (ADR-0016, 7.9f). |

## Linux

Of the APIs in this table, Open Record's own Linux code calls only V4L2
(the virtual camera). GPUI's Linux platform already brings a Wayland
client and an xdg-desktop-portal client: `wayland-client` 0.31.15 and
`wayland-protocols` 0.32.13 are in
`Cargo.lock` (ADR-0004 enables the `wayland` feature), and
`cargo tree -i ashpd@0.13.13 --target x86_64-unknown-linux-gnu -e normal`
shows `ashpd` under `gpui_platform_linux` (`deny.toml` records the same
path for its `zbus` advisories).

| API | Official entry point | Read | Version or date shown | Status in Open Record |
|---|---|---|---|---|
| PipeWire | <https://docs.pipewire.org/> | 2026-12-13 | PipeWire 1.6.12 in the header. | Planned: screen and camera streams behind the portals (`TASK.md` 4.2, 4.4) and audio (6.2c). |
| ScreenCast portal | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html> | 2026-12-13 | Documents version 6 of the interface; `persist_mode` and `restore_token` since version 4. The portal docs show no release number. | Planned: Wayland screen capture (4.2; ADR-0006). |
| Camera portal | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Camera.html> | 2026-12-13 | Version 1 in its entitlements section; the `version` property value is not shown. | Not yet planned by name: no `TASK.md` item or ADR names this portal. `TASK.md` 4.4 covers Linux cameras through V4L2 or reviewed alternatives. |
| GlobalShortcuts portal | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html> | 2026-12-13 | Documents version 2 (`ConfigureShortcuts` added in 2). | Planned: the Linux adapter of the global hotkeys port, later ([ADR-0065](../adr/0065-platform-integration-ports.md), proposed; `TASK.md` 3.3, 11.7). |
| Inhibit portal | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Inhibit.html> | 2026-12-13 | Documents version 3 (flags for logout, user switch, suspend and idle; `QueryEndResponse` added in 3). | Planned: the Linux adapter of the keep-awake port, with the Suspend flag, later ([ADR-0065](../adr/0065-platform-integration-ports.md), proposed). ADR-0065 also reads that GPUI's own `prevent_idle_sleep` uses this portal on Linux. |
| Wayland protocols | Wayland docs: <https://wayland.freedesktop.org/docs/html/>. Releases: <https://wayland.freedesktop.org/releases.html> | 2026-12-13 | Docs: none shown. Releases page: Wayland 1.26 (2026-07-16), wayland-protocols 1.49 (2026-06-07). | Through GPUI only (3.1b, no window opened on Wayland yet). `TASK.md` 4.2 plans capture through the portals and PipeWire, not through Wayland protocols directly. |
| VA-API (libva) | <https://intel.github.io/libva/> | 2026-12-13 | VA-API 2.23.0 in the header: the documentation's release, not a requirement. ADR-0062 sets no minimum libva version yet; the Linux adapter sets it from the entry points it uses. | Planned: hardware encoding on Linux (2.1e.2b, 7.2b; ADR-0062). |
| V4L2 | <https://docs.kernel.org/userspace-api/media/v4l/v4l2.html> | 2026-12-13 | Kernel documentation 7.4.0-rc6. The header says revision 4.5 while the revision history ends at 4.10 (2016-07-15). | Used: the virtual camera's v4l2loopback output (`crates/virtual-camera`, ADR-0016), compiled on CI only and never run against a device (7.9e). Camera capture planned (4.4). |
| DMA-BUF | Kernel: <https://docs.kernel.org/driver-api/dma-buf.html>. PipeWire: <https://docs.pipewire.org/devel/page_dma_buf.html> | 2026-12-13 | Kernel documentation 7.4.0-rc6. The PipeWire page is in the development docs, PipeWire 1.7.0. | Planned: zero-copy interop on Linux (4.6b.2). |

## Hardware encoder vendors

| SDK | Official entry point | Read | Version or date shown | Status in Open Record |
|---|---|---|---|---|
| NVIDIA Video Codec SDK | <https://docs.nvidia.com/video-technologies/video-codec-sdk/> | 2026-12-13 | The index links the latest release and an archive of older ones; the version Open Record targets and the pages it read are in ADR-0018. | Used: NVENC H.264 and HEVC on Windows, loaded from the driver at run time ([ADR-0018](../adr/0018-nvenc-hardware-encoding.md), 2.1e.2a, 7.2a). Other platforms planned (ADR-0062). |
| AMD AMF | Repository: <https://github.com/GPUOpen-LibrariesAndSDKs/AMF>. Wiki: <https://github.com/GPUOpen-LibrariesAndSDKs/AMF/wiki> | 2026-12-13 | See ADR-0062. `LICENSE.txt` on the default branch is MIT (Advanced Micro Devices, Inc.); the repository notes that its FFmpeg components are LGPL-2.1. | Planned (2.1e.2b, 7.2b; ADR-0062). |
| Intel VPL | Specification: <https://intel.github.io/libvpl/latest/index.html>. Repository: <https://github.com/intel/libvpl> | 2026-12-13 | See ADR-0062. The repository states MIT; the GPU runtime covers Iris Xe graphics and newer, and the legacy Media SDK covers older Intel GPUs. | Planned: Quick Sync (2.1e.2b, 7.2b; ADR-0062). `TASK.md` still calls it oneVPL; Intel now names it Intel VPL. |

## Pages that could not be read

- The wayland-protocols repository on freedesktop's GitLab
  (<https://gitlab.freedesktop.org/wayland/wayland-protocols>) answered
  with a bot-protection page. The release number above comes from
  <https://wayland.freedesktop.org/releases.html> instead. The community
  explorer <https://wayland.app/protocols/> (not affiliated with the
  Wayland project) lists `ext-image-capture-source` and
  `ext-image-copy-capture` in the staging phase; that is a lead to check
  against the official repository, not a source.
- <https://docs.pipewire.org/page_dma_buf.html> returned 404; the
  development docs path above was used.
- <https://docs.nvidia.com/video-technologies/video-codec-sdk/latest/index.html>
  returned 404; the versioned pages are the ones ADR-0018 cites.
- <https://intel.github.io/libvpl/> returned an empty page; the `latest`
  path above was read instead.

## Keeping this index current

- Re-read an entry when an ADR starts to rely on it, and record in that
  ADR the page and version it read.
- Move an entry from *planned* to *used* only with the commit and the
  `TASK.md` evidence that the code calls it.
- When a page moves, record the new address here; do not cite
  third-party mirrors or tutorials in its place.
