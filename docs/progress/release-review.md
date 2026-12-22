# Release review: unchecked tasks, issues, licensing and release gates

This is the review that `TASK.md` section 16 asks for: "Review all unchecked
tasks, open issues, licensing and release criteria; do not silently drop
scope". It sorts every unchecked box of `TASK.md` into one of six lists,
says what is still needed for each one, and ends with the shortest path to
each release gate. It ticks nothing. The boxes in `TASK.md` belong to the
lead and the owner.

- **Pinned to** `786ab73a` on `v1/waves` (the same line as `main`), on
  2026-12-22. Other lanes were committing while this review was written.
  Where a commit landed during the review and changed an item, the item
  cites it. Anything later is not described here.
- **Read for it:** `TASK.md` (all 239 unchecked boxes, with their
  "Done so far" notes); the audits `docs/progress/capture-status.md`,
  `ui-status.md`, `scenes-status.md` and `audio-status.md`;
  `docs/progress.md`; the status and "Consequences" or "Not done" sections
  of the ADRs the entries cite; and the code at the pinned
  commit, mainly what `apps/desktop` builds and what `UiServices::in_memory`
  (`crates/ui/src/services.rs`) leaves as a stand-in. When the code and a
  note disagree, the code wins. TASK.md notes and the four audits are
  already behind the code in several places, and the items say where.
- **Not run for it:** no test, no build and no app. The only commands run
  were read-only: `git`, `gh` (issues, runs, releases), and `cargo deny`
  (see "Licensing state"). A "test" named below was found in the tree, not
  run again here. A "lane at work" is a wiring lane that this round's brief
  names (settings backup, OAuth, monitor output, chat, plugins, region
  capture, Instant Delay); for some of them, their uncommitted files were
  also seen in the shared tree.

## How the boxes are sorted

Each box is in exactly one list. It goes in the first list, in the order
A, B, C, D, E, F, that holds part of what still keeps it open:

- **A** Code that agents can write and test on this Windows machine
  (Windows 11, NVIDIA RTX 3090 Ti, Direct3D 11 WARP for GPU tests, no
  devices opened), apart from wiring alone. Documentation work counts here
  too.
- **B** Built and tested, and the only code left is the wiring into the
  app: the composition root (`apps/desktop`) or one `UiServices` field.
- **C** The next step waits for an owner decision: an ADR to accept, a
  question named in an ADR, a new dependency or tool, or a repository
  setting.
- **D** Only a run on hardware or a live run is left (the owner's look at
  the running app included). The hardware is named.
- **E** Only Linux or macOS is left.
- **F** Only accounts, signing, a published release or a legal review is
  left.

A parent box is sorted by the same rule over everything still open under
it. The later blockers of a box are named in its entry ("Then D: ...").
Lines and labels:

- Each entry gives the item's ID (or, for a bullet without a number, its
  number by place in its section, as the audits do), its opening words,
  and its line in `TASK.md` at the pinned commit.
- In section 6, the bullet after 6.6 has no number in `TASK.md`; it is
  called 6.6' here, as in `audio-status.md`. The next one is 6.7, the
  number its own children use.

Two kinds of box fit no list on their own. They are kept in the lists,
tagged, so the counts stay A to F:

