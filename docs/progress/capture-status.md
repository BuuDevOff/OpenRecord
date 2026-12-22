# Section 4 (capture and GPU pipeline): status against the code

An audit of every item and sub-item of TASK.md section 4 (capture and GPU
pipeline) against the code on `v1/waves`, made on 2026-12-22 during round
5, in the shape of `ui-status.md`. TASK.md describes each item as it
stood when its last lane wrote it; later commits closed several of the
"left:" clauses written there, and this page says which. It does not
tick anything: the boxes in TASK.md stay the lead's and the owner's.

The audit is pinned to `4f650a7` (HEAD when it started). Other lanes were
editing the tree at the same time, so the tests were run on a copy of
`4f650a7` taken with `git archive`, not on the shared working tree. That
commit did not build `openrecord-application` (see "Found while
auditing"), so the copy also holds the three-line fix of `8625606`.

How to read the evidence:

- **re-run** means the named test was run again for this audit on that
  copy; the results are in "Re-run for this audit" at the end. Test
  names are given without their crate.
- **present** means the test or the code was found in the tree and read,
  not run again here. Every live test (`#[ignore]`d: real displays,
  windows, cameras, the hardware GPU or NVENC) is only present: none was
  run for this audit, and no window, display capture, camera or hardware
  GPU device was opened.
- A commit hash names the commit that brought the behaviour in.
- GPU tests ran on the Direct3D 11 WARP adapter only. Several GPU test
  files also try the default hardware adapter when one can be created;
  in the copy their `devices()` helper was pointed at a vendor that does
  not exist, so they ran on WARP alone (see "Re-run for this audit").

Bullets without a number in TASK.md are numbered by their place in the
section: 4.1 Windows, 4.2 Linux, 4.3 macOS, 4.4 cameras and capture
cards, 4.5 cursor, regions and source loss, 4.6 GPU interop, 4.7 the
compositor, 4.8 HDR and pixel formats, 4.9 pacing and device loss, 4.10
protected content. `docs/progress.md` uses the same 4.9 for pacing.

## Sorting rules

Every item is in exactly one of four lists. Items without a letter
(4.2, 4.3, 4.4, 4.7, 4.9, 4.10) are split by the nouns they name, and
each part is sorted on its own.

1. **Done in code**: the code and its tests cover the item, and what it
   needs from real hardware was already seen by the owner or the lead.
2. **Done in code, waiting for hardware, a live run or a platform**: the
   code and headless tests are there; what is left is a run on a real
   display, window, camera or GPU, the owner's look at the running app,
   or Linux and macOS.
3. **Waiting for an owner decision**: code cannot go on, or must not,
   until the owner chooses. A proposed ADR alone does not put an item
   here.
4. **Still lacking code**: some of the item is not written, or is
   written and not reached by the app. The gap is named, with the file
   that would take it where another lane owns that file.

## Summary

| Item | List | What is left |
| --- | --- | --- |
| 4.1 parent | 3 | 4.1c; the rest is in 4.1a to 4.1f |
| 4.1a display capture (WGC) | 1 | |
| 4.1b window capture (WGC) | 1 | |
| 4.1c game capture | 3 | how to capture games without injection |
| 4.1d duplication fallback | 2 | a run on a system without WGC |
| 4.1e window picker | 2 | the menu pressed in the app |
| 4.1f window keys, duplication in the app, pointer | 2 | a live restart, the pointer seen, a system without WGC |
| 4.2 PipeWire and the portal | 4 | not started (a 5-line placeholder) |
| 4.2 X11 fallback | 4 | not started |
| 4.2 compositor restrictions documented | 4 | nothing to document until 4.2 exists |
| 4.3 ScreenCaptureKit | 4 | not started (a 5-line placeholder) |
| 4.3 permission handling | 4 | the consent rule exists; no macOS port answers it |
| 4.3 audio capture | 4 | not started |
| 4.3 OS minimum versions documented | 4 | not written |
| 4.4 Windows enumeration | 2 | a real camera listed |
| 4.4 mode negotiation | 2 | a real camera's modes chosen in the menu |
| 4.4 camera and capture card capture (Windows) | 2 | a real device streamed: the live test is ignored, for the owner |
| 4.4 hotplug and reconnect | 2 | a real device unplugged and plugged back; the device list is polled, no notification source |
| 4.4 Motion JPEG | 2 | decoded by the system's decoder through the source reader; not run on a real device |
| 4.4 V4L2, AVFoundation | 4 | not started |
| 4.5 parent | 4 | see 4.5b and 4.5c |
| 4.5a cursor and multi-monitor (Windows) | 1 | |
| 4.5b resize and source loss (Windows) | 2 | a monitor unplugged and a window resized live |
| 4.5b Reconnect in the app | 4 | the preview reopens no source on request |
| 4.5c region capture (Windows ports) | 2 | the ignored live test |
| 4.5c region on the outputs | 4 | the scene inputs capture the whole display |
| 4.5c Linux and macOS | 4 | not started |
| 4.6 parent | 4 | see 4.6b |
| 4.6a CPU fallback measured | 1 | |
| 4.6b parent | 4 | counts not in the app's metrics or log; 4.6b.2 |
| 4.6b.1 one shared D3D11 device | 1 | |
| 4.6b Windows device bridge | 2 | two real GPUs |
| 4.6b.2 DMA-BUF, IOSurface/Metal | 4 | not started |
| 4.7 parent: transforms, crop, scale, rotation, opacity | 1 | |
| 4.7 blend modes, colour correction, chroma key | 2 | a run on the hardware GPU |
| 4.7 masks on the program canvas | 2 | a recording with a masked layer looked at |
| 4.7 filters on the virtual camera's canvas | 4 | that canvas has no filterer |
| 4.7 skewed, mirrored and nested-clipped items | 4 | not drawn by any canvas |
| 4.7 other filtering (blur, sharpen, LUT) | 4 | not written |
| 4.7a Direct3D 11 program preview | 1 | |
| 4.8 parent | 4 | see 4.8b |
| 4.8a CPU conversion | 1 | |
| 4.8b HDR conversion and metadata | 2 | a hardware GPU run, an HDR display |
| 4.8b HDR in the app | 4 | nothing in the app decodes or tags HDR |
| 4.9 frame pacing and lost-frame counts | 1 | |
| 4.9 GPU device loss recovery | 2 | a real GPU reset |
| 4.9 preview throttling | 2 | a loaded machine; see the pressure line below |
| 4.9 live counts in the UI and the pressure signal | 4 | the app passes no media meters and sets no pressure |
| 4.10 consent and the policy test | 1 | |
| 4.10 protected windows said in the app | 2 | a real protected window |
| 4.10 DRM video and permission prompts | 2 | captured by the owner |

## 1. Done in code

- **4.1a display capture.** WGC display capture (ADR-0008, `6b0e5315`),
  verified live on Windows 11 with three displays as TASK.md says.
  Evidence: `windows::displays::tests::each_display_is_listed_with_its_bounds_and_pixel_size`,
  `windows::session::tests::a_session_without_region_delivers_its_whole_content`
  (re-run); `wgc_live` (present, ignored).
- **4.1b window capture.** WGC window capture (ADR-0076, `6161de2c`),
  titles kept out of logs (`604999e2`), verified live with a window of
  the test's own. Evidence:
  `windows::top_windows::tests::only_visible_uncloaked_titled_windows_of_other_processes_are_listed`,
  `windows::tests::window_ids_carry_the_handle_the_process_and_the_identity`
  (re-run); `wgc_window` (present, not re-run: its three default tests
  open test windows of their own, off screen).
- **4.5a cursor and multi-monitor on Windows** (ADR-0008). Evidence:
  `windows::displays::tests::*` (6, re-run).
- **4.6a CPU fallback measured**: 5.5 ms per 3440×1440 frame in release
  (ADR-0008, `docs/benchmarks.md`); not measured again.
- **4.6b.1 one shared Direct3D 11 device** (ADR-0017, ADR-0018,
  `3639e4fe`, `6d9a995e`, `37fad4a5`). Evidence: `d3d11_device` (12),
  `d3d11_zero_copy` (4),
  `windows::gpu_delivery::tests::delivered_frames_cost_one_gpu_copy_each_and_no_cpu_transfer_on_warp`
  (re-run on WARP). The NVENC side and the 1080p60 recordings are in
  `docs/benchmarks.md` and were not run again.
- **4.7 parent: transforms, crop, scale, rotation and opacity.** The CPU
  reference and the Direct3D 11 compositor (`7fdd1090`, `37fad4a5`),
  with the ADR-0017 tolerance. Evidence: `d3d11_parity` (4),
  `d3d11_compositor` (4), `cpu_scene::tests::opacity_and_source_alpha_blend_over_the_background`
  (re-run on WARP).
- **4.7a Direct3D 11 program preview** (ADR-0030, `1939a256`,
  `c46933b9`). Evidence: `d3d11_preview_parity` (7, re-run on WARP only;
  the hardware variant TASK.md cites was not run).
- **4.8a CPU conversion to I420 and NV12** (ADR-0011, `44872a63`).
  Evidence: `d3d11_parity::fit_conversion_is_bit_exact_with_the_cpu_converter`
  (re-run on WARP).
- **4.9 frame pacing and lost-frame counts** (ADR-0050, ADR-0088,
  ADR-0132, `9236d2fe`, `f45c59b4`). Evidence:
  `canvas_loop::pacing_tests::irregular_timestamps_keep_a_strict_grid_and_every_frame_is_counted`,
  `canvas_loop::pacing_tests::frames_lost_counts_late_frames_and_skipped_slots_but_not_policy`,
  `program_output::pacing_tests::a_running_pipeline_shows_its_pacing_counters_and_lost_frames`,
  `program_canvas::tests::a_full_queue_drops_frames_and_says_so_on_the_next`
  (re-run). Since `94b7f1c4` the program canvas also records frame time
  and capture-to-output through `RenderMetrics` (ADR-0240).
- **4.10 consent and the policy test** (ADR-0132, `fafb97ff`,
  `f57a5fcc`). Evidence: `ports::capture::consent::tests::*` (8),
  `recording::tests::a_display_the_system_refuses_is_never_opened`,
  `protected_content_policy` (2) (re-run). Since this audit the scene
  inputs open through it too (see "Closed by this audit").

## 2. Done in code, waiting for hardware, a live run or a platform

- **4.1d DXGI Desktop Duplication fallback** (ADR-0077, `7f53b3a5`),
  verified live on the primary display. Evidence:
  `windows::duplication::pump::tests::access_lost_recreates_the_duplication_at_once_and_frames_continue`
  and the other 13 `duplication::pump` and `duplication::output` tests
  (re-run; one more `output` test is ignored); `dxgi_dup_live` (present, ignored). Left: a system without
  WGC.
- **4.1e window picker.** `CaptureTargets::windows()` (`971a284f`) and
  the window source's menu; UI tests present, not re-run. Left: the menu
  pressed in the app.
- **4.1f window keys, duplication in the app, pointer.** TASK.md's
  "left: Record and Go Live on duplication" is done in code: `778b0960`
  chooses WGC or duplication behind the display capture port for Record,
  Go Live and the virtual camera, and `e1333d9a` assembles the software
  path on it (`display_backend_tests::duplication_takes_over_where_the_system_lacks_wgc`,
  `both_backends_list_the_same_displays_so_a_scene_opens_on_either`,
  `the_software_path_assembles_on_the_duplication`, present, not re-run:
  `openrecord-desktop` links NVENC). Window keys (`1e6f7fce`,
  `60cf9c30`): `window_keys::tests::*` (14, re-run),
  `wgc_window::a_window_opened_again_is_found_by_its_saved_key`
  (present). The pointer in duplication frames (`e22c8677`):
  `windows::duplication::pointer::tests::*` (7, re-run). Left: a restart
  and the pointer checked live, and a system without WGC.
- **4.4 Windows enumeration.** `MediaFoundationVideoDevices`
  (`c7226ea0`), handed to the source menu by the app (`b5c00676`,
  `main_tests::the_source_menu_lists_video_devices_through_the_backend_of_the_system`,
  present). Evidence: `windows::video_devices::tests::*` (5, re-run);
  `mf_video_devices_live` (present, ignored: no device was listed).
- **4.4 mode negotiation.** ADR-0108 and ADR-0164 (`a77770fc`,
  `675bb5f5`, `a61d28d8`). Evidence: `video_devices::negotiation::*`
  (19) and `video_devices::picker::*` (11) (re-run). Left: a real
  camera's modes chosen in the menu.
- **4.4 camera and capture card capture, hotplug and reconnect**
  (ADR-0271, proposed). `MediaFoundationVideoCapture` reads the chosen
  mode with an `IMFSourceReader` (NV12, or RGB32 from the reader's
  converter for YUY2, UYVY and Motion JPEG) and hands BGRA frames;
  `VideoDeviceFeeds` runs one session per device and mode, shared by
  the previews, Record, Go Live and the virtual camera, follows the
  device through unplug and replug with the link and the polled watch,
  and says a busy device, a privacy refusal or a missing format in
  words. Evidence: `video_devices::feeds::tests::*` (13),
  `scene_sources::inputs::device_tests::*` (4),
  `program_preview::tests::devices::*` (3),
  `program_canvas::device_tests::*` (2),
  `windows::device_capture::tests::*` (6, synthetic NV12 and RGB32
  sample buffers and error codes), the app's
  `preview_media::tests::the_app_shows_cameras_through_one_table_that_opens_nothing_at_startup`;
  all over fakes. Left: `mf_video_device_capture_live` (ignored: it
  opens the first real device), a real unplug and replug, and a hotplug
  notification source (the watch polls once a second).
- **4.5b resize and source loss on Windows.** Evidence:
  `windows::displays::tests::the_watch_reports_a_detached_display_once`,
  `windows::session::tests::a_closed_source_is_reported_once_whoever_notices_first`,
  `windows::session::tests::a_region_session_reports_its_region_leaving_and_coming_back`,
  `region::tests::a_resize_clamps_the_region_and_restores_it_when_the_source_grows_back`,
  `source_status::tests::*` (10) and
  `program_canvas::reconnect_tests::a_reconnect_reopens_the_asked_source_while_the_canvas_runs`
  (re-run). Left: a monitor unplugged and a window resized live.
- **4.5c region capture on the Windows ports** (ADR-0107, `615e3e92`,
  `23ca3d83`, `e7c77fd3`). Evidence: `region::tests::*` (6),
  `windows::d3d::tests::only_the_region_is_read_back_on_warp`,
  `windows::gpu_delivery::tests::a_region_of_the_surface_lands_in_a_pooled_texture_of_its_size_on_warp`,
  `windows::duplication::pump::tests::a_region_capture_delivers_the_region_and_follows_mode_changes`
  (re-run); `wgc_region_live` (present, ignored). The display picker
  places and pictures the displays (`55105e88`, `c13cf24a`;
  `display_pictures::tests::*`, 7, re-run).
- **4.6b Windows transfer counters and device bridge** (ADR-0128,
  `ce12d23c`, `0d1f3fa1`, `39c0b3f1`). Evidence: `d3d11_transfers` (7),
  `d3d11_bridge` (6),
  `windows::session::tests::readbacks_count_their_bytes_and_time_as_the_cpu_fallback_cost`,
  `windows::duplication::tests::readbacks_count_as_the_duplication_cost`
  (re-run on WARP). Left: two real GPUs (two devices on the RTX 3090 Ti,
  the AMD iGPU to the NVIDIA GPU).
- **4.7 blend modes, colour correction and chroma key** (ADR-0103,
  ADR-0127, ADR-0198). Evidence: `d3d11_blend` (3), `d3d11_filters`
  (6), `d3d11_scene_filters` (4), `d3d11_preview_blend` (1),
  `d3d11_preview_effects` (2), `kept_filter_copies` (2), and the
  `blend::tests` and `filters::*` unit tests (re-run on WARP). The
  program canvas filters its layers (`program_canvas::effects`, 3,
  re-run). Left: a run on the hardware GPU.
- **4.8b HDR conversion and metadata** (ADR-0105, ADR-0238). Since
  TASK.md was written: MaxCLL and MaxFALL measured and the tone mapping
  peak read from metadata (`292d6638`), full-range NV12 canvases on the
  CPU and Direct3D 11 (`9d53d9a5`), an HDR source drawn on an SDR canvas
  on WARP (`5f4cdcac`). Evidence: `d3d11_hdr_parity` (4),
  `d3d11_full_range` (4), `hdr::light_level::tests::*`,
  `hdr::p010::tests::*`, `hdr::gamut::tests::*` (re-run on WARP).
  Left: the hardware GPU and an HDR display.
- **4.7 image masks on the program canvas** (`51dd910`, closed by this
  audit, below), where the canvas has a filterer: in the app, the scene
  canvas on the NVENC device behind Record and Go Live
  (`apps/desktop/src/recording/windows.rs`, `device_canvas`). Evidence:
  `program_canvas::mask_tests::a_mask_image_is_loaded_once_and_given_to_the_filters`
  and the two other `mask_tests`, with a fake composer and filterer;
  a CPU mask image among GPU sources on the Direct3D 11 compositor in
  `d3d11_scene_filters::filtered_scenes_match_the_cpu_reference_on_warp_at_three_sizes`
  (re-run on WARP). The app's `D3d11Filterer` itself was not run. Left:
  a recording of a masked layer looked at.
- **4.9 GPU device loss recovery** (ADR-0106, `dbbe6a03`, `6e4addb4`).
  Evidence: `device_loss::tests::*` (10), the `recovering_preview` unit
  tests (4) and `d3d11_recovering_preview` (1) (re-run on WARP). Left: a real GPU
  reset.
- **4.9 preview throttling** (ADR-0106, `d5f55e2d`). Evidence: the
  `preview_throttle` unit tests (15, re-run). Left: a loaded machine; the
  app's throttle follows the preview's own render times only (4.9
  below).
- **4.10 protected windows said in the app.** TASK.md's "left: the probe
  in the app" is done: `708f1523` reads a window's display affinity and
  `750580ba` hands it to the source statuses
  (`main_tests::window_sources_are_checked_for_content_protection`,
  present; `windows::protection::tests::*`, 2, and
  `source_status::tests::an_open_window_says_when_the_system_draws_it_black_or_leaves_it_out`,
  re-run). Left: a real protected window.
- **4.10 DRM video and permission prompts.** The rule is written
  (ADR-0132); a DRM video and a permission prompt can only be captured
  by the owner. They are not in list 3: ADR-0132 already chose to record
  protected content as the platform delivers it and never to work around
  it, and nothing in the code waits on a further choice; what is left is
  the owner's run.

## 3. Waiting for an owner decision

- **4.1c game capture**, and with it the 4.1 parent. ADR-0132 and
  `protected_content_policy` rule out injection into another process
  (`CreateRemoteThread`, `SetWindowsHookEx` and the like) "unless this
  ADR changes". A game capture adapter is either a WGC window capture
  with game-specific handling, which adds little to 4.1b, or a hook,
  which needs the owner to change that rule. Which of the two, and on
  which games compatibility is tested, is the owner's call.

## 4. Still lacking code

- **4.2 Linux** (PipeWire with xdg-desktop-portal, the X11 fallback, the
  compositor restrictions documented). `crates/capture/src/linux.rs` is
  a 5-line placeholder; nothing to document until it exists.
- **4.3 macOS** (ScreenCaptureKit, permission handling, audio capture,
  the minimum versions documented). `crates/capture/src/macos.rs` is a
  5-line placeholder. The consent rule (`open_with_consent`) is
  platform-neutral and waits for a port that answers
  `permission_state` on macOS.
- **4.4 V4L2 and AVFoundation.** Not written.
- **4.5b Reconnect in the app.** The UI greys Reconnect out with
  "Reconnecting is not available in this build"
  (`crates/ui/src/views/production/scenes/source_status.rs`): the
  program preview does not reopen a source on request. The program
  canvas can (`program_canvas::reconnect_tests`); the preview's side
  belongs to the capture lane (`program_preview*`).
- **4.5c the region on the outputs.** A display source's region is
  saved (scenes format 7) and edited from the display picker, but
  `services/scene_sources/inputs.rs` opens the whole display and nothing
  between it and the canvas crops to `Source::region` (neither the
  domain's render list nor the UI's preview reads it), so the preview,
  Record, Go Live and the virtual camera all show the whole display.
  Either the inputs open through `RegionCapturePort::open_region` (the
  composition root would hand the inputs a region port next to the
  capture port) or the render list crops the layer to the region.
- **4.5c Linux and macOS.** Not started.
- **4.6b counts in the app.** `D3d11Device::transfers()` and the capture
  sessions' readback counts are not read by the app's metrics or written
  to its log (no reader in `apps/desktop`).
- **4.6b.2 DMA-BUF and IOSurface/Metal.** Not started.
- **4.7 filters on the virtual camera's canvas.**
  `apps/desktop/src/recording/windows/camera.rs` builds its
  `ProgramCanvas` without `with_filterer`, so the virtual camera draws
  every layer unfiltered and unmasked (in its blend mode). The file
  belongs to the app-wiring lane: its GPU canvas would take
  `.with_filterer(Arc::new(filterer::D3d11Filterer::new(Arc::clone(device), canvas)))`
  as `device_canvas` does, behind its `ReadBack`.
- **4.7 skewed, mirrored and nested-clipped items.** A compositor layer
  is a rectangle with a rotation; an item whose transform skews or
  mirrors one axis, or that a nested scene's edge cuts, is not drawn
  (`services/scene_sources/layers.rs`, `Skipped::Unsupported` and
  `Skipped::Clipped`), and says so. Rotation itself is drawn and tested
  (`d3d11_parity`, layers at 30 and -15 degrees).
- **4.7 other filtering.** No blur, sharpen or LUT filter exists.
- **4.8b HDR in the app.** Nothing in `apps/desktop` decodes P010,
  tone-maps or writes HDR metadata; every source is described with
  `supports_hdr: false`.
- **4.9 live counts in the UI and the pressure signal.** The ports exist
  (`MediaMeters`, `RenderMetrics`, `359d9c89`) and the telemetry keeps
  frames lost by stage (`ad4a00ef`), but `apps/desktop/src/main.rs`
  leaves `UiServices::media_meters` on `NoMediaMeters`, and
  `apps/desktop/src/preview.rs` builds the throttle with a
  `PreviewPressureSignal` nothing sets ("Nothing sets the pressure
  yet"). The app-wiring lane owns `main.rs`.

## Found while auditing

- `4f650a7` does not build `openrecord-application`: `inputs.rs` matched
  `SourceKind::AlertWidget`, which the committed domain did not have
  yet. `8625606` took the arm out again, `4caefc2` added the source
  kind and `1d8adeb` brought the arm back.
- Before this audit the consent gate missed most of the app's captures.
  With an NVENC device, Record and Go Live open a `ProgramCanvas`, and so
  does the virtual camera; its source is a canvas and needs no
  permission (`permission_for(Canvas)` is `None`), and the displays and
  windows themselves were opened by the scene inputs with a bare
  `capture.open`, as were the preview's. Only the software path, which
  records the primary display without a scene, went through
  `Recording::start` and so through the gate. TASK.md 4.10's "captures open
  only through `open_with_consent` in `Recording::start` and the program
  pipeline" was true of the code it names but not of the captures the
  app makes. Closed below.
- `crates/application/src/ports/capture/consent.rs` calls protected
  content "TASK.md 4.9"; by place it is the tenth bullet (4.10 here),
  while `docs/progress.md` uses 4.9 for pacing.
- Several GPU test files (`d3d11_parity`, `d3d11_compositor`,
  `d3d11_transitions`, `d3d11_preview_parity`, `scene_composer`, and
  `gpu`'s `d3d11_device`) always try the default hardware adapter after
  WARP, with no switch to keep them on WARP. On a machine where they
  must stay off the hardware GPU they can only be run with their
  `devices()` edited, as here.

## Closed by this audit

- **4.10, the scene's displays and windows open with consent**
  (`3d3eaf7`).
  `services/scene_sources/inputs.rs` now opens a display or window of
  the scene through `open_with_consent`: when the system refuses screen
  capture nothing is opened and the source says "The system does not
  allow displays to be captured." (or windows), asked once and never
  tried another way. This covers the preview, the program canvas behind
  Record and Go Live, and the virtual camera. Tests:
  `scene_sources::inputs::consent_tests::a_refused_screen_capture_opens_nothing_and_says_so`
  (it fails with the bare `open` put back) and
  `a_granted_or_unanswered_permission_opens_the_source_once`. On Windows
  both capture ports answer Granted for screen capture where they are
  chosen, so nothing changes for the app there.

- **4.7, image masks on the program canvas** (`51dd910`). Before, the
  canvas passed no mask image to its filters, so Record, Go Live and the
  virtual camera drew an image-masked layer unmasked while the preview
  masked it (`8c850fe5`). The canvas now decodes each mask image its
  scene names once, on a helper thread, with its own still image loader
  (no new wiring: `CanvasPorts::images` was already there), and appends
  it to the sources its filterer reads. Tests:
  `program_canvas::mask_tests::a_mask_image_is_loaded_once_and_given_to_the_filters`
  (it fails with the mask lookup put back to none),
  `a_mask_image_that_cannot_be_read_leaves_the_layer_unmasked`,
  `without_a_filterer_no_mask_image_is_loaded`. The loader is a smaller
  copy of the preview's `program_preview/masks.rs` (no waker: the canvas
  thread polls every slot); that file belongs to the capture lane, so
  the two were not merged. The commit message says Record, Go Live and
  the virtual camera; in the app only the NVENC scene canvas has a
  filterer, so the virtual camera still draws no mask (list 4).

## Re-run for this audit

On a copy of `4f650a7` (`git archive`) with `8625606`'s fix, Windows 11,
debug build, Direct3D 11 on WARP only. In that copy the `devices()`
helpers of `d3d11_parity`, `d3d11_compositor`, `d3d11_transitions`,
`d3d11_preview_parity`, `scene_composer` and `d3d11_device` asked for
`AdapterPreference::Vendor(0xFFFF)` instead of `Default`, so their
hardware variant was skipped.

- `cargo test -p openrecord-gpu --lib --test d3d11_bridge --test
  d3d11_device --test d3d11_transfers`: 32, 6, 12 and 7 passed, 0
  failed.
- `cargo test -p openrecord-compositor` with `--lib` and every test file
  but `d3d11_measure`, `d3d11_preview_measure` and `bench_filters`: 177
  unit tests passed (2 ignored), and 23 files passed in full (cpu_stinger
  7, cpu_transitions 7, d3d11_blend 3, d3d11_compositor 4, d3d11_filters
  6, d3d11_full_range 4, d3d11_hdr_parity 4, d3d11_parity 4,
  d3d11_preview_blend 1, d3d11_preview_effects 2, d3d11_preview_parity
  7, d3d11_preview_transitions 2, d3d11_recovering_preview 1,
  d3d11_scene_filters 4, d3d11_stinger 2, d3d11_transitions 3,
  d3d11_zero_copy 4, kept_filter_copies 2, preview_effects 3,
  preview_transitions 2, scene_composer 2, scene_effects_pipeline 1,
  studio_program 1), 0 failed.
- `cargo test -p openrecord-capture` with `--lib` and every test file
  but `wgc_window`: 101 unit tests passed (1 ignored), fuzz_image_files
  1, protected_content_policy 2, slideshow_folder 1, stinger_folder 1
  passed; the live files (`dxgi_dup_live`, `mf_video_devices_live`,
  `wgc_gpu_live`, `wgc_live`, `wgc_region_live`) hold only ignored
  tests, none run.
- `cargo test -p openrecord-application --lib`, with this audit's
  change: 1498 passed, 0 failed; `cargo clippy -p openrecord-application
  --all-targets -- -D warnings` clean.

With `51dd910` on the shared working tree (other lanes' uncommitted
changes in it): `cargo test -p openrecord-application --lib` 1600
passed, 0 failed; `cargo clippy -p openrecord-application --all-targets
-- -D warnings` clean.

Not run: `wgc_window` (opens test windows), every ignored live test,
the two measure files and the filter benchmark (hardware GPU or long
timings), and the `openrecord-desktop` tests cited above.
