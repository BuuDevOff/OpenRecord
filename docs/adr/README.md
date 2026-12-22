# Architecture Decision Records

This directory contains the architectural decisions that shape Open Record.
Each ADR is numbered, dated and immutable once accepted. A later ADR can
supersede an earlier one; we never edit history.

## Index

| ID       | Title                                                 | Status   |
|----------|-------------------------------------------------------|----------|
| [0001](0001-gpui-as-ui-framework.md) | GPUI as the UI framework                 | accepted |
| [0002](0002-hexagonal-architecture.md) | Hexagonal architecture                 | accepted |
| [0003](0003-cargo-workspace-layout.md) | Cargo workspace layout                 | accepted |
| [0004](0004-gpui-version-pin.md)     | GPUI version pin and first window        | accepted |
| [0005](0005-encoder-abstraction.md)  | Encoder abstraction                      | accepted |
| [0006](0006-capture-abstraction.md)  | Capture abstraction                      | accepted |
| [0007](0007-media-clock-and-encode-loop.md) | Media clock, encode loop and pipeline threading | accepted |
| [0008](0008-windows-display-capture.md) | Windows display capture with Windows.Graphics.Capture | accepted |
| [0009](0009-software-av1-encoder.md) | Software AV1 encoder (rav1e) as the cross-platform fallback | accepted |
| [0010](0010-fragmented-mp4-muxer.md) | Fragmented MP4 muxer written in-house | accepted |
| [0011](0011-cpu-converter-and-recording-pipeline.md) | CPU frame converter and the recording pipeline | accepted |
| [0012](0012-constant-rate-canvas-and-truncation-recovery.md) | Constant-rate canvas pacing and truncation recovery | accepted |
| [0013](0013-durable-checkpoints-and-recovery-journal.md) | Durable checkpoints and the recovery journal | accepted |
| [0014](0014-destinations-platform-catalog-and-credential-storage.md) | Destinations, platform catalog and credential storage | accepted |
| [0015](0015-resource-monitoring.md) | Resource monitoring with the operating system's own counters | accepted |
| [0016](0016-virtual-camera.md) | Virtual camera through the OS camera frameworks and a shared frame ring | proposed |
| [0017](0017-gpu-texture-interop.md) | GPU texture interop: device ownership, GpuTextureHandle contract, synchronization, threading | accepted |
| [0018](0018-nvenc-hardware-encoding.md) | NVENC hardware encoding, and H.264/HEVC in fragmented MP4 | accepted |
| [0019](0019-real-time-audio-engine-and-threading.md) | Real-time audio engine and threading | accepted |
| [0020](0020-audio-video-sync-and-drift-correction.md) | Audio/video synchronization and drift correction | accepted |
| [0021](0021-audio-routing-model-and-graph-engine.md) | Audio routing model and graph engine | accepted |
| [0022](0022-multitrack-audio-encoding-and-output.md) | Multitrack audio encoding and output | accepted |
| [0023](0023-stream-output-transports-fan-out-and-failure-isolation.md) | Stream output transports, fan-out and failure isolation | proposed |
| 0024 | Not written: reserved for SRT, deferred by ADR-0023 | — |
| [0025](0025-startup-recovery-scanner-and-repair.md) | Startup recovery scanner, repair to a separate file and validation | accepted |
| [0026](0026-scene-model-collections-undo-and-persistence.md) | Scene model, collections, undo/redo and persistence | proposed |
| [0027](0027-record-control-from-the-app.md) | Record control from the app | proposed |
| [0028](0028-program-preview-of-the-active-scene.md) | Program preview of the active scene | proposed |
| [0029](0029-arranging-items-on-the-canvas.md) | Arranging items on the canvas | proposed |
| [0030](0030-gpu-program-preview.md) | Program preview drawn on the GPU | proposed |
| [0031](0031-recovery-at-startup-and-the-recovery-report.md) | Recovery at startup and the recovery report | proposed |
| [0032](0032-keeping-the-blur-through-maximize-and-restore.md) | Keeping the blur through maximize and restore | proposed |
| [0033](0033-virtual-camera-self-install.md) | The app installs its virtual camera component, and the user names the camera | proposed |
| [0034](0034-preview-exposure.md) | Render only what can be seen (preview exposure) | proposed |
| [0035](0035-automatic-releases-from-the-workspace-version.md) | Automatic releases from the workspace version | proposed |
| [0036](0036-update-check-against-github-releases.md) | Update check against the GitHub releases | proposed |
| [0040](0040-headless-ui-test-harness.md) | Headless UI tests on GPUI's test platform | proposed |
| [0041](0041-workspace-layout-and-its-persistence.md) | The Production workspace layout and its persistence | proposed |
| [0050](0050-encode-hot-path-pacing-readout-and-metrics.md) | Encode hot path: present-on-arrival pacing, allocation-free NVENC readout and encode metrics | proposed |
| [0051](0051-one-copy-packets-and-asynchronous-durability.md) | One-copy packets, reused fragment buffers and asynchronous durability | proposed |
| [0052](0052-adaptive-quantization-in-the-nvenc-mapping.md) | Adaptive quantization and lookahead in the NVENC mapping | proposed |
| [0053](0053-h264-and-hevc-next-to-audio-in-fragmented-mp4.md) | H.264 and HEVC next to audio in fragmented MP4 | proposed |
| [0060](0060-graphics-backend-per-platform.md) | Graphics backend per platform | proposed |
| [0061](0061-media-pipeline-canvases-scene-compositor-and-output-fan-out.md) | Media pipeline: canvases, scene compositor and output fan-out | proposed |
| [0062](0062-hardware-encoder-backends-selection-probing-and-loading.md) | Hardware encoder backends: selection, probing and loading | proposed |
| [0063](0063-storage-layout-formats-migrations-and-recording-library.md) | Storage layout, formats, migrations and the recording library | proposed |
| [0064](0064-plugin-abi-manifest-capabilities-and-isolation.md) | Plugin ABI, manifest, capabilities and isolation | proposed |
| [0065](0065-platform-integration-ports.md) | Platform integration ports | proposed |
| [0070](0070-classic-mp4-and-mov-writers.md) | Classic MP4, MOV, Matroska and WebM writers | proposed |
| [0071](0071-real-time-audio-effects.md) | Real-time audio effects | proposed |
| [0072](0072-go-live-on-the-program-shared-with-the-recording.md) | Go Live on the program shared with the recording | proposed |
| [0073](0073-salvage-progress-and-fragment-checksums.md) | Salvage past damage, recovery progress and fragment checksums | proposed |
| [0074](0074-audio-in-the-app.md) | Audio in the app | proposed |
| [0075](0075-sound-on-the-program-pipeline.md) | Sound on the program pipeline | proposed |
| [0076](0076-window-capture-through-windows-graphics-capture.md) | Window capture through Windows.Graphics.Capture | proposed |
| [0077](0077-dxgi-desktop-duplication-display-fallback.md) | DXGI Desktop Duplication as the display capture fallback | proposed |
| [0078](0078-studio-mode-on-both-canvases.md) | Studio mode on both canvases | proposed |
| [0079](0079-scene-transitions-in-the-compositor.md) | Scene transitions in the compositor | proposed |
| [0080](0080-flac-and-pcm-encoders.md) | FLAC and PCM encoders in Rust | proposed |
| [0081](0081-channel-layout-per-output-track.md) | Channel layout per output track | proposed |
| [0082](0082-recording-file-names-from-a-pattern.md) | Recording file names from a pattern | proposed |
| [0083](0083-splitting-a-recording-into-consecutive-files.md) | Splitting a recording into consecutive files | proposed |
| [0084](0084-disk-space-monitor-and-emergency-reserve.md) | Disk space monitor and the emergency reserve file | proposed |
| [0085](0085-srt-passphrase-credential-kind.md) | SRT passphrase credential kind | proposed |
| [0086](0086-plugin-manifest-file-and-capability-gate.md) | Reading the plugin manifest file and the capability gate | proposed |
| [0087](0087-chat-global-core-model.md) | Chat Global core model | proposed |
| [0088](0088-media-pipeline-metrics.md) | Media pipeline metrics in the telemetry adapter | proposed |
| [0089](0089-dynamic-stream-delay-and-shared-encoded-packet-storage.md) | Dynamic stream delay and shared encoded packet storage | proposed |
| [0090](0090-record-and-go-live-on-one-encoder.md) | Record and Go Live on one encoder | proposed |
| [0095](0095-preview-quality-and-interface-scale.md) | Preview quality, and why the interface scale follows the system | proposed |
| [0097](0097-encoder-settings-check-and-rav1e-rate-mapping.md) | Check encoder settings by name and map them to rav1e | proposed |
| [0098](0098-flac-and-pcm-in-matroska.md) | FLAC and PCM in Matroska | proposed |
| [0100](0100-timestamp-guard-before-muxing.md) | Timestamp guard before muxing | proposed |
| [0103](0103-layer-blend-modes.md) | Layer blend modes in the compositor | proposed |
| [0105](0105-hdr-p010-tone-mapping-and-range.md) | P010, PQ and HLG, tone mapping to SDR, and full range | proposed |
| [0106](0106-preview-device-loss-recovery-and-throttling.md) | Preview device loss recovery and throttling under load | proposed |
| [0107](0107-capture-regions-and-display-layout.md) | Capture regions and display layout | proposed |
| [0108](0108-video-device-enumeration-negotiation-and-reconnect.md) | Video device enumeration, mode negotiation and reconnect | proposed |
| [0109](0109-meter-ballistics-in-the-engine.md) | Meter ballistics in the engine | proposed |
| [0110](0110-input-gain-trim.md) | Input gain trim | proposed |
| [0111](0111-limiter-entry-ceiling-and-first-noise-floor.md) | Limiter entry ceiling and the suppressor's first noise floor | proposed |
| [0112](0112-graph-validation-and-fading-out-removed-nodes.md) | Graph validation and fading out removed nodes | proposed |
| [0113](0113-monitor-buffers-latency-and-feedback-prevention.md) | Monitor buffers, path latency and feedback prevention | proposed |
| [0118](0118-localization-catalog-and-language-choice.md) | Localization catalog and language choice | proposed |
| [0119](0119-rotation-knob-safe-areas-and-canvas-menus.md) | Rotation knob, safe areas and canvas menus | proposed |
| [0121](0121-replay-buffer-of-encoded-packets.md) | Replay buffer of encoded packets | proposed |
| [0122](0122-screenshots-recording-library-and-remux.md) | Screenshots, the recording library and remuxing to classic MP4 | proposed |
| [0123](0123-recording-container-choice.md) | Recording container choice | proposed |
| [0124](0124-encoder-profiles-and-shared-encoded-packets.md) | Encoder profiles and shared encoded packets | proposed |
| [0126](0126-dismissing-unrecoverable-recordings-and-confirmed-only-repair.md) | Dismissing unrecoverable recordings, and a repair of the confirmed part only | proposed |
| [0127](0127-blend-modes-and-source-filters-in-scenes.md) | Blend modes and source filters in scenes | proposed |
| [0128](0128-transfer-counters-and-device-bridge.md) | Transfer counters per device and a bridge between two devices | proposed |
| [0129](0129-several-scene-collections-and-switching.md) | Several scene collections and switching between them | proposed |
| [0130](0130-canvas-set-shared-captures-and-idle-canvases.md) | Canvas set, shared captures and idle canvases | proposed |
| [0132](0132-live-pacing-counters-protected-content-and-capture-consent.md) | Live pacing counters, protected content and capture consent | proposed |
| [0135](0135-node-editor-model-and-patchbay-view.md) | Node editor model in the domain, patchbay view in GPUI | proposed |
| [0136](0136-separate-output-mixes-and-audio-per-destination.md) | Separate output mixes and audio per destination | proposed |
| [0137](0137-wasapi-endpoint-details-and-application-sessions.md) | WASAPI endpoint details and application audio sessions | proposed |
| [0138](0138-track-layouts-in-recordings.md) | Track layouts in recordings | proposed |
| [0139](0139-text-sources-drawn-with-the-system-fonts.md) | Text sources drawn with the system fonts | proposed |
| [0140](0140-window-keys-across-restarts-and-the-pointer-in-duplication.md) | Window keys across restarts, and the pointer in duplication frames | proposed |
| [0141](0141-stinger-transitions.md) | Stinger transitions | proposed |
| [0144](0144-filter-switches-effect-edits-and-source-inspector.md) | Filter switches, undoable effect edits and the source inspector | proposed |
| [0146](0146-stream-timestamp-guard-and-live-health.md) | Guard the stream's timestamps and report the live stream's health | proposed |
| [0148](0148-replay-screenshot-and-library-in-the-production-tab.md) | Replay, Screenshot and the recordings library in the Production tab | proposed |
| [0149](0149-output-choices-in-the-preferences.md) | Output choices in the preferences | proposed |
| [0151](0151-patchbay-in-the-mixer-dock-and-its-viewport.md) | The patchbay in the mixer dock, its viewport and its activity | proposed |
| [0152](0152-destination-mixes-on-the-program-pipeline.md) | Destination mixes on the program pipeline | proposed |
| [0153](0153-simple-and-advanced-routing-modes.md) | Simple and Advanced modes over one audio routing | proposed |
| [0154](0154-per-source-monitoring.md) | Per-source monitoring | proposed |
| [0155](0155-per-source-sync-offset.md) | Per-source sync offset | proposed |
| [0156](0156-third-party-audio-plugins-out-of-process.md) | Third-party audio plugins out of process, and latency compensation | proposed |
| [0157](0157-high-contrast-palette-following-the-system.md) | High-contrast palette following the system | proposed |
| [0158](0158-localization-coverage-and-text-made-off-the-draw-path.md) | Localization coverage and text made off the draw path | proposed |
| [0159](0159-settings-archive-export-import-and-reset.md) | Settings archive: export, import and reset | proposed |
| [0160](0160-changeable-shortcuts-of-the-production-tab.md) | Changeable shortcuts of the Production tab | proposed |
| [0161](0161-interface-scale-and-motion-in-the-display-settings.md) | Interface scale and motion in the display settings | proposed |
| [0162](0162-transport-bar-resource-and-output-indicators.md) | Transport bar resource and output indicators | proposed |
| [0163](0163-what-the-program-preview-draws.md) | What the program preview draws: effects, text and the Program's stinger | proposed |
| [0164](0164-video-device-source-settings-and-polled-hotplug.md) | Video device source settings and polled hotplug | proposed |
| [0165](0165-slideshow-sources.md) | Slideshow sources | proposed |
| [0166](0166-canvas-preview-switches-and-fullscreen-projectors.md) | Canvas preview switches and fullscreen projectors | proposed |
| [0167](0167-capability-report-and-graceful-fallbacks.md) | Capability report and graceful fallbacks | proposed |
| [0168](0168-item-shortcuts-and-overlay-cursors.md) | Item shortcuts in the item menu, and the overlay's cursors | proposed |
| [0169](0169-patchbay-context-menus-and-the-dock-following-the-routing-mode.md) | Patchbay context menus, and the dock following the routing mode | proposed |
| [0170](0170-processor-meters.md) | Meters on processor nodes | proposed |
| [0173](0173-audio-file-sources.md) | Audio file sources | proposed |
| [0176](0176-file-splitting-in-the-app.md) | File splitting on the program pipeline, its names and its setting | proposed |
| [0177](0177-matroska-remux-and-remux-at-exit.md) | Remuxing Matroska and WebM recordings, and the remux at exit | proposed |
| [0178](0178-destination-stream-profiles.md) | Stream profiles per destination | proposed |
| [0179](0179-upload-estimate-and-optional-stream-relay.md) | Upload estimate before Go Live, and an optional stream relay | proposed |
| [0180](0180-feeding-the-virtual-camera-from-the-program.md) | Feeding the virtual camera from the program | proposed |
| [0181](0181-enhanced-rtmp-multitrack-audio.md) | Enhanced RTMP multitrack audio for the VOD track | proposed |
| [0182](0182-node-colours-and-track-labels-in-the-mixer-and-matrix.md) | Colours on every node, and track labels edited from the mixer and the matrix | proposed |
| [0183](0183-audio-devices-in-settings.md) | Audio devices in Settings | proposed |
| [0184](0184-sends-to-aux-buses.md) | Sends to Aux buses, before and after the fader | proposed |
| [0186](0186-routing-views-follow-changes-and-share-gestures.md) | Routing views follow each other's changes and share gesture numbers | proposed |
| [0189](0189-oauth-sign-in-with-pkce-and-a-loopback-redirect.md) | OAuth sign-in with PKCE and a loopback redirect | proposed |
| [0190](0190-stream-titles-and-simultaneous-stream-terms.md) | Stream titles per destination, and platform terms on simultaneous streams | proposed |
| [0191](0191-canvas-and-track-selection-of-a-recording.md) | Which canvases and audio tracks a recording records | proposed |
| [0193](0193-video-file-sources.md) | Video file sources | proposed |
| [0194](0194-studio-program-view-shared-captures-and-stingers.md) | The Program view of studio mode, its shared captures and its stingers | proposed |
| [0195](0195-fades-and-wipes-in-the-program-preview.md) | Fades and wipes in the program preview | proposed |
| [0196](0196-display-regions-and-the-display-picker.md) | Display regions and the display picker | proposed |
| [0197](0197-source-statuses-in-the-source-tree-and-inspector.md) | Source statuses in the source tree and the inspector | proposed |
| [0198](0198-cheaper-cpu-source-filters-and-kept-filtered-copies.md) | Cheaper CPU source filters, and filtered copies kept between preview frames | proposed |
| [0199](0199-monitor-playback-output.md) | The monitor playback output | proposed |
| [0200](0200-routing-node-kinds-and-latency-compensation-in-the-engine.md) | Routing node kinds, and latency compensation run by the engine | proposed |
| [0201](0201-wasapi-device-periods-and-process-loopback.md) | WASAPI device periods and process loopback streams | proposed |
| [0204](0204-stem-export-of-recorded-audio-tracks.md) | Stem export of recorded audio tracks | proposed |
| [0206](0206-native-file-dialogs-notifications-and-window-placement.md) | Native file dialogs, notifications, clipboard and window placement | proposed |
| [0207](0207-localization-of-the-production-views-and-coverage-by-default.md) | Localization of the Production views and coverage by default | proposed |
| [0208](0208-settings-search-and-missing-service-lines.md) | Settings search, and a line for a missing service | proposed |
| [0209](0209-accessible-names-and-the-screen-reader-walk.md) | Accessible names, and the screen reader walk | proposed |
| [0212](0212-packet-store-medium-port-cursors-and-retention.md) | The packet store's medium port, cursors, retention and hand-off | proposed |
| [0213](0213-delayed-output-timeline-in-whole-frames.md) | The delayed output timeline in whole frames, and audio at splices | proposed |
| [0214](0214-chat-providers-moderation-sanitizing-and-rate-limits.md) | Chat providers, moderation, sanitizing and rate limits | proposed |
| [0215](0215-plugin-host-interface-over-stdio.md) | The plugin host interface, a versioned protocol on standard input and output | proposed |
| [0216](0216-upgrade-fixtures-soak-tests-and-the-hardware-test-plan.md) | Upgrade fixtures, soak and leak tests, and the hardware test plan | proposed |
| [0219](0219-graceful-shutdown-crash-logs-safe-mode-and-telemetry-consent.md) | Graceful shutdown, redacted crash logs, safe mode and the telemetry consent | proposed |
| [0220](0220-opt-in-adaptive-resource-policy.md) | An opt-in adaptive resource policy that never lowers a recording without leave | proposed |
| [0221](0221-benchmark-harness-and-objective-quality.md) | The benchmark harness, and PSNR and SSIM over decoded frames | proposed |
| [0223](0223-delay-ring-file-blocks-ram-window-and-activation.md) | The delay ring file: blocks, the RAM window and activation | proposed |
| [0224](0224-leak-guard-fallback-order-and-emergency-slate.md) | The leak guard, the fallback order and the emergency slate | proposed |
| [0225](0225-instant-delay-settings-page-and-user-presets.md) | The Instant Delay settings page, its saved settings and the user presets | proposed |
| [0226](0226-flac-lpc-and-lossless-tracks-in-recordings.md) | LPC in the FLAC encoder, and FLAC and PCM tracks in recordings | proposed |
| [0227](0227-creation-time-and-picture-exact-playback-checks.md) | The creation time of written files, and picture-exact playback checks | proposed |
| [0228](0228-recording-library-port-and-recycle-bin.md) | The recording library port, its adapter and the recycle bin | proposed |
| [0230](0230-instant-delay-controller-state-mailbox-and-transitions.md) | The Instant Delay controller: its state, its mailbox and how it changes the delay | proposed |
| [0231](0231-lanes-fed-by-a-cursor-of-the-packet-store.md) | Lanes fed by a cursor of the packet store | proposed |
| [0232](0232-chat-panel-and-chat-widget-source.md) | The chat panel, and the chat widget as a scene source | proposed |
| [0233](0233-plugin-packages-trust-and-registry.md) | Plugin packages as signed folders, the trust store and the registry index | proposed |
| [0234](0234-one-destination-stopped-and-started-while-live.md) | One destination stopped and started while live | proposed |
| [0235](0235-delay-per-destination-competitive-protection-and-delayed-audio.md) | A delay per destination, Competitive Protection and audio delayed with the video | proposed |
| [0236](0236-store-hook-quick-control-and-delay-shortcuts.md) | The packet store's hook, the quick control and the delay shortcuts | proposed |
| [0237](0237-media-foundation-h264-and-hevc-encoder-backends.md) | Media Foundation H.264 and HEVC encoder backends | proposed |
| [0238](0238-hdr-static-metadata-and-full-range-nv12.md) | HDR static metadata as data, and full-range NV12 canvases | proposed |
| [0239](0239-alerts-alert-widget-and-widget-editors.md) | Alerts, the alert widget, and the editors of the chat and alert widgets | proposed |
| [0240](0240-render-latency-producers-and-the-stats-panel.md) | Render latency producers, frames lost by stage and the Stats panel | proposed |
| [0241](0241-recycle-bin-refuses-a-delete-for-good.md) | The recycle bin refuses any delete for good | proposed |
| [0242](0242-delay-ring-io-on-windows-and-its-folder.md) | Delay ring I/O on Windows, chosen by benchmark, and the ring's folder | proposed |
| [0243](0243-sources-kept-live-past-instant-delay.md) | Sources kept live past Instant Delay | proposed |
| [0244](0244-smart-flashback-and-smart-skip-selection.md) | Smart Flashback and Smart Skip chosen from the keyframe index | proposed |
| [0245](0245-output-encoder-settings-and-rav1e-constant-bitrate.md) | Output encoder settings per backend, and a constant bitrate on rav1e | proposed |
| [0246](0246-output-stall-limit-and-recording-sharing-check.md) | The output stall limit, how outputs end, and when a recording shares the stream's encoder | proposed |
| [0247](0247-system-notifications-as-windows-toasts.md) | System notifications as Windows toasts | proposed |
| [0248](0248-shortcut-hints-and-background-shortcuts.md) | Shortcut hints that follow the user's keys, and shortcuts that work in the background | proposed |
| [0249](0249-kept-language-and-recovery-page-controls.md) | The kept language choice and the Recovery page's controls | proposed |
| [0253](0253-platform-accounts-on-the-accounts-page.md) | Platform accounts on the Accounts page | proposed |
| [0254](0254-monitor-output-owned-by-the-app-behind-a-feedback-guard.md) | The monitor output owned by the app, behind a feedback guard | proposed |
| [0255](0255-chat-joined-in-the-app-when-the-user-opens-it.md) | Chat joined in the app when the user opens it | proposed |
| [0256](0256-plugins-run-in-the-app-after-a-permission-prompt.md) | Plugins run in the app, after a permission prompt | proposed |
| [0258](0258-instant-delay-wired-into-go-live.md) | Instant Delay wired into Go Live | proposed |
| [0260](0260-fades-and-wipes-on-the-program-canvas.md) | Fades and wipes on the program canvas, for Record and Go Live | proposed |
| [0261](0261-free-space-watch-of-the-outputs-beside-a-recording.md) | A free-space watch for each output written beside a recording | proposed |
| [0262](0262-record-placed-by-the-sharing-check-and-told-while-live.md) | Record placed by the sharing check, and told which while live | proposed |
| [0263](0263-saved-encoder-settings-reach-record-and-go-live.md) | Saved encoder settings reach Record and Go Live | proposed |
| [0264](0264-classic-mp4-and-mov-recordings-finished-in-place.md) | Classic MP4 and MOV recordings, finished in place | proposed |
| [0265](0265-crash-logs-safe-mode-and-graceful-exit-in-the-app.md) | Crash logs, safe mode and the graceful exit in the app | proposed |
| [0266](0266-adaptive-policy-and-idle-release-in-the-app.md) | The adaptive resource policy and idle release in the app | proposed |
| [0267](0267-stats-panel-fed-in-the-app.md) | The Stats panel fed by the app's own producers | proposed |
| [0269](0269-plugin-processes-in-a-job-object.md) | Plugin processes in a job object, with their limits and only their pipes | proposed |
| [0271](0271-camera-and-capture-card-capture-sessions.md) | Camera and capture card capture sessions, shared by every view | proposed |
| [0272](0272-numeric-transform-editor-and-several-items-arranged-together.md) | Numeric transform editor, and several items arranged together | proposed |
| [0273](0273-studio-mode-in-the-app.md) | Studio mode in the app: Preview edits kept off the Program, the state kept between runs, and what follows the Program | proposed |
| [0274](0274-media-playlists-and-audio-file-sources.md) | Media playlists and audio file sources | proposed |
| [0276](0276-a-pipeline-per-running-canvas.md) | A program pipeline per running canvas | proposed |
| [0281](0281-benchmark-scenario-matrix-and-streaming-harness.md) | The benchmark's scenario matrix, its streaming harness and the OBS baseline protocol | proposed |
| [0282](0282-delay-leak-guard-fallback-and-delay-per-destination-in-go-live.md) | The leak guard, the fallback order and a delay per destination in Go Live | proposed |
| [0292](0292-settings-sentences-follow-the-wiring.md) | Settings says what the wiring does, and offers nothing it ignores | proposed |

## Writing a new ADR

1. Copy [`0000-adr-template.md`](0000-adr-template.md) to the next
   available number (`NNNN-short-title.md`).
2. Fill in context, decision, options considered and consequences.
3. Open a pull request referencing the TASK.md section the decision
   impacts.
4. Add the ADR to the index table above in the same pull request.

ADRs are mandatory for any decision that:

- adds or replaces a direct runtime dependency;
- introduces a platform-specific API;
- changes the public shape of a port in `openrecord-application`;
- alters the plugin manifest, ABI or distribution model;
- changes the licensing posture of the project.