- *standing rule*: the rules of section 0 (and 1.8, 2.3, 2.3b) stay open
  by design (section 0's note). They are in C: whether a standing rule is
  ever ticked is the owner's call.
- *candidate to tick*: nothing named in code or in the item is left. They
  are in the list of the only check that is still open, or in C when none
  is, for the lead to tick or to name what is missing.

## Summary

| List | Boxes | Of which standing rules | Of which candidates to tick |
| --- | ---: | ---: | ---: |
| A. Code left that agents can write on this Windows machine | 93 | 0 | 1 |
| B. Built and tested, waiting only for wiring into the app | 29 | 0 | 0 |
| C. Waiting for an owner decision | 57 | 11 | 3 |
| D. Waiting for hardware or a live run | 39 | 0 | 2 |
| E. Waiting for Linux or macOS | 16 | 0 | 0 |
| F. Waiting for accounts, signing, a release or a legal review | 5 | 0 | 0 |
| **Total** | **239** | **11** | **6** |

## CI state

This affects every gate, so it comes first.

- The last `ci` run on `main` that completed green is on `dc825184`
  (2026-12-21 22:25 UTC, run 50914024962), 1153 commits before the
  pinned commit. Of the 697 `ci` runs on `main` since then (`gh run list
  --workflow ci --branch main --limit 1000`, at the time of writing), 567
  were cancelled (each push cancels the run before it), 129 failed and 1
  was pending; none passed. The latest failure
  (run 51019836182, on `77a7cb22`) stopped at `cargo check` on all three
  systems: the locale keys `StatusRepairAtStartup` and `LanguageMemory`
  were used but not defined. The keys were later replaced by `e37dc896`
  (ADR-0249). This review did not check that the pinned commit builds.
- The latest full local gate on `main` that the lead recorded (`66217351`,
  `docs/progress.md`) gave 5400 passed and 6 failed, which were later fixed
  or are timing tests that pass alone.
- `cargo-deny` (CI, cargo-deny 0.20.2) passed on `d13beaed` (run
  51032286381, 2026-12-22 10:18 UTC), with 43 duplicate-version warnings.

So no CI run proves that the work of rounds 1 to 8 passes on Linux and
macOS. Several items below wait for "a pass on the Linux CI runner", and
that cannot happen while each push cancels the run in progress.

## A. Code left that agents can write on this Windows machine

93 boxes.

- **2.6** Define domain entities, use cases, inbound/outbound ports, adapters and ... (line 83). Open through 2.6c (A) and 2.6d (A).
- **2.6c** Use cases and the remaining ports (line 86). 2.6c.1 ticked; open through 2.6c.2.
- **2.6c.2** Scene and streaming use cases; audio, streaming, recovery, storage ... (line 88). Both sub-items ticked (2.6c.2a, 2.6c.2b), and services exist for scenes, streaming, recovery, storage, platform and plugins (`crates/application/src/services.rs`). One piece of ADR-0063 is still not built: the `library.json` index (ADR-0228, "Consequences"). Next: build it, or the lead ticks the box if the index is out of scope.
- **2.6d** Adapters for the storage, platform and plugin ports of ... (line 91). Adapters that exist: Windows toasts (`crates/platform/src/toast.rs`), global hotkeys (`crates/platform/src/hotkeys.rs`), recycle bin, volume space (`crates/storage/src/volume_space.rs`), the settings archive (`FsSettingsArchive`) and the plugin host (`crates/plugins`). No OS adapter yet for keep-awake (`StayAwake` has only `crates/application/src/stand_ins/platform.rs`) or system permissions. Next: those two Windows adapters; then wire the system notifier and global hotkeys (`apps/desktop/src/main.rs` sets neither).
- **3.2** Implement capability detection and graceful fallback for unsupported GPU ... (line 112). Probes and the report are in the app since `cc98d7bb` (ADR-0167). `capabilities::plan` picks capture, render, encoder and surface paths, but no pipeline reads that plan (`docs/progress/ui-status.md`, 4.2). Next: make the Record, Go Live and preview builders follow the plan. Then D: the Direct3D 11 and NVENC probes run once on hardware; E: Linux and macOS probes.
- **3.5** Implement localization infrastructure (English/French initially), keyboard navigation, screen-reader support ... (line 117). The catalog covers most views. The language choice is now kept (preferences format 20; `a263080c`, `e37dc896`; ADR-0249). Reduced motion and high contrast follow Windows (ADR-0157, ADR-0161). Next: move the files still listed in `NOT_COVERED` (`crates/ui/src/locale/coverage_tests.rs`) onto the catalog: parts of Production, Destinations, Hotkeys, the projector, the notification centre. Then C: a native French speaker reviews the tables; D: screen-reader checks (Narrator); E: reduced transparency, contrast and motion on Linux and macOS.
- **4.4** Implement camera/capture card enumeration, format negotiation, hotplug and reconnect ... (line 129). Enumeration through Media Foundation is in the app (`b5c00676`), along with mode negotiation and the hotplug link (ADR-0108, ADR-0164). No camera capture session exists, so the scene inputs say video devices are not available yet; Motion JPEG is not decoded. Next: a Media Foundation source-reader capture session behind the capture port, tested with fakes, and MJPEG decoding. Then D: the owner's webcam and capture card; E: V4L2 and AVFoundation.
- **4.7** Implement GPU compositor: transforms, crop, scale, rotation, opacity, blend ... (line 139). Done: transforms, blends, colour correction, chroma key and masks, on the CPU and Direct3D 11, with the program canvas filtering (capture-status lists 1 and 2). Left in code: no filterer on the virtual camera's canvas (`apps/desktop/src/recording/windows/camera.rs`, wiring); skewed, mirrored and nested-clipped items are not drawn (`Skipped::Unsupported`, `Skipped::Clipped` in `services/scene_sources/layers.rs`); no blur, sharpen or LUT filter. Then D: a run on the hardware GPU.
- **4.8** Implement SDR/HDR negotiation, color spaces, transfer functions, tone mapping ... (line 141). 4.8a ticked; open through 4.8b.
- **4.8b** HDR (P010, PQ/HLG), tone mapping, full range and GPU ... (line 143). P010, PQ, HLG, tone mapping, full range and HDR metadata exist on the CPU and Direct3D 11 (ADR-0105, ADR-0238; `d3d11_hdr_parity` and `d3d11_full_range` on WARP). Nothing in `apps/desktop` decodes P010, tone-maps or tags HDR; every source says `supports_hdr: false`. Next: an HDR display source path in the capture adapter and the program canvas. Then D: the hardware GPU and an HDR display.
- **5.2** Implement sources: display, window, game, camera, capture card, image ... (line 150). Kinds in code: display, window, image, colour, text, slideshow, video file (ADR-0193), audio file (ADR-0173), chat and alert widgets (ADR-0232, ADR-0239). Since `40fd8952` the preview plays videos and folders. Left in code: a camera capture session (4.4); video file sound; a screen that adds an audio file; chat and alert widgets drawn through the scene inputs (ADR-0239: "the scene inputs and the program canvas do not draw alert widgets"); media playlist (not started). C: game (4.1c), browser (5.3), network source (protocols, NDI is proprietary). Plugin source waits for section 12.
- **5.2a** Source kinds as data for display, window, video device ... (line 151). Left: a camera capture session (see 4.4). Everything else in it is in the app (`docs/progress/scenes-status.md`).
- **5.4** Implement source inspector, filters, snapping, guides, safe areas, transform ... (line 154). Since `af5815cd` the inspector is mounted in Production. Statuses, safe areas, the rotation knob and item keys are in the app. Left in code: a numeric transform editor and moving several items at once (not started, scenes-status list 4). Then D: a look on screen.
- **5.5** Implement independent PC-only, mobile-only, dual-canvas and custom canvas modes ... (line 157). `CanvasSet` with PC only, Mobile only, Dual and Custom (ADR-0130), saved and edited in Settings > Video. The NVENC program composes the first enabled canvas (`b238574a`, `a484e60f`). Next: one program canvas per enabled canvas on the running pipeline, and a Mobile launcher (a Mobile recording is refused today). Then C: the owner's look at the defaults.
- **5.6** Share capture resources across canvases; allow independent layout, crop ... (line 158). `SharedCaptures` and `SharedCapturePort` exist (ADR-0130, ADR-0194). Left: the canvas plan on the running pipeline, sending each destination to a canvas (9.4b), and cameras that cannot be opened twice (scenes-status list 4).
- **5.7** Implement per-canvas preview enable/disable, fullscreen projector, preview/program studio mode ... (line 159). The preview switch and the projector exist (ADR-0166) but the app uses neither (`CanvasPreviews` unused; no `ProjectorHost`). Open also through 5.7a (A) and 5.7b (A).
- **5.7a** Studio mode (owner request, 2026-12-21), as in OBS: a ... (line 160). Studio mode with a Program view and shared captures is in the app (ADR-0194; `e1c4c9bd`, `cb7f1458`). Left (scenes-status list 4): the Mobile Program; the virtual camera and `{scene}` following the Program; a control that chooses the stinger folder; studio state saved; Preview edits kept off the Program; a transition picker.
- **5.7b** Transitions for studio mode and scene switches on both ... (line 161). Cut, fade, wipe and stinger exist on the CPU and Direct3D 11 (ADR-0079, ADR-0141, ADR-0195). `d13beaed` composes studio fades and wipes through a transition port, and since `786ab73a` the program canvas mixes them; whether the app's NVENC canvas is given that renderer was not checked. Left (scenes-status list 4): fades and wipes seen on Record and Go Live in the app (a cut before these commits), a stinger setting, and the preview's Direct3D 11 transitions in the app. Then D: the frame time measured again on an idle GPU.
- **5.8** Test simultaneous canvases and single-canvas mode without unnecessary rendering ... (line 163). The canvas plan's tests over fakes (ADR-0130). Next: the same checks on the running pipeline once 5.5 runs one canvas per enabled canvas. Then D: hardware.
- **6.1** Advanced audio track mapping (owner specification, 2026-12-12) (line 166). Most of 6.1 is ticked. Open: 6.1i (B), 6.1j (D), 6.1k (E), 6.1q (C), 6.1t (D), 6.1v (D), 6.1x (A), 6.1z (C).
- **6.1i** Separate monitoring, recording, live streaming and VOD routing (line 175). Separation of mixes is tested (`output_mixes`, `source_monitoring`). The VOD track goes to Twitch over Enhanced RTMP (ADR-0181; `crates/streaming/src/transport.rs` reads `rtmp_audio_tracks`), and the matrix names a monitoring bus that feeds an output (`a6396ae0`). The monitor output is built (ADR-0199), and since `20559193` `MonitorOutputs` owns it behind a feedback guard and reopens it on device changes. Left in code: no editor picks the monitoring device (`set_monitoring_device` has no caller in `crates/ui`). Then B: `apps/desktop` builds `MonitorOutputs` (the round's monitor-output lane); D: `wasapi_render_live` and listening.
- **6.1x** Real-time routing graph engine: input, processing, routing and output ... (line 190). The engine runs splitter, merger, sidechain and conditional nodes and the latency delays (ADR-0200). Left (audio-status): those kinds in the routing document, its storage and the editor; `set_condition` called by the recording and Go Live paths; tap timestamps moved back by the common latency. Then D: a listening check.
- **6.2** Enumerate and capture microphones, system audio, application audio and ... (line 193). 6.2a ticked. Open through 6.2b (D) and 6.2c (A).
- **6.2c** Per-application audio; PipeWire/PulseAudio and CoreAudio backends (line 196). `WasapiBackend::applications()` and process-loopback streams (`open_application`, ADR-0201) exist; the app neither offers nor opens an application source. Next: an application input in the routing and the sources menu, opened through the backend. Then D: `wasapi_streams_live --ignored`; E: PipeWire, PulseAudio and CoreAudio.
- **6.10** Implement audio device hotplug, reconnect, buffer size configuration, monitoring ... (line 214). 6.10a ticked; open through 6.10b.
- **6.10b** Buffer size configuration, monitoring latency and feedback prevention; hotplug ... (line 216). The Devices panel (ADR-0183), WASAPI periods (`open_with_period`, ADR-0201) and the monitor output (ADR-0199) exist. `AudioDeviceSettings` has no implementation outside the UI's test double: `audio_devices` stays `NoAudioDeviceSettings` in the app, the source plan has no buffer field, and the engine opens streams without a period (audio-status, 6.10). Next: that adapter and the buffer field through the engine. Then B: the monitor output; D: `wasapi_details_live` and hotplug on real hardware.
- **7.3** Implement bitrate control, quality presets, CBR/VBR/CQP or equivalent, GOP/keyframes ... (line 231). 7.3a to 7.3c ticked. The shared settings check and rav1e CBR exist (ADR-0097, ADR-0245). Output encoder settings are modelled and kept in memory (`c23b629e`), and they are saved in preferences format 23 (`93e9ecd8`). ADR-0245 "Consequences" says the stream plan (`apps/desktop/src/recording/plan.rs`) still uses constants. Next: NVENC on the shared check, and the plan reading the saved settings. Then D: an external decode of the new rav1e streams, and hardware encoders.
- **7.5** Implement MP4/fMP4, MKV, WebM and MOV muxing with explicit ... (line 238). 7.5a to 7.5i ticked; open through 7.5j.
- **7.5j** Recordings into MP4, MOV, MKV or WebM. Recovery now ... (line 248). fMP4, MKV and WebM recordings with named refusals, the container setting, and a remux to classic MP4 (ADR-0123, 0149, 0177). Next: ffprobe checks of rav1e MKV and WebM recordings written by the program recorder (ffprobe 9.1 is on this machine; `crates/muxing/tests/playback_ffprobe.rs` is the pattern). Then D: the same with NVENC.
- **7.6** Implement independent recording/stream encoder profiles, shared encoded packets only ... (line 249). The hub, the fan-out and timestamp guards exist (ADR-0100, 0124, 0146). Left: the app's pipeline on the hub (one canvas feeding its own recording and stream encoders), the guard's counts in the app's recording report and UI, and the split recording path. Then D: a run on the NVIDIA GPU.
- **7.7** Implement output lifecycle, flush, cancellation, reconnect and error propagation ... (line 251). A failing recording stops alone while the stream goes on, NVENC Record included (round 3). ADR-0246 adds an output stall limit and a sharing check, which Record uses since `2e1eae54` to run on the stream's encoder or its own. Left: the rav1e recording path, a stream that ends once every destination has failed for good, and a review of flush and cancellation.
- **7.9** Virtual camera output: the program output exposed as a ... (line 256). 7.9a to 7.9c and 7.9h ticked. Open: 7.9d (D), 7.9e (E), 7.9f (E), 7.9g (A).
- **7.9g** Feed the virtual camera from the program output once ... (line 263). The feed composes the program only while watched, wired in the app (ADR-0180, `502e79ec`). Left in code: it shows the active scene, not the studio Program, and its canvas has no filterer (see 4.7). Then D: the owner checks it in other applications.
- **8.1** Implement recording start/pause/resume/stop, configurable naming, output directory, file splitting ... (line 267). 8.1a to 8.1e ticked; open through 8.1f.
- **8.1f** Configurable naming, file splitting, canvas and track selection (line 270). Naming tokens, splitting on both pipelines and canvas and track selection are in the app (ADR-0082, 0083, 0176, 0191). Left: recording the Mobile canvas and Both (refused; no Mobile launcher), and converting split parts with the remux. Then D: NVENC split runs.
- **9.3** Implement OAuth/PKCE where supported, manual stream keys, secure credential ... (line 302). OAuth with PKCE, refresh, revocation and tokens in the credential store are built (ADR-0189; `crates/application/src/services/oauth.rs`, `crates/updates/src/oauth/`). The Accounts page says sign-in is not built and keeps every Connect disabled (`crates/ui/src/views/settings/accounts.rs`), and `apps/desktop` builds no OAuth service. Next: sign-in on the Accounts page over the OAuth service; then B: the composition root (the round's OAuth wiring lane). Then F: the owner's registrations (`docs/accounts/oauth.md`) and a real sign-in; D: 9.3a.
- **9.4** Implement independent destination activation, canvas assignment, codec/bitrate/FPS/audio profile, start/stop ... (line 307). 9.4a ticked; open through 9.4b.
- **9.4b** Canvas assignment, per-destination codec, bitrate, frame rate and audio ... (line 309). Stream profiles per destination are saved, checked and edited (ADR-0178). Go Live applies the bitrate cap and the codec, and the app hands its encoders to the check (`f59896e9`). Next: stream each destination's canvas, frame rate and audio profile. Then D: a stream with sound from the app to a real server.
- **9.6** Implement local direct fan-out and optional user-configured relay; estimate ... (line 312). The upload estimate and the optional relay are used by Go Live (ADR-0179, `91cedf46`). Left: a Settings page for the upload figure and the relay (nothing edits `upload.json`), and 9.6c. Then D: a real relay.
- **9.8** Implement provider metadata/title/category where official APIs permit; respect platform ... (line 318). A title and category per destination, request builders for Twitch, YouTube and Kick, and a terms check whose table is empty (ADR-0190). Next: an HTTPS sender behind the OAuth sign-in. Then C: the owner fills `METADATA_APIS` and the terms table from official pages; F: real accounts.
- **10.1** Implement provider chat adapters using authorized APIs; document unavailable ... (line 323). A chat provider port and an anonymous Twitch reader over IRC with TLS (ADR-0214; `crates/streaming/tests/twitch_chat.rs` on loopback). Next: the other providers and writing, per `docs/accounts/chat-providers.md`. That page was written from memory and is marked to verify (C: the owner). D: a run against Twitch.
- **10.2** Implement unified Chat Global with per-message platform badge, timestamps ... (line 324). 10.2a ticked. The Production chat drawer shows Chat Global (`ea8e87ab`; ADR-0232), and the service joins the chats of enabled destinations (`898118d6`). The app still builds `ChatService::default()` with no provider (`UiServices::in_memory`), and a wiring lane is at work. Left in code: avatars and emote pictures (emotes are drawn as codes; `crates/ui/src/views/production/chat/mod.rs`).
- **10.5** Implement native chat widget editor: fonts, colors, opacity, background ... (line 328). Widget editors for the chat and alert widgets are in the item menu (`5f9ec28b`, ADR-0239). ADR-0239 lists what is not built: animations, the platform filter edit, per-canvas layout. Next: those.
- **10.6** Implement alert widgets and preview/test events; sanitize untrusted content ... (line 329). Alerts are modelled, paced, sanitized and drawn, and test alerts reach the views (ADR-0239; `77a7cb22`, `1cdcf54f`). Chat text is sanitized and outgoing messages are rate-limited (ADR-0214). Not built (ADR-0239): the scene inputs and the program canvas do not draw alert widgets, and no provider produces alerts. Next: draw alert widgets through the scene inputs. Then B: one `AlertService` for the views and the canvas in the app.
- **11.6** Implement bottom transport controls: stream, record, replay, screenshot, timers ... (line 359). Transport, timers, Replay, Screenshot, Library and the readout are in the app (ADR-0148, ADR-0162). Since `85d16cac` the optional Instant Delay quick control is in the transport bar. Left in code: dropped frames and encoder load have no reading the app can take without blocking, and the output figures are not in the Performance panel (ADR-0240 proposes the producers). Then D: a look on screen.
- **11.7** Implement Settings categories: general, accounts, destinations, output, recording, recovery ... (line 363). Every category has a page. Since round 6 the backup section shows on the Advanced page (`bf546046`) and the Recovery page has controls (ADR-0249). The Output page's encoder section is in progress (`873b8cf6`, `1b472567`). Left in code: an editable Output page saved to the preferences (ADR-0245), and the Plugins and Instant Delay pages fed by real services in the app. Then D: a look on screen; F: 11.7f.
- **11.9** Implement Marketplace browsing, search, categories, installed plugins, permissions, updates ... (line 377). The Marketplace tab is a placeholder (`crates/ui/src/views/marketplace.rs`). Settings > Plugins lists installed plugins (`9efed92e`), and packages install, update and roll back (`ec53054b`, ADR-0233). Next: installed plugins, permissions, updates and uninstall in the tab, over a local registry index. Then C: ADR-0233's registry operator, key custody and a network registry source; F: a hosted registry.
- **11.10** Validate UI at 720p/1080p/1440p/4K and multiple DPI settings; test ... (line 379). Layout at four displays and four scales, keyboard-only flows and layout persistence are tested headless (11.10a to 11.10e ticked). The mixer-strip overlaps those tests found (clip over pan, trim over mute and clip) have no fix in the log. Next: fix them. Then D: a look on real screens at 720p to 4K and several DPI settings.
- **12.3** Implement plugin lifecycle, permissions, resource quotas, crash containment and ... (line 390). Supervisor, heartbeat, restart policy, quotas and the permission prompt model (ADR-0215), with the runtime (`8ef65cb1`) and the Plugins page in both languages (`5787c5e8`). Left: memory and processor limits through job objects (ADR-0233: not built). Then B: the host in the app; E: Linux and macOS.
- **12.5** Implement example source, audio effect, widget and destination plugins ... (line 392). Four example plugins and the SDK guide exist (`8fdf6fc2`, `docs/guide/plugin-sdk.md`). ADR-0233 lists what is not built: a smaller SDK crate published apart from the host, and templates for other languages tested by the workspace. Media plugins need media rings (not built). Next: the SDK crate and templates. Then F: publishing the templates.
- **13.5** Threat-model capture, credentials, browser sources, chat, plugins, updates and ... (line 413). `docs/security/threat-model.md` covers capture, credentials, browser sources, chat, plugins, updates and IPC, with privileges. Its §7 lists gaps that are code: no redaction layer for logs (8), the plain-RTMP warning (4), a key pasted into a URL saved (5), the camera writer mutex (6). Owner gaps: unsigned updates and plugins (1), the elevated camera setup (2). Next: the code gaps, most serious first.
- **13.6** Run dependency audit, license checks, fuzzing of parsers and ... (line 414). cargo-deny runs in CI. Seeded randomized parser tests and the secret scan exist (`docs/security/fuzzing.md`, `xtask check-secrets`). "Not covered yet" in that page: chat parsers, the RTMP handshake end to end, `apply_pending` with damaged files, the packet store's records, stinger and image-sequence loaders. Next: those randomized tests. C: a coverage-guided engine (cargo-fuzz) is a new tool; 14.1b covers cargo-audit.
- **13.7** Document privacy model, data retention and vulnerability reporting (line 415) *(candidate to tick)*. `docs/security/privacy.md` (privacy model and retention) and `SECURITY.md` (vulnerability reporting) exist. `privacy.md` names one known mismatch with Settings > Privacy: the page says `scenes.json`, while the app saves `scene-collections/`. Next: fix that text; then the lead can tick the box.
- **14.1** Configure rustfmt, Clippy, cargo test, cargo-nextest where suitable, cargo-deny ... (line 418). 14.1a ticked; open through 14.1b.
- **14.1b** cargo-audit (cargo-deny already checks RustSec advisories) and cargo-nextest once ... (line 420). cargo-audit and cargo-nextest are installed on this machine but not in CI; cargo-deny already checks RustSec. Next: a cargo-audit step, or a written decision that cargo-deny's advisories check replaces it; nextest once the suite warrants it. Adding a CI tool may need the owner's yes (C).
- **14.3** Add domain unit tests, adapter contract tests, integration tests ... (line 424). Unit, integration, seeded randomized ("property") tests, headless UI tests (`crates/ui/tests/headless_smoke.rs`) and picture-exact playback checks (ADR-0227) exist. Missing by name: adapter contract tests shared by a port's adapters and its fakes, and media golden files checked in. Next: a contract test per port for its in-memory and OS adapters, and golden media for the muxers.
- **16.2** Write user guide for scenes, sources, audio routing, multistream ... (line 448). `docs/guide/user-guide.md` (484 lines, checked against `d114e74`) and `docs/guide/instant-delay.md` exist. Next: sections for what landed since `d114e74` (the chat drawer, plugins page, backup, Instant Delay quick control). Marketplace and themes are written as the app gains them.
- **16.3** Write developer guide, ADR index, API/SDK docs, troubleshooting and ... (line 449). The developer guide, the plugin SDK guide, the threat model and the ADR index exist. The index has no row for six ADR files at this review: 0208, 0230, 0232, 0235, 0237, 0246. Next: add those rows; a troubleshooting page (only sections of `docs/README.md` and the developer guide mention it); API docs built with `cargo doc` in CI.
- **17 Phase 2** Phase 2: shared encoded packet store (depends on 17.1b) (line 458). 17.2a and 17.2b ticked. Open: 17.2c (B) and 17.2d (A).
- **17.2d** The replay buffer of 8.3 delivered as a cursor ... (line 462). Not started: the replay buffer still writes a store of its own (ADR-0236). Next: a `Holder::Replay` hold and a cursor saving from the keyframe at or before now - N.
- **17 Phase 4** Phase 4: timeline and synchronization (depends on 17.2a) (line 469). 17.4c ticked. Open: 17.4a and 17.4b (A).
- **17.4a** Output timeline per cursor: continuous, monotonic DTS and PTS ... (line 470). `OutputTimeline` over a model, checked over 24 h at 9 rates (ADR-0213; `delay_timeline` tests), and cursor lanes (17.4c). Left: real encoder packets through the real store and cursor, and the codec pairs. Next: rav1e AV1 with Media Foundation AAC on this machine. Then D: NVENC H.264 and HEVC.
- **17.4b** Splice rules: video at stored keyframes of the connection's ... (line 471). The splice rules on the timeline side (ADR-0213). A delayed lane's leading audio is no longer sent before its delay (`51303515`). Left: the cursor reading the AAC frame that covers the splice, which the store may hold before the keyframe.
- **17 Phase 5** Phase 5: core Instant Delay (depends on 17.2, 17.3a ... (line 473). 17.5a ticked. Open: 17.5b to 17.5e (A).
- **17.5b** Activation and increase: protection boundary at the command, filler ... (line 475). The controller fills with a Replay Loop, then the slate, until the target is built, and reports target, built and effective delay (`Filler`, `DelayStatus` in `services/delay_controller.rs`; tests `sequences`, `transitions`; ADR-0230), over the memory medium and fake lanes. No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.5c** Decrease: Instant Skip to a keyframe and GOP-tail catch-up ... (line 476). Instant Skip and GOP-tail catch-up with their estimate are in the controller (`delay_controller/catch_up.rs`, `SkippedSpan`). Saving the skipped span as a clip has no writer: `SkippedSpan` is reported and nothing writes it (ADR-0230 lists "a clip writer" as not verified). Next: a clip writer off the streaming threads.
- **17.5d** Return to live, immediate or gradual, behind a configurable ... (line 477). Return to live with a confirmation (`DelayEvent::NeedsConfirmation`) is in the controller and tested, and the quick control has Return to live (`85d16cac`). No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.5e** Stopping with content pending: stop immediately, finish the delayed ... (line 478). Stop now, finish with a cancellable countdown, save the remainder and emergency stop are tested (`delay_controller/tests/stops.rs`). The saved content has no writer (`DelayEvent::SaveRemaining` names a span). Next: the same clip writer as 17.5c; per destination it follows 17.8a.
- **17 Phase 6** Phase 6: protection and fallback (depends on 17.5a) (line 479). Open: 17.6a to 17.6d (A).
- **17.6a** Leak guard between cursor and lane, independent of the ... (line 480). The leak guard sits in front of the controller's lane (`cfb1f7e9`, ADR-0224). Time-marked media goes through loopback RTMP servers under drops, refusals, a stall and a late destination (`crates/streaming/tests/delayed_multistream.rs`, `fda2d879`). D later: a decode at a real ffmpeg receiver. No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.6b** Fail-closed fallback order (valid delayed data, allowed flashback, emergency ... (line 481). The fallback order (delayed data, flashback, slate, suspend; never live) is built and tested (`delay_protection/fallback.rs`, ADR-0224; `crates/application/tests/delay_fault_injection.rs`). No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.6c** Emergency slate and silent AAC frames prepared when the ... (line 482). The slate and silent AAC frames are made for rav1e and decoded back (`66217351`, `f188d8ff`; `delay_protection/slate.rs`). ADR-0224 says it is not known for NVENC and Media Foundation H.264. Next: a slate from the Media Foundation software H.264 encoder (ADR-0237) with its parameter sets checked. Then D: NVENC.
- **17.6d** Fault injection: hand-off full, disk full, disk removed, slow ... (line 483). `crates/application/tests/delay_fault_injection.rs` covers a full hand-off, a removed disk, a failed write, a corrupt record, an overrun, a profile change and a reconnect with no stored keyframe. It says slow reads, a worker crash and the memory cap are not covered (they need the scheduler and the store's threads). Next: those three.
- **17 Phase 7** Phase 7: flashbacks and transitions (optional for the first ... (line 484). Optional for the first version. Open: 17.7a to 17.7d (A).
- **17.7a** Smart Flashback: choice of compatible segments, repetition limits, already-broadcast-only ... (line 485). Selection of compatible segments, repetition limits, already-broadcast-only and excluded spans are built (`services/delay_flashback/`, ADR-0244). ADR-0244 says the controller does not use them yet, and no REPLAY marker is drawn. Next: the controller calls `choose` and feeds the ledger.
- **17.7b** Custom Media and a BRB scene as filler, pre-encoded ... (line 486). Not built (ADR-0244 "Later versions"): Custom Media and a BRB scene as filler.
- **17.7c** Smart Skip of marked or detected spans (menus, matchmaking ... (line 487). Smart Skip jumps are planned from marks (`delay_flashback/skip.rs`, ADR-0244). No UI places marks, detection is not built, and the controller does not call `next_jump`.
- **17.7d** Slow motion and time-stretched catch-up (x1.05 to x2) with ... (line 488). Not built: no decode and re-encode path, no Cinematic profile (ADR-0244).
- **17 Phase 8** Phase 8: multistream (depends on 17.5 and 17.6) (line 489). Open: 17.8a (A), 17.8b (A), 17.8c (A).
- **17.8a** A delay and a cursor per destination over one ... (line 490). A delay and a cursor per destination over one store, and the synchronized mode (`services/delay_multistream/`, ADR-0235), tested to loopback RTMP servers (`crates/streaming/tests/delayed_multistream.rs`). ADR-0235: `DelayedDestinations` has no controller behind it yet. No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.8b** Competitive Protection: a minimum delay for public destinations, a ... (line 491). Competitive Protection's minimum and warnings are in the plan (`9afe7bb8`, ADR-0235). ADR-0235: "nothing in the UI shows them yet". Next: show the plan's warnings on the Instant Delay page and the quick control.
- **17.8c** Isolation: a slow or failed destination never blocks the ... (line 492). Isolation is tested with one destination dropped, one refused, one stalled and one enabled late (`delayed_multistream`); retention is never pinned past its bound (17.2b). No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17 Phase 9** Phase 9: audio (depends on 17.5) (line 493). Open: 17.9a (A), 17.9b (A).
- **17.9a** Every routed source delayed with the video by default ... (line 494). Delayed audio with the video, and the A/V offset measured per connection from the RTMP timestamps (`delayed_multistream`, ADR-0235). D later: the offset at splices on real encoders. No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17.9b** Sources kept live (microphone, music, alerts), per bus or ... (line 495). Sources kept live past the delay, with the warning and a measured cost of about 1 % of a core (ADR-0243, `2f18387b`; `services/delay_live_audio/`); it uses 9.4b's per-destination mixes where they exist. No service runs the controller in the app's terms: nothing outside tests implements `InstantDelayControl` (`crates/application/src/ports/instant_delay.rs`), the port the quick control drives, and nothing outside tests creates a `DelayController` or its scheduler thread (ADR-0230 lists the scheduler thread as not verified). Next: an Instant Delay service that runs one controller per delayed destination over the ring medium and cursor lanes and implements that port; then B: the composition root.
- **17 Phase 10** Phase 10: GPUI (depends on 17.1b and 17.5) (line 496). Open: 17.10a to 17.10e (A).
- **17.10a** Quick control in the transport bar: current and target ... (line 497). The quick control and its shortcuts are in the transport bar behind an optional `InstantDelay` (`282a70f1`, `85d16cac`; `crates/ui/src/views/production/delay_control.rs` and its tests). ADR-0236: until the composition root creates an Instant Delay, the bar shows no quick control. Next: check the degraded indicator and presets popover against the item, then B: the wiring lane.
- **17.10b** Settings: seconds and MM:SS entry kept in sync, slider ... (line 498). The page keeps the target, unit, user presets and the folder, entry in seconds and MM:SS with a slider (`crates/ui/src/views/settings/delay/`, ADR-0225, preferences formats 18 and 19). ADR-0225 lists what is not built: per-destination delays, storage mode, budgets, filler, emergency media, return policy, audio options, profile, failure behaviour.
- **17.10c** User presets: add, rename, bind to a shortcut, saved ... (line 499). Add, rename and save user presets within 0..=1200 s (`crates/ui/src/views/settings/delay/presets.rs`, ADR-0225). Binding a preset to a shortcut is not built (ADR-0225).
- **17.10d** Shortcuts: last delay on, off, increase, decrease, apply a ... (line 500). In-app delay shortcuts are in the quick control (`85d16cac`, ADR-0236). The global ones need switches like the other background shortcuts (ADR-0248; "the Instant Delay shortcuts have no switch", ui-status) and the OS adapter installed (3.3, B).
- **17.10e** Keyboard navigation, screen reader labels and a confirmation before ... (line 501). The quick control and the page have Tab stops and names in their tests. A confirmation before a large drop in protection exists in the controller (`NeedsConfirmation`). Next: check the screen reader labels of both views and the drop confirmation in the UI. Then D: a screen reader.
- **17 Phase 11** Phase 11: performance and validation (depends on the phases ... (line 502). 17.11d ticked. Open: 17.11a (D), 17.11b (D), 17.11c (A).
- **17.11c** Linux and macOS, and NVIDIA, AMD, Intel and software ... (line 505). Next, here: run the delayed path with rav1e and the Media Foundation software encoder in tests, and mark every other pair untested in `docs/benchmarks.md`. Then D: NVIDIA, AMD and Intel GPUs; E: Linux and macOS.

## B. Built and tested, waiting only for wiring into the app

29 boxes.

- **2.1** Write ADRs for GPUI, graphics backend, media pipeline, encoder ... (line 39). Every ADR it names is written (ADR-0001, 0004, 0005 to 0007, 0011, 0019 to 0022, 0060 to 0064, 0237). Open under it: 2.1e's Media Foundation backend is built and not offered by the app (B, see 2.1e.2b); the acceptances of ADR-0060 to 0064 (C); 2.1d.2b.3c's hardware run (D).
- **2.1e** Encoder integration (concrete hardware and software backends) (line 56). Open through 2.1e.2.
- **2.1e.2** Hardware backends (Media Foundation, NVENC, AMF, Quick Sync, VA-API ... (line 58). 2.1e.2a (NVENC) ticked; open through 2.1e.2b.
- **2.1e.2b** Media Foundation, AMF, Quick Sync, VA-API and VideoToolbox backends (line 60). Media Foundation H.264 and HEVC backend built (`crates/encoding/src/media_foundation/`, ADR-0237, proposed; test `crates/encoding/tests/mf_video_software.rs` on the software MFT). ADR-0237 says the app does not offer it: `windows_encoders` in `apps/desktop/src/recording.rs` must push `MediaFoundationBackend`. Then D: AMD (AMF MFT) and Intel (Quick Sync MFT) hardware; E: VA-API and VideoToolbox; C: ADR-0062.
- **3.3** Implement native file dialogs, clipboard, notifications, shortcuts, DPI scaling ... (line 113). Built and tested but not installed by `apps/desktop/src/main.rs`: Windows toasts (ADR-0247, `fb082bda`; `system_notifier` is `None`), background shortcuts through `SystemGlobalHotkeys` (ADR-0248; `global_hotkeys` stays `NoGlobalHotkeys`), and projector windows on another display (ADR-0166; `ProjectorHost` exists in `crates/ui/src/views/projector.rs`, and nothing installs it or opens one; opening windows needs the owner's leave in these rounds). File dialogs, clipboard, DPI and window lifecycle are in code (ADR-0206). Then D: real displays at 125 to 200 %, a real keyboard, a screen reader; E: Linux and macOS.
- **4.5** Implement cursor capture, region cropping, multi-monitor capture, resize and ... (line 130). 4.5a ticked; open through 4.5b (B) and 4.5c (B).
- **4.5b** Windows: resize and source-loss handling are implemented but not ... (line 132). Source loss and resize are handled and tested with fakes and WARP (`docs/progress/capture-status.md`, list 2). Since `40fd8952` the preview reopens a source on request (`with_reconnects`), and since `72a566f1` the views send Reconnect through `UiServices::source_reconnects`. The app still leaves that field at `None` (`crates/ui/src/services.rs`), so Reconnect stays greyed with "Reconnecting is not available in this build" (`crates/ui/src/views/production/scenes/source_status.rs`). Next: hand `SourceReconnects` to the views and the preview in `apps/desktop/src/main.rs`. Then D: a monitor unplugged and a window resized live.
- **4.5c** Region cropping; Linux and macOS equivalents (line 133). Region capture on WGC and duplication (ADR-0107), the region saved and picked (ADR-0196). Since `1788cc9e` the scene inputs open a display source's region through `RegionCapturePort`, and the program canvas takes it with `with_region_capture`. The app passes no region port yet (no `with_region_capture` in `apps/desktop`), so a display source with a region is not drawn. Then D: the ignored `wgc_region_live`; E: Linux and macOS.
- **4.6** Implement shared GPU textures and native interop (D3D, DMA-BUF ... (line 134). 4.6a ticked; open through 4.6b.
- **4.6b** Zero-copy GPU texture interop (D3D11 shared textures, DMA-BUF, IOSurface/Metal) (line 136). 4.6b.1 is ticked. Transfer counters and the device bridge exist (ADR-0128, `d3d11_transfers`, `d3d11_bridge` on WARP). The app's metrics and log read no counter (`docs/progress/capture-status.md`, list 4). Next: read `D3d11Device::transfers()` into the app's metrics or log. Then D: the bridge between two real GPUs (two devices on the RTX 3090 Ti; the AMD iGPU to the NVIDIA GPU); E: 4.6b.2.
- **4.9** Implement frame pacing, dropped-frame accounting, GPU device loss recovery ... (line 144). Pacing, lost-frame counts, device-loss recovery and preview throttling are in code (capture-status lists 1 and 2). Not wired: `UiServices::media_meters` stays `NoMediaMeters` in the app, and nothing sets the preview's `PreviewPressureSignal` (`apps/desktop/src/preview.rs`). The render latency producers are proposed in ADR-0240. Then D: a real GPU reset, and a loaded machine.
- **6.5** Implement mixer strips with gain, fader, mute, solo, pan ... (line 201). 6.5a ticked; strips have sends and a monitor dot (ADR-0184). Left: per-strip monitoring heard, which needs the monitor output opened by the app (see 6.1i; a lane is wiring it).
- **6.6** Implement input/output buses, master bus, per-source monitoring, sends, routing ... (line 203). Buses, sends, the matrix and the track kinds are in the app. Left: the app opening the monitor output (as 6.1i).
- **7.1** Implement encoder abstraction and capability negotiation for H.264, HEVC ... (line 222). 7.1a and 7.1b ticked; open through 7.1c.
- **7.1c** H.264, HEVC, VP8/VP9 backends (line 225). 7.1c.1 ticked; open through 7.1c.2.
- **7.1c.2** VP8/VP9, and H.264/HEVC on other GPUs and platforms (line 227). H.264 and HEVC through Media Foundation are built (ADR-0237, see 2.1e.2b), not offered by the app. VP8 and VP9 have no encoder: a libvpx binding is a new dependency (C). Then D: AMD and Intel GPUs; E: Linux and macOS.
- **7.2** Integrate NVENC, AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox ... (line 228). 7.2a ticked; open through 7.2b.
- **7.2b** AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox (line 230). ADR-0062 routes Quick Sync (and the AMD and Intel hardware MFTs) through Media Foundation; that backend is built (ADR-0237) and not offered by the app. A native AMF or oneVPL SDK is deferred (C). Then D: AMD and Intel hardware; E: VA-API and VideoToolbox.
- **10.3** Rename chat to provider-specific title only when exactly that ... (line 326). The title rule and the destination selector are in the model (10.2a) and in the chat panel (`crates/ui/src/views/production/chat/mod.rs`, ADR-0232). Left: a provider joined in the app (see 10.2), then D: seen on screen.
- **12.1** Define versioned plugin manifest, capability model, SDK and stable ... (line 387). 12.1a ticked. Protocol 1 over stdio (ADR-0215), the SDK guide and four example plugins (`docs/guide/plugin-sdk.md`, `8fdf6fc2`), and since `8ef65cb1` a runtime that runs the plugins the user turns on (`crates/plugins/src/runtime.rs`, `crates/plugins/tests/plugin_runtime.rs`). The app sets `plugins: None` (`UiServices::in_memory`); a plugin wiring lane is at work. Then C: ADR-0064, 0215 and 0233 accepted.
- **12.4** Implement signed package verification, hashes, trusted registry configuration, install/update/rollback/uninsta (line 391). Signed folders, hashes, the trust store, install, update, rollback and uninstall are built and tested in temporary folders (ADR-0233, `ec53054b`; `ring` added to the plugins crate in `Cargo.lock`, `60c0f06e`). The desktop app creates no `PackageHost`. Then C: a zip or tar reader for single-file packages, the registry operator and key custody, a network registry source, and whether `ring` may be a direct dependency of the plugins crate (`43fdc222`).
- **13.1** Instrument process CPU, RAM, GPU engine utilization, VRAM, encode/render ... (line 396). 13.1a, 13.1c and 13.1e.1 to 13.1e.2 ticked. Open through 13.1b (E), 13.1d (E) and 13.1e (B).
- **13.1e** Encode and render latency, frame drops, audio underruns and ... (line 401). Open through 13.1e.3.
- **13.1e.3** The app owns and feeds the media metrics and ... (line 404). `MediaMeters` and `RenderMetrics` ports exist (`359d9c89`). The telemetry keeps frames lost by stage and render latencies (`ad4a00ef`), and the Performance panel says the media figures in both languages (`e8b3e746`). ADR-0240 proposes the render latency producers and the Stats panel; the preview times capture to preview (`6e7c4e72`), and stopped pipelines hand their reports to one hook (`bf00b87c`). `MediaMetrics` implements `MediaMeters` (`crates/telemetry/src/media.rs`). The app leaves `media_meters` on `NoMediaMeters`. Next: the app owns and feeds `MediaMetrics`.
- **13.3** Implement opt-in adaptive resource policy; never silently degrade recording ... (line 411). `adaptive_policy` (ADR-0220) never lowers a recording without leave and is kept in the preferences (fixtures v17, v18). Since `6b45d6f1` an `AdaptiveService` runs it for a session: it samples the load and leaves each step on an `AdaptiveBoard` for the interface (`services/adaptive_policy/session.rs`). `apps/desktop` does not build it yet. Next: build it in the composition root and draw the board.
- **13.4** Implement graceful shutdown, crash logs with redaction, optional consent-based ... (line 412). Graceful shutdown in phases with per-step limits, redacted crash logs (`crates/telemetry/src/crash_log.rs`), safe mode (`services/safe_mode.rs`) and the telemetry consent, kept in files (ADR-0219; tests `crash_hook`, `safe_mode_start`). Nothing in `apps/desktop` installs the crash hook, reads the start history or builds `GracefulShutdown` (ADR-0219, "Consequences"). Then D: a real crash.
- **17.2c** Program pipeline hook: the fan-out feeds the store only ... (line 461). The hook is built: no medium, thread or pool before a hold and after the last release, shown by counting fakes (ADR-0236). The composition root creates no hook, medium source or Instant Delay; the quick control is now in the transport bar (`85d16cac`), and an Instant Delay wiring lane is at work. Then D: the cost of a woken store on the fan-out (17.11a). Its holder, the Instant Delay service, is not built (see 17.5b).
- **17 Phase 3** Phase 3: persistent circular storage (depends on 17.2a) (line 463). 17.3a and 17.3d ticked. Open: 17.3b (D), 17.3c (E), 17.3e (B).
- **17.3e** Folder choice, size estimate and free-space check before activation ... (line 468). Activation with a free-space check, deletion at stop and a sweep at the next start are in the ring adapter (ADR-0223 §6). The folder is chosen on the Instant Delay page (`4e16e779`, preferences format 19). ADR-0242 names three things the composition root must wire: `FsDelayRing::default()`, the start-up sweep, and a `DelayFolderService` (`delay_folder` stays `UnavailableDelayFolder`).

## C. Waiting for an owner decision

57 boxes.

- **0.2** Maintain dependency-ordered milestones; assign stable task IDs when splitting ... (line 13) *(standing rule)*. Standing rule (milestones and stable IDs). The note under the section 0 heading says these rules stay open; compliance is recorded per task in `docs/progress.md`. Decision: whether standing rules are ever ticked, or closed at a release.
- **0.3** For each task: design, implement, test, document, review diff ... (line 14) *(standing rule)*. Standing rule (design, implement, test, document, review, commit, push for each task). Followed per entry in `docs/progress.md`. Same decision as 0.2.
- **0.4** Mark a task complete only with working implementation and ... (line 15) *(standing rule)*. Standing rule (tick only with evidence). The lead ticks; lanes leave boxes open (`docs/progress.md`, "Not done in these rounds"). Same decision as 0.2.
- **0.5** Never fabricate tests, benchmark results, platform validation or completed ... (line 16) *(standing rule)*. Standing rule (never fabricate results). Same decision as 0.2.
- **0.6** Keep all code, comments, identifiers, commits and technical documentation ... (line 17) *(standing rule)*. Standing rule (English everywhere). Same decision as 0.2.
- **0.7** Use idiomatic Rust object-oriented principles: encapsulation, composition, traits, polymorphism ... (line 18) *(standing rule)*. Standing rule (idiomatic Rust design). Same decision as 0.2.
- **0.8** Enforce hexagonal architecture, dependency inversion, SOLID where applicable, reusable ... (line 19) *(standing rule)*. Standing rule (hexagonal architecture). Enforced in CI by `cargo run -p xtask -- check-architecture` (0.8a ticked). Same decision as 0.2.
- **0.9** Keep secrets, recordings, local configuration and build outputs out ... (line 21) *(standing rule)*. Standing rule (no secrets, recordings or build outputs in Git). Enforced by `.gitignore` and `cargo run -p xtask -- check-secrets` (`xtask/src/secrets.rs`, `docs/security/fuzzing.md`). Same decision as 0.2.
- **1.6** Identify actual copyright holder; do not claim ownership of ... (line 31). `LICENSE` names "BuuDevOff" as holder "to be confirmed during owner review"; `CONTRIBUTING.md` and `README.md` say a CLA may come before the first alpha. Decision: the holder of record and CLA or DCO; then counsel (F).
- **1.7** Configure Conventional Commits (`feat(audio): add stereo routing`), scoped atomic ... (line 32). 1.7a ticked; open only through 1.7b.
- **1.7b** Branch protection on `main` with the `ci` and `cargo-deny` ... (line 34). A repository setting only the owner can change; it ends direct pushes to `main`, which the agent workflow relies on today (`docs/progress.md`, "Decision items awaiting the owner").
- **1.8** Use short-lived feature branches and PRs; push each completed ... (line 35) *(standing rule)*. Standing rule. Today every lane pushes straight to `main` and `v1/waves`; short-lived branches and PRs need 1.7b first.
- **1.9** Establish SemVer, release tags, signed releases where possible, SBOM ... (line 36). SemVer and tags: ADR-0035 (proposed) releases from `[workspace.package] version`, still `0.0.0`; no release exists (`gh release list` is empty). Third-party notices: `cargo-about` 0.9.3 writes `THIRD-PARTY-NOTICES.html` in `.github/workflows/release.yml`. Left: an SBOM tool (a new tool needs an ADR and the owner's yes; see 14.8b), and signing (14.7, F).
- **2.1b** Graphics backend (line 41). Open only through 2.1b.2.
- **2.1b.2** ADR-0060 accepted by the owner (line 43). ADR-0060 is proposed. Decision: accept, amend or reject.
- **2.1d** Media pipeline end to end: media clock, compositor, fan-out ... (line 45). Open through 2.1d.2b.2 (C) and 2.1d.2b.3c (D).
- **2.1d.2** Compositor and output fan-out to muxers and destinations (line 47). Open through 2.1d.2b.
- **2.1d.2b** GPU scene compositor and fan-out to several muxers and ... (line 49). Open through 2.1d.2b.2 (C) and 2.1d.2b.3c (D).
- **2.1d.2b.2** ADR-0061 accepted by the owner (line 51). ADR-0061 is proposed; the frozen-port changes it proposes are for the owner.
- **2.1e.2b.2** ADR-0062 accepted by the owner (line 62). ADR-0062 is proposed.
- **2.1g** Storage (line 64). Open only through 2.1g.2.
- **2.1g.2** ADR-0063 accepted by the owner (line 66). ADR-0063 is proposed.
- **2.1h** Plugin ABI (line 67). Open only through 2.1h.2.
- **2.1h.2** ADR-0064 accepted by the owner (line 69). ADR-0064 is proposed; wasmtime as a new dependency and the confinement of process plugins also wait for the owner (`docs/architecture/plugins.md`).
- **2.3** Prefer official platform SDKs and upstream docs: Windows Graphics ... (line 74) *(standing rule)*. 2.3a ticked (`docs/research/platform-sdk-references.md`); open only through the standing rule 2.3b.
- **2.3b** Standing rule: each platform adapter uses the official SDK ... (line 76) *(standing rule)*. Standing rule: each ADR that adds an API adds a row to the SDK index. Same decision as 0.2.
- **2.4** Build dependency/license matrix including transitive dependencies, codec patents, redistribution ... (line 77). 2.4a and 2.4b ticked; open through 2.4c.
- **2.4c** Owner decisions listed in both documents: the `deny.toml` proposals ... (line 80). The owner decisions listed in `docs/licensing/dependency-license-matrix.md` ("Proposed deny.toml changes", "Owner decisions") and `docs/licensing/codec-patents-and-redistribution.md` ("Owner decisions"): MPL-2.0 and CC0-1.0 in the allow-list, a GPL codec ban list, the H.264, HEVC, AV1 and AAC patent posture (H.264 ships through NVENC today), openh264, the AOMedia notice, Windows N editions. Counsel afterwards (F).
- **4.1** Windows: monitor/window capture via WGC/DXGI; game capture adapter with ... (line 120). 4.1a, 4.1b, 4.1d and 4.1e are ticked; open through 4.1c (C) and 4.1f (D).
- **4.1c** Game capture adapter with explicit permissions and compatibility testing (line 123). ADR-0132 and the `protected_content_policy` test rule out injecting into another process. Decision: a WGC-based game capture (little beyond 4.1b), or a hook, which needs ADR-0132 changed; and which games to test (`docs/progress/capture-status.md`, list 3).
- **5.1** Implement scene collections, nested scenes, groups, ordering, visibility, lock ... (line 148). Several collections and switching are in the app (ADR-0129, with guards recorded in `5e86f492`). ADR-0129 brings switching into V1 against ADR-0026: the owner's acceptance (`docs/progress/scenes-status.md`, list 3). Then D: a look at the collection menu.
- **5.3** Browser source must be isolated optional media component, not ... (line 153). No browser source kind exists (`crates/domain/src/source.rs`). An engine (WebView2, CEF or other) is a new dependency (scenes-status list 3; `docs/security/threat-model.md`).
- **6.1q** Track isolation, solo monitoring and real-time stereo meters (line 183). Meters, solo and isolation are in code (ADR-0074). Decision: after-fader listen or solo-in-place (`docs/progress/audio-status.md`). Then D: the meters looked at on screen.
- **6.1z** Simple and Advanced modes over the same routing model ... (line 192). Simple and Advanced modes exist over one model (ADR-0109 and its amendments). Decision: the rest of the owner's specification (`docs/specs/advanced-audio-routing-engine.md`, section 6 onwards, is pending from the owner).
- **6.6'** Implement separate mixes per destination, VOD track where supported ... (line 204). Destination mixes, track labels, stem export (ADR-0204) and the VOD track over Enhanced RTMP (ADR-0181) are in code and in Go Live. ADR-0181's fields were written without reading the specification, and no official page backs Twitch's two tracks (`docs/progress.md`, round 5). Decision: the owner checks ADR-0181's table against the specification. Then F: Twitch accepting the track, on an account.
- **7.4** Implement audio codecs AAC, Opus, FLAC and PCM where ... (line 235). 7.4a ticked; open through 7.4b.
- **7.4b** Opus, FLAC and PCM, and AAC off Windows. The ... (line 237). FLAC (with LPC) and PCM are written and offered in recordings (ADR-0226). Left: Opus, and AAC off Windows. Both need an encoder library, a new dependency (no Rust encoder exists in the workspace), so the owner decides. Then E: Linux and macOS.
- **8.3** Implement configurable 15-second encoded packet recovery/replay buffer with explicit ... (line 278). `ReplayBuffer` of whole GOPs under a 64 MiB cap is in the app, with Settings > Recording (ADR-0121, ADR-0149). Decision: the owner's answers to ADR-0121's three questions. Then D: a run with real encoders; then A: 17.2d moves it onto the packet store.
- **8.6** Implement startup recovery scanner, repair/remux to separate output, validation ... (line 283). 8.6a to 8.6f ticked; open through 8.6g.
- **8.6g** "Dismiss" for unrecoverable recordings (needs a new on-disk format) ... (line 290). The `.ordismissed` marker, a repair of the confirmed part only, and the report buttons (ADR-0126). The lane reports it can be ticked. Decision: the owner approves the marker format. Then D: a look at the buttons.
- **9.1** Implement destination registry for Twitch, YouTube, TikTok, Instagram, Kick ... (line 295) *(candidate to tick)*. 9.1a ticked; open only through 9.1b.
- **9.1b** DestinationService: catalog-based validation, key ordering (store, then save with ... (line 297) *(candidate to tick)*. The item names nothing left: 27 service tests, and the Settings editor and the channel switch use the service (11.7e). Only the real OS store behind it is untested (9.3a, D). Decision: the lead ticks it, or names what is missing.
- **9.2** Implement RTMP/RTMPS, SRT and WHIP where applicable; validate TLS ... (line 298). 9.2a and 9.2b ticked; open through 9.2c.
- **9.2c** SRT and WHIP: evaluated in ADR-0023 and deferred; SRT ... (line 301). ADR-0023 evaluated SRT and WHIP and deferred them. SRT needs libsrt and WHIP a WebRTC stack, both new dependencies. Decision: un-defer and choose the libraries.
- **9.6a** Local direct fan-out: one encoded stream to N destinations ... (line 313) *(candidate to tick)*. The fan-out it describes is done and tested (ADR-0023, `crates/streaming/tests/fanout.rs`); its sentence points the relay and estimate to the parent item. Decision: the lead ticks it.
- **9.9** Test against local RTMP/SRT/WHIP receivers; real platform tests require ... (line 319). 9.9a ticked (loopback RTMP with ffmpeg on Linux CI). SRT and WHIP receivers wait on 9.2c. Then F: real platform tests on authorized accounts, recorded apart.
- **10.4** Implement detachable, dockable, resizable chat dialog, pinning and optional ... (line 327). The chat drawer docks in the right rail, can be pinned above it and hidden (ADR-0232); the on-stream widget is a separate source. A detachable, resizable chat window is not built: it opens a new window, which the lanes may not add (the owner stopped app windows). Decision: whether chat may leave the main window, as for 11.5e. Then A.
- **11.2** Implement four themes: Darker, Translucent Dark, Light, Translucent Light ... (line 334). 11.2a and 11.2b ticked; open through 11.2c.
- **11.2c** Persist the appearance settings (storage adapter), follow the system ... (line 337). The settings are kept, and high contrast follows Windows (ADR-0157). Reduce transparency changes the window backdrop, which is closed to the lanes (`theme.rs`, `shell.rs`, `backdrop.rs`). Decision: who may change it, and whether the opaque fallback or a thicker tint answers the setting (ui-status list 3). Then E: the glass and the settings on Linux and macOS.
- **11.5** Implement resizable split panes, detachable windows, saved layouts, hide/collapse ... (line 353). 11.5a to 11.5d ticked; open through 11.5e.
- **11.5e** Detachable windows that stay open: not started (line 358). Not started, no ADR. These rounds forbid code that opens new windows (the owner stopped app windows, see the projector too). Decision: whether panels may leave the main window, and how. Then A.
- **12.2** Evaluate WASM sandbox for control-plane extensions and isolated native ... (line 389). The evaluation (`docs/architecture/plugins.md`) recommends wasmtime's long-term-support line for control-plane plugins and processes for media plugins. Component plugins are refused for want of a runtime. Decision: wasmtime as a new dependency (ADR-0064).
- **12.6** Threat-model marketplace supply chain and prevent arbitrary silent code ... (line 393). The threat model of plugin processes (`docs/architecture/plugins.md`), the permission prompt, and signed packages (ADR-0233) exist. Left (`docs/security/threat-model.md` §7, gaps 1 and 3): confinement of process plugins (job objects, sandbox), and the marketplace's supply chain, which depends on the registry operator and key custody. Decision: ADR-0233's registry questions and the confinement level.
- **16.4** Review all unchecked tasks, open issues, licensing and release ... (line 450). This document (`docs/progress/release-review.md`) is the review of the unchecked tasks, issues and licensing. The release criteria it must be checked against are not defined (see 16.5). Decision: the gates; then this review is redone against them, and the box can close.
- **16.5** Publish alpha, beta and stable only when their respective ... (line 451). TASK.md section 16 names alpha, beta and stable gates but defines none, and neither does ADR-0035 or `CONTRIBUTING.md`. Decision: the gates themselves (a proposal is in "Release gates" below). No release exists; the workspace version is `0.0.0`.
- **17 Phase 1** Phase 1: architecture and specification (line 455). 17.1b ticked; open through 17.1a.
- **17.1a** ADR-0089 accepted by the owner, with answers to its ... (line 456). ADR-0089 is proposed. Its open questions (sequence headers mid-connection, slate parameters, cached or unbuffered I/O, ring encryption, lane purge, GOP-tail trimming, filler audio, which destinations are public) wait for the owner. Several later ADRs took provisional answers (ADR-0224, 0242, 0235).

## D. Waiting for hardware or a live run

39 boxes.

- **2.1d.2b.3** The active scene in Record and Go Live, in ... (line 52). 3a and 3b ticked; open only through 2.1d.2b.3c.
- **2.1d.2b.3c** Wiring on NVENC, the Record note for a scene ... (line 55). Wired: the NVENC program composes the active scene (`apps/desktop/src/recording/windows.rs`). Left: the ignored tests `records_the_active_scene_on_the_program` and `an_empty_scene_keeps_the_display_and_an_undrawn_one_records_black_and_says_so` (`apps/desktop/src/recording/program_live.rs`; TASK.md still gives its older name) on an idle NVIDIA RTX 3090 Ti, then the owner's run in the app. Agents may not use NVENC.
- **3.4** Implement versioned settings, atomic writes, migrations, backup and reset ... (line 114). Versioned atomic settings (3.4a, 3.4b), migrations with upgrade fixtures (ADR-0216), and backup and reset in the app: the Settings section on the Advanced page (`bf546046`), and a scheduled import or reset applied at startup with `FsSettingsArchive` wired (`90a10b9a`, `apps/desktop/src/settings_backup.rs`). Left: the live OS credential store (9.3a) and the owner's look at the backup section; E: Linux and macOS stores.
- **4.1f** Window keys that survive a restart, the app switched ... (line 126). Done in code: window keys (`window_keys` tests), the duplication fallback chosen for Record, Go Live and the virtual camera (`778b0960`, `e1333d9a`), and the pointer in duplication frames (`windows::duplication::pointer` tests). Left: a live restart of a captured program, the pointer seen live, and a Windows system without WGC.
- **4.10** Verify protected content is handled according to platform restrictions ... (line 145). Since `3d3eaf7` every capture of displays and windows the app makes opens through `open_with_consent`. The display-affinity probe is in the app (`708f1523`, `750580ba`). Left: the owner captures a real protected window, a DRM video and a permission prompt (capture-status list 2).
- **6.1j** An independent mix per streaming destination (line 176). Each destination publishes its own mix (ADR-0136, ADR-0152), tested on loopback RTMP. Left: a run against a real ingest server (`docs/progress/audio-status.md`).
- **6.1t** Compatibility checked with DaVinci Resolve, Adobe Premiere Pro, VLC ... (line 186). Track names, MOV `chan` layouts and the rules for each player are written down (`docs/architecture/multitrack-compatibility.md`). Left: the owner opens the files in DaVinci Resolve, Premiere Pro and VLC.
- **6.1v** Benchmarks of CPU, memory, encoding overhead and latency with ... (line 188). Engine and encoder benchmarks with simulated devices (`docs/benchmarks/audio-tracks.md`). Left: real devices on an idle machine, re-run now that the engine compensates latency (ADR-0200).
- **6.2b** Microphone capture: the code path exists but no microphone ... (line 195). The WASAPI capture path exists; no microphone has been opened. Agents may not open audio devices. Needs the owner's microphone (`docs/testing/hardware-test-plan.md`).
- **6.4** Implement sample-rate conversion, mono/stereo/multichannel layouts, channel mapping, clock drift ... (line 199). 6.4a ticked; a per-source sync offset exists. Left: an A/V offset measured against ground truth on hardware (audio-status).
- **6.7** Implement EQ, compressor, limiter, gate, noise suppression, expander, delay ... (line 205). 6.7a to 6.7g ticked: every effect, chains, presets and the editor. Left: effects on a real device stream, and the editor looked at on screen.
- **6.11** Test silence, clipping, channel isolation, drift, sample rate changes ... (line 217). 6.11a ticked. Open through 6.11b.
- **6.11b** Long sessions on real devices (line 219). Simulated sessions exist (`crates/audio/tests/long_session.rs`; a 3-hour run ignored). Left: long sessions on real devices.
- **7.9d** Owner verification of the in-app installation (ADR-0033): the permission ... (line 260). The installer now ships `openrecord_virtual_camera_source.dll` (`tools/release/windows/openrecord.iss`, `.github/workflows/release.yml`). Left: the owner's check of the in-app install: the permission prompt, Frame Server loading the DLL, and the camera in the Camera app, Teams and browsers (ADR-0033, ADR-0016).
- **8.2** Implement crash-resistant segmented or fragmented recording with keyframe-aligned checkpoints ... (line 274) *(candidate to tick)*. 8.2a to 8.2c ticked, and the fault-injection item of section 8 is ticked. `docs/architecture/crash-safety.md` says no real power cut was tested. Left: nothing in code. A real power-cut run, or the lead ticks the box on the documented limits.
- **8.4** Implement disk space monitoring, configurable thresholds and preallocated emergency ... (line 279). 8.4a ticked; open through 8.4b.
- **8.4b** Wiring in the app: one monitor per recording polled ... (line 281). The disk-space monitor, the reserve, the stop and the settings are in the app for both pipelines (ADR-0084; `6463d538`, `3974fd6d`). Left: a real disk filling up in the app, and the owner's look at the Disk space section (`docs/owner-checks.md`, "Disk space").
- **8.5** On low space, stop safely and finalize using reserve ... (line 282). A full disk gives the reserve back, writes once more and stops with the file whole, in fMP4 and Matroska, for rav1e and NVENC. Left: a real disk filling up (`docs/owner-checks.md`).
- **8.7** Implement replay save, screenshot, recording library and optional automatic ... (line 291). Replay, Screenshot, the Library dock, automatic remux, remux at exit and stem export are in the app (ADR-0121, 0122, 0148, 0177, 0204, 0228). Left: the owner's checks in the app with real recordings (`docs/owner-checks.md`).
- **9.3a** Manual stream keys in the OS credential store (Windows ... (line 303). `OsCredentialStore` (ADR-0014) is in the app with mock-store tests. The live test `crates/storage/tests/os_credential_store_live.rs` is ignored and has not run. It writes to the user's Windows Credential Manager, so it needs the owner's run. Then E: macOS Keychain and Linux Secret Service.
- **9.5** Keep all advanced stream configuration and credentials in Settings ... (line 310) *(candidate to tick)*. 9.5a ticked: the Channels panel, tested headless. The item names nothing else; stream configuration lives in Settings > Destinations. Left: a look on screen, or the lead ticks it.
- **9.6c** Record and Go Live on one capture and one ... (line 315). Record and Go Live share one capture and one NVENC encoder in the app, with the rate switch (ADR-0090). Left: the owner's run in the app's window: Record, Pause, Go Live while recording (`docs/owner-checks.md`, "Record, Pause and Go Live"), and the recorded tracks with real devices.
- **11.3** Implement design tokens, reusable components, typography, compact spacing, icons ... (line 338). 11.3a, 11.3c and 11.3d ticked; open through 11.3b.
- **11.3b** Icons, tooltips, visible focus rings, measured WCAG AA contrast ... (line 340). Contrast is held to WCAG AA by tests, and names and tooltips exist (11.3b.1 to 11.3b.5 ticked). Left: text on the bare window at low opacity and the splitter grip looked at, a look on screen, and a screen reader (Narrator). The owner's word on two colours (ui-status).
- **11.8** Implement Display settings for themes, layout, preview quality, UI ... (line 371). Preview quality, interface scale and motion are kept and in the app (ADR-0095, ADR-0161). The stage fix for scales other than 100 % is now committed (`b13a3090`). Left: a look on screen at 80 and 150 %. C: the owner's view on lowering the scale in small windows.
- **13.2** Implement bounded pools, texture reuse, zero-copy where supported, idle ... (line 405). 13.2a to 13.2d ticked. Open through 13.2e.
- **13.2e** Not verified live: a display turned off and a ... (line 410). Exposure tracking is tested with fakes for a display turned off and a locked session. Left: those two live on Windows, and the Z-order reorder event checked; then E: Linux and macOS answer Unknown.
- **15.1** Define repeatable baseline against a specified OBS version with ... (line 436). `docs/benchmarks.md` has the method and an OBS column mapping, but says "OBS Studio version: TBD", and no OBS run exists; the harness is ADR-0221's. Needs OBS installed on the reference machine (agents install nothing) and an idle NVIDIA RTX 3090 Ti.
- **15.2** Measure idle, preview-only, 1080p60, 1440p60, 4K60, mobile-only, dual canvas ... (line 437). The encode hot-path bench covers 1080p, 1440p and 2160p synthetic capture (15.3a). The listed scenarios (idle, preview-only, dual canvas, multistream with simultaneous recording) need the app on the reference machine; dual canvas also needs 5.5 (A).
- **15.3** Record process RSS/working set, CPU, GPU engines, VRAM, frame ... (line 438). 15.3a ticked. The rest (GPU engines, VRAM, underruns, upload bandwidth per scenario) needs live runs on the reference hardware, with the media metrics wired (13.1e.3, B).
- **15.4** Measure output quality using suitable objective metrics (VMAF/SSIM/PSNR) and ... (line 440). PSNR and SSIM over decoded frames exist (ADR-0221). VMAF is not in the workspace (a new tool, C). Left: comparisons at equal bitrate or quality on real encoder output, plus visual review by the owner.
- **15.5** Run repeated trials, record duration, variance, OS, hardware, driver ... (line 441). The harness records runs (ADR-0221, `docs/benchmarks/cpu-harness-2026-12-22`). Left: repeated trials on an idle reference machine with the OS, driver and versions recorded.
- **15.6** Proposed initial goals (not guarantees): stable 1080p60, no unbounded ... (line 442). Proposed goals; the numeric budgets wait for the baseline (15.1). Parts have evidence: soak and leak runs (section 14 item ticked), recovery under tested faults (8.5 fault item ticked). Left: a 1080p60 live session with no drops and an audible-drift check on hardware.
- **15.7** Publish `docs/benchmarks.md`, raw machine-readable results and reproduction commands; never ... (line 443). `docs/benchmarks.md` and `docs/benchmarks/` exist with raw results and commands for what was measured. Left: the OBS baseline and scenario results (15.1, 15.2).
- **15.8** Verify all supported OS/backend combinations or explicitly mark untested ... (line 444). `docs/testing/hardware-test-plan.md` lists each test by kind and platform. Left: run or mark every OS and backend pair, which needs AMD, Intel and NVIDIA GPUs and Linux and macOS desktops (E after D).
- **16.1** Complete professional README with actual capabilities, screenshots, architecture, build ... (line 447). `README.md` was brought in line with the app (`3b3b897c`). It says pre-alpha and Windows only. Screenshots must be real and labelled; agents may not open the app, so the owner takes them.
- **17.3b** Windows I/O chosen by benchmark (overlapped I/O or an ... (line 465). Ring I/O on Windows chosen by benchmark: writes around the system cache (`841f774b`; ADR-0242; `docs/benchmarks/delay-ring-io.md`). ADR-0242 leaves unverified the real `RingFile` and store under the benchmark, and the frame times of the app or a game. Overlapped I/O is not measured. Needs live runs with the app streaming.
- **17.11a** Benchmark protocol of the specification (§ 15, scenarios B1 ... (line 503). Ring I/O benchmarks exist (`docs/benchmarks/delay-ring-io.md`). Scenarios B1 to B13 of the specification need the delay in the app (B) and Windows reference machines; raw results go in `bench-results/`.
- **17.11b** Long sessions of 2, 8 and 24 h with ... (line 504). Simulated 24 h timelines exist (17.4a). 2, 8 and 24 h live sessions with a 20-minute delay need the delay in the app and a machine left streaming.

## E. Waiting for Linux or macOS

16 boxes.

- **3.1** Build GPUI application shell on Windows, Linux (Wayland/X11 where ... (line 108). 3.1a ticked (Windows). Open through 3.1b and 3.1c.
- **3.1b** Linux: builds and passes clippy and tests on `ubuntu-latest` ... (line 110). Compiles, lints and tests on `ubuntu-latest` CI; no window has opened on Wayland or X11. Needs a Linux desktop.
- **3.1c** macOS: builds and passes clippy and tests on `macos-latest` ... (line 111). Compiles, lints and tests on `macos-latest` CI; no window has opened. Needs Apple Silicon and Intel Macs.
- **4.2** Linux: PipeWire + xdg-desktop-portal for Wayland; X11 capture fallback ... (line 127). `crates/capture/src/linux.rs` is a 5-line placeholder: no PipeWire, portal or X11 code. Needs a Linux desktop (Wayland and X11).
- **4.3** macOS: ScreenCaptureKit, permission handling and supported audio capture; document ... (line 128). `crates/capture/src/macos.rs` is a 5-line placeholder. The consent rule (`open_with_consent`) waits for a macOS port that answers `permission_state`. Needs a Mac.
- **4.6b.2** Linux DMA-BUF and macOS IOSurface/Metal (line 138). Not started. DMA-BUF needs Linux; IOSurface and Metal need macOS.
- **6.1k** Multitrack audio in one MP4, fragmented MP4, MKV, MOV ... (line 177). Multitrack fMP4, MKV, MOV and classic MP4 are written and read back on Windows (6.1s ticked). Left: runs on Linux and macOS (audio-status). Classic MP4 and MOV recordings are refused by design (`Recording::start`) and reached by remux.
- **7.8** Verify files with ffprobe and playback/decode tests, including seeking ... (line 252). 7.8a ticked; open through 7.8b.
- **7.8b** Seeking, A/V sync, metadata and playback tests (line 254). `crates/muxing/tests/playback_ffprobe.rs` checks seeks, sync, metadata and full decodes with ffmpeg 9.1 on Windows (ADR-0227: picture-exact checks). Left: a pass on the Linux CI runner. `ci.yml` installs ffmpeg and sets `OPENRECORD_REQUIRE_FFPROBE` there, but no `ci` run on `main` has completed green since `dc825184` (see "CI state"), and that run predates this test.
- **7.9e** Linux v4l2loopback backend: the code exists, compiled on CI ... (line 261). `crates/virtual-camera` holds the v4l2loopback backend (`v4l2_abi.rs`), compiled on CI only and never run against a device. Needs Linux with v4l2loopback.
- **7.9f** macOS virtual camera (Camera Extension; needs an app bundle ... (line 262). Not started. A Camera Extension needs a Mac, an app bundle, entitlements and signing (F).
- **13.1b** Resource monitor (ResourceMonitor port, ADR-0015) for process and system ... (line 398). Windows is tested and cross-checked against Get-Counter. Linux (`/proc`) and macOS (Mach) compile and test on CI only. Needs a Linux and a macOS desktop.
- **13.1d** Linux GPU (for example DRM fdinfo) and macOS GPU ... (line 400). Not started. DRM fdinfo needs Linux; GPU figures need macOS.
- **14.6** Configure release packaging: Windows installer, macOS app/DMG, Linux AppImage/Flatpak ... (line 427). 14.6a ticked; open through 14.6b.
- **14.6b** Flatpak or distribution packages; permissions and dependencies validated on ... (line 429). Flatpak or distribution packages are not started (an AppImage is built by `release.yml`). Permissions and dependencies need real Linux systems; then D: the Windows installer on a user's machine.
- **17.3c** Linux and macOS I/O chosen by benchmark (io_uring or ... (line 466). Not started. io_uring or `O_DIRECT` needs Linux, `F_NOCACHE` needs macOS; any new crate needs a licence check and the owner.

## F. Waiting for accounts, signing, a release or a legal review

5 boxes.

- **1.5a** Owner and legal approval of the final license. Still ... (line 30). `LICENSE` is 0.2-DRAFT and says it is not in force. Open: §8.1 governing law, legal review of §3.6 (non-compete), CLA or DCO, the time-delayed open-source clause, a trademark policy. Needs the owner and counsel; nothing for code agents.
- **11.7f** Updates page and update notice (ADR-0036): running version, the ... (line 369). The page and the notice are tested headless with a fake release feed (`316bdc1`, `5f826e8`). The check never runs at version `0.0.0` or in a debug build. Left: an update offered and installed for real, which needs two published releases (14.8b).
- **14.7** Implement signing/notarization where credentials exist; record blockers rather than ... (line 430). Nothing is code-signed: there is no certificate (ADR-0035 "Context"). Needs an Authenticode certificate, an Apple Developer ID and notarization. The release workflow must keep calling unsigned builds unsigned.
- **14.8** Generate release notes, checksums, SBOM and artifacts; test clean ... (line 431). 14.8a ticked; open through 14.8b.
- **14.8b** SBOM; upgrade and rollback from one published release to ... (line 433). No SBOM: the tool is not chosen (C first: a new tool needs an ADR). Upgrade and rollback need two published releases; none exists (`gh release list` is empty).

## Open GitHub issues

`gh issue list --repo BuuDevOff/OpenRecord --state all` and `gh pr list
--state open` were run on 2026-12-22 at 10:13 UTC. Both returned nothing.
The repository has no issue and no open pull request, open or closed.
Work goes straight to `main` (see 1.7b and 1.8), so no problem is tracked
on GitHub. The ones below are tracked only in documents. They are listed
here so that none is dropped. None of them is fixed by this review.

### Problems tracked only in documents

- `docs/security/threat-model.md` §7, gaps most serious first:
  1. updates and plugins are not signed;
  2. the elevated camera setup trusts a user-writable folder;
  3. plugin processes have the user's full rights;
  4. plain RTMP sends the key in clear;
  5. a key pasted into a server URL is saved;
  6. the camera writer mutex can be taken by another account;
  7. uninstalling leaves secrets and settings;
  8. no log redaction layer;
  9. the `asInvoker` manifest is not checked on the released executable.
- `docs/security/fuzzing.md`, "Not covered yet": SRT, FLV reading, the
  RTMP handshake end to end, chat parsers, `apply_pending` with damaged
  files, image sequences and stingers, codec configuration records, the
  Linux camera path, Media Foundation readers, the packet store's records,
  and coverage.
- `docs/progress/capture-status.md`, "Found while auditing": several GPU
  test files (`d3d11_parity`, `d3d11_compositor`, `d3d11_transitions`,
  `d3d11_preview_parity`, `scene_composer`, `d3d11_device`) always try the
  default hardware adapter after WARP, with no switch to stay on WARP.
  That clashes with the rule that agents run GPU tests on WARP only.
  `ports/capture/consent.rs` also calls protected content "4.9" where the
  audits use 4.10.
- `docs/progress.md`, "Found, not fixed":
  - a mixer strip shows its sends twice;
  - after a change, other tooltips name the default keys;
  - the monitor latency leaves out the compensation delays and the ring's
    priming;
  - tap times are not moved back by the output latency.
- `docs/adr/README.md` has no row for six ADR files at the pinned commit:
  0208, 0230, 0232, 0235, 0237 and 0246 (16.3).
- `docs/security/privacy.md` says scenes are saved in `scenes.json`, while
  the app saves them in `scene-collections/` (16.3, 13.7).
- Audits behind the code:
  - `audio-status.md` says no transport sends a second audio track, but
    `crates/streaming/src/transport.rs` takes Twitch's two tracks
    (ADR-0181). An audio lane was editing that file during this review.
  - `ui-status.md` says the language choice is not saved, the backup
    section is not compiled and the stage fix is not committed; all three
    are done (`a263080c`, `bf546046`, `b13a3090`).
  - `capture-status.md` says the region is not captured and the preview
    cannot reconnect; both are done in the application crate since
    `1788cc9e` and `40fd8952`, and wait for wiring (4.5b, 4.5c).

## Licensing state

- **Licence of Open Record.** `LICENSE` is "Version 0.2-DRAFT
  (2026-12-12)" and says it is "NOT YET IN FORCE". Commercial use is
  decided (1.5b). Still open: governing law, the legal review of §3.6, CLA
  or DCO, the time-delayed open-source clause, a trademark policy, and the
  holder of record (1.5a, 1.6). It is not OSI open source and is not
  called that.
- **Dependency checks, run for this review** at the pinned line with the
  local cargo-deny 0.22.3, `--offline`:
  - `cargo deny check licenses`: "licenses ok";
  - `check bans sources`: "bans ok, sources ok", with 43 duplicate-version
    warnings;
  - `check advisories`: "advisories ok" against a local advisory database
    fetched on 2026-12-22.
  - With 0.22.3 all five entries of `deny.toml`'s `ignore` list
    (RUSTSEC-2026-0192, -0370, -0371, -0372, RUSTSEC-2024-0436) are
    reported as "advisory was not encountered", although the crates they
    name are still in `Cargo.lock` (ttf-parser 0.25.1, zvariant 5.15.1,
    paste 1.0.15). The cause was not established. A change in how newer
    cargo-deny scopes unmaintained advisories is a guess, not a finding.
  - CI pins 0.20.2 (`.github/workflows/deny.yml`), and its run on
    `d13beaed` passed. Review the ignore list before raising that pin.
- **The matrix is stale.** `docs/licensing/dependency-license-matrix.md`
  was read at `7af8869` with 728 packages in `Cargo.lock`; the lock now
  holds 778. Its own rule is to re-run it whenever `Cargo.lock` changes.
  Its line "a third-party notices file ... not done yet" predates the
  `cargo-about` step of `release.yml`, which writes
  `THIRD-PARTY-NOTICES.html` into each package and fails on an unknown
  licence.
- **Still open for the owner:**
  - the `deny.toml` proposals (MPL-2.0, CC0-1.0, a GPL codec ban list);
  - `NOTICE` against `LICENSE` §3.9;
  - the H.264, HEVC, AV1 and AAC patent posture (H.264 through NVENC and
    AAC through Media Foundation ship today), openh264, the AOMedia
    notice, Windows N editions (2.4c);
  - whether `ring` may be a direct dependency of the plugins crate
    (`43fdc222`, `docs/owner-checks.md`);
  - an SBOM tool (14.8b).
- **What changed since the matrix.** 43 crate names entered `Cargo.lock`
  after `7af8869`, among them `ureq`, `winresource`, `criterion` and
  `proptest`. Direct dependency lines were also added to workspace
  manifests: `ureq`, `rustls` and `ring` (`f3fe78ca`), `winresource`
  (`9e97aada`), `raw-window-handle` (`3ef3ebe8`), `crc32fast` (`bd8d801b`),
  `fs4` (`2d0e85aa`), `resvg` (`c692fc3b`), and `ring` for the plugins
  crate (`60c0f06e`). Each of those crates was already in the lock
  through another crate. Whether each addition was recorded in an ADR is
  not checked here; the matrix re-run covers their licences, and
  `cargo deny check licenses` passes. `Cargo.lock` and `deny.toml` did not
  change between `06d62de3`, where the local check ran, and the pinned
  commit.
- **No GPL code ships.** The current workflow forbids new dependencies.
  Opus, VP8 and VP9, SRT, WHIP, a browser engine and wasmtime all wait on
  that rule (C).

## Release gates and the shortest path to each

`TASK.md` section 16 says to "Publish alpha, beta and stable only when
their respective acceptance gates pass". It does not define the gates.
Neither does ADR-0035 (which only says a release is a decision) or
`CONTRIBUTING.md` (which says not to call a release alpha, beta or stable
before its gate passes). Defining them is 16.5's owner decision.

The gates below are **a proposal of this review**, drawn from `TASK.md`
(the header's "first-class targets", section 15's proposed goals, and
sections 1 and 14) and from what the code shows. Each step names the list
and the boxes it closes. Every gate starts with the same step 0.

**Step 0, for every gate: a green CI on the release commit.** Today no
`ci` run on `main` has passed since `dc825184` (see "CI state"). The
workflow needs runs that are not cancelled, for example by not cancelling
runs on `main`, or by a release branch. Changing the workflow's concurrency
is a repository change for the owner. Then `ci` and `cargo-deny` must pass
on the commit that sets the version.

### Alpha (proposed): a Windows pre-release for testers

What it means: the Windows x64 installer does what `README.md` says, with
NVIDIA NVENC or rav1e, on the owner's machine. It is honest about what is
not wired and unsigned. Linux and macOS archives may ship, marked
untested.

Shortest path:

1. **C, the owner:**
   - the holder of record and CLA or DCO (1.6; `CONTRIBUTING.md` puts
     the CLA before the first alpha);
   - the patent posture for what ships: H.264 and HEVC through NVENC,
     AAC through Media Foundation (2.4c);
   - the gates themselves (16.5).
2. **D, the owner on the RTX 3090 Ti, idle:**
   - the ignored NVENC scene tests (2.1d.2b.3c);
   - `docs/owner-checks.md` "Record, Pause and Go Live" (9.6c) and
     "Disk space" (8.4b, 8.5);
   - the live credential store test, since Go Live reads keys from it
     (9.3a);
   - the virtual camera install (7.9d);
   - the installer on a real machine (part of 14.6b);
   - real screenshots for `README.md` (16.1).
3. **A, docs:** the user guide brought up to the pinned commit (16.2), and
   the ADR index rows (16.3).
4. **F:**
   - an alpha licence text in force for testers, approved by the owner
     (part of 1.5a; the final text and the legal review can wait for
     stable);
   - builds are unsigned (14.7), recorded and not solved: the release
     notes say so.

Nothing in lists B or E blocks this alpha, if its notes say what is not
in the app.

### Beta (proposed): V1 complete on Windows

What it means: every V1 feature the owner asked for is in the app on
Windows, and measured: the scene with studio mode on both canvases,
multistream with per-destination profiles, Instant Delay, the audio
routing with real devices, recovery, and plugins as the owner scopes them.
Upgrading from the alpha works.

Shortest path, after the alpha:

1. **B, all of it:** wire every box of list B (29 boxes at this review),
   most of them one composition-root change each:
   - region capture (4.5c) and Reconnect (4.5b);
   - Media Foundation encoders (2.1e.2b, 7.1c.2, 7.2b);
   - the monitor output (6.5, 6.6);
   - media meters and the preview's pressure signal (13.1e.3, 4.9), the
     transfer counts (4.6b) and the adaptive policy (13.3);
   - a chat provider joined in the app (10.3);
   - shutdown, crash logs and safe mode (13.4);
   - the plugin host (12.1, 12.4);
   - the Instant Delay hook and ring (17.2c, 17.3e), once the delay
     service of list A exists;
   - toasts and background shortcuts (3.3); the projector also needs
     the owner's leave, since it opens windows.
2. **A, the V1 features still in code:**
   - the Mobile canvas on the pipeline (5.5, 5.6, 5.8, 8.1f);
   - studio mode's Program on both canvases, with transitions on Record
     and Go Live (5.7a, 5.7b);
   - per-destination canvas, rate and audio profiles (9.4b);
   - a camera capture session (4.4, 5.2a);
   - audio device settings and buffer sizes (6.10b);
   - application audio (6.2c);
   - the Instant Delay service that runs the controller and implements
     `InstantDelayControl` (17.5b to 17.5e, 17.6a to 17.6d, 17.8a to
     17.8c, 17.9a, 17.9b), then the list A items the owner keeps for V1
     (17.2d, 17.4a, 17.4b, 17.10a to 17.10e); 17.7 is optional;
   - OAuth sign-in on the Accounts page (9.3), and the monitoring device
     picker (6.1i);
   - chat providers and alerts (10.1, 10.2, 10.6);
   - the encoder settings (7.3);
   - the hub (7.6);
   - output lifecycle (7.7);
   - the capability plan (3.2);
   - localization (3.5);
   - the security code gaps (13.5, 13.6).
3. **C, the owner:**
   - accept or amend the proposed ADRs behind shipped features: at least
     0060 to 0064 (2.1b.2 to 2.1h.2), 0089 (17.1a), 0121 (8.3), 0126
     (8.6g) and 0129 (5.1);
   - solo mode (6.1q);
   - the routing specification (6.1z);
   - game capture (4.1c);
   - the reduce-transparency backdrop (11.2c);
   - ADR-0233's registry questions (12.4, 12.6), if plugins are in the
     beta.
4. **D, hardware and live runs:**
   - AMD and Intel GPUs through Media Foundation (7.2b);
   - the owner's looks at every list D item on Windows;
   - real devices (6.2b, 6.11b, 6.1v);
   - the OBS baseline and scenarios (15.1 to 15.7);
   - Instant Delay benchmarks and long sessions (17.11a, 17.11b).
5. **F:**
   - Windows code signing (14.7);
   - an SBOM and an upgrade from the alpha to the beta, which exercises
     11.7f and 14.8b.

### Stable (proposed): every first-class target, or a recorded exception

What it means: the `TASK.md` header names Windows, Linux and macOS as
first-class targets. Stable needs each one verified. For any of them the
owner leaves out, the release notes must say so (15.8, 17.11c). The licence
must be final.

Shortest path, after the beta:

1. **E, all of it:** list E's 16 boxes:
   - Linux and macOS windows (3.1b, 3.1c);
   - capture (4.2, 4.3);
   - GPU interop (4.6b.2);
   - multitrack runs (6.1k);
   - the Linux CI pass of `playback_ffprobe` (7.8b);
   - the virtual cameras (7.9e, 7.9f);
   - resource figures (13.1b, 13.1d);
   - packages (14.6b);
   - ring I/O (17.3c).
   This needs a Linux desktop (Wayland and X11) and Apple Silicon and
   Intel Macs.
2. **D:** every OS and backend pair run or marked (15.8, 17.11c).
3. **F, the owner and counsel:**
   - the final licence and the legal review (1.5a);
   - signing and notarization on every platform (14.7);
   - accounts on the platforms for real streaming tests (9.9);
   - provider metadata (9.8);
   - OAuth registrations (9.3).
4. **C:**
   - branch protection with `ci` and `cargo-deny` required (1.7b), so
     that releases come from reviewed pull requests (1.8);
   - the standing rules of section 0, closed or kept open by the owner's
     choice.

## Counts per list

| List | Boxes | Of which standing rules | Of which candidates to tick |
| --- | ---: | ---: | ---: |
| A. Code left that agents can write on this Windows machine | 93 | 0 | 1 |
| B. Built and tested, waiting only for wiring into the app | 29 | 0 | 0 |
| C. Waiting for an owner decision | 57 | 11 | 3 |
| D. Waiting for hardware or a live run | 39 | 0 | 2 |
| E. Waiting for Linux or macOS | 16 | 0 | 0 |
| F. Waiting for accounts, signing, a release or a legal review | 5 | 0 | 0 |
| **Total** | **239** | **11** | **6** |

## Re-running this review

1. List the unchecked boxes:
   `awk '/^\s*- \[ \]/{print NR}' TASK.md | wc -l`. That gave 239 at
   the pinned commit.
2. For each box, check that its entry's evidence still holds. Use
   `git grep` on `apps/desktop` for wiring (list B), and the "Not done" and
   "Consequences" sections of its ADR.
3. Run `gh issue list --repo BuuDevOff/OpenRecord --state all`.
4. Run `cargo deny --offline check licenses bans sources` and
   `cargo deny check advisories`.
5. Run `gh run list --workflow ci --branch main` for the CI state.

The boxes move fast: the lead ticks them, and wiring lanes empty list B.
Redo this review before each release decision instead of trusting these
counts.
