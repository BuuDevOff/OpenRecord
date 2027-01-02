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
| [0016](0016-virtual-camera.md) | Virtual camera through the OS camera frameworks and a shared frame ring | accepted |
| [0017](0017-gpu-texture-interop.md) | GPU texture interop: device ownership, GpuTextureHandle contract, synchronization, threading | accepted |
| [0018](0018-nvenc-hardware-encoding.md) | NVENC hardware encoding, and H.264/HEVC in fragmented MP4 | accepted |
| [0019](0019-real-time-audio-engine-and-threading.md) | Real-time audio engine and threading | accepted |
| [0020](0020-audio-video-sync-and-drift-correction.md) | Audio/video synchronization and drift correction | accepted |
| [0021](0021-audio-routing-model-and-graph-engine.md) | Audio routing model and graph engine | accepted |
| [0022](0022-multitrack-audio-encoding-and-output.md) | Multitrack audio encoding and output | accepted |
| [0023](0023-stream-output-transports-fan-out-and-failure-isolation.md) | Stream output transports, fan-out and failure isolation | accepted |
| 0024 | Not written: reserved for SRT, which ADR-0312 decides | — |
| [0025](0025-startup-recovery-scanner-and-repair.md) | Startup recovery scanner, repair to a separate file and validation | accepted |
| [0026](0026-scene-model-collections-undo-and-persistence.md) | Scene model, collections, undo/redo and persistence | accepted |
| [0027](0027-record-control-from-the-app.md) | Record control from the app | accepted |
| [0028](0028-program-preview-of-the-active-scene.md) | Program preview of the active scene | accepted |
| [0029](0029-arranging-items-on-the-canvas.md) | Arranging items on the canvas | accepted |
| [0030](0030-gpu-program-preview.md) | Program preview drawn on the GPU | accepted |
| [0031](0031-recovery-at-startup-and-the-recovery-report.md) | Recovery at startup and the recovery report | accepted |
| [0032](0032-keeping-the-blur-through-maximize-and-restore.md) | Keeping the blur through maximize and restore | accepted |
| [0033](0033-virtual-camera-self-install.md) | The app installs its virtual camera component, and the user names the camera | accepted |
| [0034](0034-preview-exposure.md) | Render only what can be seen (preview exposure) | accepted |
| [0035](0035-automatic-releases-from-the-workspace-version.md) | Automatic releases from the workspace version | accepted |
| [0036](0036-update-check-against-github-releases.md) | Update check against the GitHub releases | accepted |
| [0040](0040-headless-ui-test-harness.md) | Headless UI tests on GPUI's test platform | accepted |
| [0041](0041-workspace-layout-and-its-persistence.md) | The Production workspace layout and its persistence | accepted |
| [0050](0050-encode-hot-path-pacing-readout-and-metrics.md) | Encode hot path: present-on-arrival pacing, allocation-free NVENC readout and encode metrics | accepted |
| [0051](0051-one-copy-packets-and-asynchronous-durability.md) | One-copy packets, reused fragment buffers and asynchronous durability | accepted |
| [0052](0052-adaptive-quantization-in-the-nvenc-mapping.md) | Adaptive quantization and lookahead in the NVENC mapping | accepted |
| [0053](0053-h264-and-hevc-next-to-audio-in-fragmented-mp4.md) | H.264 and HEVC next to audio in fragmented MP4 | accepted |
| [0060](0060-graphics-backend-per-platform.md) | Graphics backend per platform | accepted |
| [0061](0061-media-pipeline-canvases-scene-compositor-and-output-fan-out.md) | Media pipeline: canvases, scene compositor and output fan-out | accepted |
| [0062](0062-hardware-encoder-backends-selection-probing-and-loading.md) | Hardware encoder backends: selection, probing and loading | accepted |
| [0063](0063-storage-layout-formats-migrations-and-recording-library.md) | Storage layout, formats, migrations and the recording library | accepted |
| [0064](0064-plugin-abi-manifest-capabilities-and-isolation.md) | Plugin ABI, manifest, capabilities and isolation | accepted |
| [0065](0065-platform-integration-ports.md) | Platform integration ports | accepted |
| [0070](0070-classic-mp4-and-mov-writers.md) | Classic MP4, MOV, Matroska and WebM writers | accepted |
| [0071](0071-real-time-audio-effects.md) | Real-time audio effects | accepted |
| [0072](0072-go-live-on-the-program-shared-with-the-recording.md) | Go Live on the program shared with the recording | accepted |
| [0073](0073-salvage-progress-and-fragment-checksums.md) | Salvage past damage, recovery progress and fragment checksums | accepted |
| [0074](0074-audio-in-the-app.md) | Audio in the app | accepted |
| [0075](0075-sound-on-the-program-pipeline.md) | Sound on the program pipeline | accepted |
| [0076](0076-window-capture-through-windows-graphics-capture.md) | Window capture through Windows.Graphics.Capture | accepted |
| [0077](0077-dxgi-desktop-duplication-display-fallback.md) | DXGI Desktop Duplication as the display capture fallback | accepted |
| [0078](0078-studio-mode-on-both-canvases.md) | Studio mode on both canvases | accepted |
| [0079](0079-scene-transitions-in-the-compositor.md) | Scene transitions in the compositor | accepted |
| [0080](0080-flac-and-pcm-encoders.md) | FLAC and PCM encoders in Rust | accepted |
| [0081](0081-channel-layout-per-output-track.md) | Channel layout per output track | accepted |
| [0082](0082-recording-file-names-from-a-pattern.md) | Recording file names from a pattern | accepted |
| [0083](0083-splitting-a-recording-into-consecutive-files.md) | Splitting a recording into consecutive files | accepted |
| [0084](0084-disk-space-monitor-and-emergency-reserve.md) | Disk space monitor and the emergency reserve file | accepted |
| [0085](0085-srt-passphrase-credential-kind.md) | SRT passphrase credential kind | accepted |
| [0086](0086-plugin-manifest-file-and-capability-gate.md) | Reading the plugin manifest file and the capability gate | accepted |
| [0087](0087-chat-global-core-model.md) | Chat Global core model | accepted |
| [0088](0088-media-pipeline-metrics.md) | Media pipeline metrics in the telemetry adapter | accepted |
| [0089](0089-dynamic-stream-delay-and-shared-encoded-packet-storage.md) | Dynamic stream delay and shared encoded packet storage | accepted |
| [0090](0090-record-and-go-live-on-one-encoder.md) | Record and Go Live on one encoder | accepted |
| [0095](0095-preview-quality-and-interface-scale.md) | Preview quality, and why the interface scale follows the system | accepted |
| [0097](0097-encoder-settings-check-and-rav1e-rate-mapping.md) | Check encoder settings by name and map them to rav1e | accepted |
| [0098](0098-flac-and-pcm-in-matroska.md) | FLAC and PCM in Matroska | accepted |
| [0100](0100-timestamp-guard-before-muxing.md) | Timestamp guard before muxing | accepted |
| [0103](0103-layer-blend-modes.md) | Layer blend modes in the compositor | accepted |
| [0105](0105-hdr-p010-tone-mapping-and-range.md) | P010, PQ and HLG, tone mapping to SDR, and full range | accepted |
| [0106](0106-preview-device-loss-recovery-and-throttling.md) | Preview device loss recovery and throttling under load | accepted |
| [0107](0107-capture-regions-and-display-layout.md) | Capture regions and display layout | accepted |
| [0108](0108-video-device-enumeration-negotiation-and-reconnect.md) | Video device enumeration, mode negotiation and reconnect | accepted |
| [0109](0109-meter-ballistics-in-the-engine.md) | Meter ballistics in the engine | accepted |
| [0110](0110-input-gain-trim.md) | Input gain trim | accepted |
| [0111](0111-limiter-entry-ceiling-and-first-noise-floor.md) | Limiter entry ceiling and the suppressor's first noise floor | accepted |
| [0112](0112-graph-validation-and-fading-out-removed-nodes.md) | Graph validation and fading out removed nodes | accepted |
| [0113](0113-monitor-buffers-latency-and-feedback-prevention.md) | Monitor buffers, path latency and feedback prevention | accepted |
| [0118](0118-localization-catalog-and-language-choice.md) | Localization catalog and language choice | accepted |
| [0119](0119-rotation-knob-safe-areas-and-canvas-menus.md) | Rotation knob, safe areas and canvas menus | accepted |
| [0121](0121-replay-buffer-of-encoded-packets.md) | Replay buffer of encoded packets | accepted |
| [0122](0122-screenshots-recording-library-and-remux.md) | Screenshots, the recording library and remuxing to classic MP4 | accepted |
| [0123](0123-recording-container-choice.md) | Recording container choice | accepted |
| [0124](0124-encoder-profiles-and-shared-encoded-packets.md) | Encoder profiles and shared encoded packets | accepted |
| [0126](0126-dismissing-unrecoverable-recordings-and-confirmed-only-repair.md) | Dismissing unrecoverable recordings, and a repair of the confirmed part only | accepted |
| [0127](0127-blend-modes-and-source-filters-in-scenes.md) | Blend modes and source filters in scenes | accepted |
| [0128](0128-transfer-counters-and-device-bridge.md) | Transfer counters per device and a bridge between two devices | accepted |
| [0129](0129-several-scene-collections-and-switching.md) | Several scene collections and switching between them | accepted |
| [0130](0130-canvas-set-shared-captures-and-idle-canvases.md) | Canvas set, shared captures and idle canvases | accepted |
| [0132](0132-live-pacing-counters-protected-content-and-capture-consent.md) | Live pacing counters, protected content and capture consent | accepted |
| [0135](0135-node-editor-model-and-patchbay-view.md) | Node editor model in the domain, patchbay view in GPUI | accepted |
| [0136](0136-separate-output-mixes-and-audio-per-destination.md) | Separate output mixes and audio per destination | accepted |
| [0137](0137-wasapi-endpoint-details-and-application-sessions.md) | WASAPI endpoint details and application audio sessions | accepted |
| [0138](0138-track-layouts-in-recordings.md) | Track layouts in recordings | accepted |
| [0139](0139-text-sources-drawn-with-the-system-fonts.md) | Text sources drawn with the system fonts | accepted |
| [0140](0140-window-keys-across-restarts-and-the-pointer-in-duplication.md) | Window keys across restarts, and the pointer in duplication frames | accepted |
| [0141](0141-stinger-transitions.md) | Stinger transitions | accepted |
| [0144](0144-filter-switches-effect-edits-and-source-inspector.md) | Filter switches, undoable effect edits and the source inspector | accepted |
| [0146](0146-stream-timestamp-guard-and-live-health.md) | Guard the stream's timestamps and report the live stream's health | accepted |
| [0148](0148-replay-screenshot-and-library-in-the-production-tab.md) | Replay, Screenshot and the recordings library in the Production tab | accepted |
| [0149](0149-output-choices-in-the-preferences.md) | Output choices in the preferences | accepted |
| [0151](0151-patchbay-in-the-mixer-dock-and-its-viewport.md) | The patchbay in the mixer dock, its viewport and its activity | accepted |
| [0152](0152-destination-mixes-on-the-program-pipeline.md) | Destination mixes on the program pipeline | accepted |
| [0153](0153-simple-and-advanced-routing-modes.md) | Simple and Advanced modes over one audio routing | accepted |
| [0154](0154-per-source-monitoring.md) | Per-source monitoring | accepted |
| [0155](0155-per-source-sync-offset.md) | Per-source sync offset | accepted |
| [0156](0156-third-party-audio-plugins-out-of-process.md) | Third-party audio plugins out of process, and latency compensation | accepted |
| [0157](0157-high-contrast-palette-following-the-system.md) | High-contrast palette following the system | accepted |
| [0158](0158-localization-coverage-and-text-made-off-the-draw-path.md) | Localization coverage and text made off the draw path | accepted |
| [0159](0159-settings-archive-export-import-and-reset.md) | Settings archive: export, import and reset | accepted |
| [0160](0160-changeable-shortcuts-of-the-production-tab.md) | Changeable shortcuts of the Production tab | accepted |
| [0161](0161-interface-scale-and-motion-in-the-display-settings.md) | Interface scale and motion in the display settings | accepted |
| [0162](0162-transport-bar-resource-and-output-indicators.md) | Transport bar resource and output indicators | accepted |
| [0163](0163-what-the-program-preview-draws.md) | What the program preview draws: effects, text and the Program's stinger | accepted |
| [0164](0164-video-device-source-settings-and-polled-hotplug.md) | Video device source settings and polled hotplug | accepted |
| [0165](0165-slideshow-sources.md) | Slideshow sources | accepted |
| [0166](0166-canvas-preview-switches-and-fullscreen-projectors.md) | Canvas preview switches and fullscreen projectors | accepted |
| [0167](0167-capability-report-and-graceful-fallbacks.md) | Capability report and graceful fallbacks | accepted |
| [0168](0168-item-shortcuts-and-overlay-cursors.md) | Item shortcuts in the item menu, and the overlay's cursors | accepted |
| [0169](0169-patchbay-context-menus-and-the-dock-following-the-routing-mode.md) | Patchbay context menus, and the dock following the routing mode | accepted |
| [0170](0170-processor-meters.md) | Meters on processor nodes | accepted |
| [0173](0173-audio-file-sources.md) | Audio file sources | accepted |
| [0176](0176-file-splitting-in-the-app.md) | File splitting on the program pipeline, its names and its setting | accepted |
| [0177](0177-matroska-remux-and-remux-at-exit.md) | Remuxing Matroska and WebM recordings, and the remux at exit | accepted |
| [0178](0178-destination-stream-profiles.md) | Stream profiles per destination | accepted |
| [0179](0179-upload-estimate-and-optional-stream-relay.md) | Upload estimate before Go Live, and an optional stream relay | accepted |
| [0180](0180-feeding-the-virtual-camera-from-the-program.md) | Feeding the virtual camera from the program | accepted |
| [0181](0181-enhanced-rtmp-multitrack-audio.md) | Enhanced RTMP multitrack audio for the VOD track | accepted |
| [0182](0182-node-colours-and-track-labels-in-the-mixer-and-matrix.md) | Colours on every node, and track labels edited from the mixer and the matrix | accepted |
| [0183](0183-audio-devices-in-settings.md) | Audio devices in Settings | accepted |
| [0184](0184-sends-to-aux-buses.md) | Sends to Aux buses, before and after the fader | accepted |
| [0186](0186-routing-views-follow-changes-and-share-gestures.md) | Routing views follow each other's changes and share gesture numbers | accepted |
| [0189](0189-oauth-sign-in-with-pkce-and-a-loopback-redirect.md) | OAuth sign-in with PKCE and a loopback redirect | accepted |
| [0190](0190-stream-titles-and-simultaneous-stream-terms.md) | Stream titles per destination, and platform terms on simultaneous streams | accepted |
| [0191](0191-canvas-and-track-selection-of-a-recording.md) | Which canvases and audio tracks a recording records | accepted |
| [0193](0193-video-file-sources.md) | Video file sources | accepted |
| [0194](0194-studio-program-view-shared-captures-and-stingers.md) | The Program view of studio mode, its shared captures and its stingers | accepted |
| [0195](0195-fades-and-wipes-in-the-program-preview.md) | Fades and wipes in the program preview | accepted |
| [0196](0196-display-regions-and-the-display-picker.md) | Display regions and the display picker | accepted |
| [0197](0197-source-statuses-in-the-source-tree-and-inspector.md) | Source statuses in the source tree and the inspector | accepted |
| [0198](0198-cheaper-cpu-source-filters-and-kept-filtered-copies.md) | Cheaper CPU source filters, and filtered copies kept between preview frames | accepted |
| [0199](0199-monitor-playback-output.md) | The monitor playback output | accepted |
| [0200](0200-routing-node-kinds-and-latency-compensation-in-the-engine.md) | Routing node kinds, and latency compensation run by the engine | accepted |
| [0201](0201-wasapi-device-periods-and-process-loopback.md) | WASAPI device periods and process loopback streams | accepted |
| [0204](0204-stem-export-of-recorded-audio-tracks.md) | Stem export of recorded audio tracks | accepted |
| [0206](0206-native-file-dialogs-notifications-and-window-placement.md) | Native file dialogs, notifications, clipboard and window placement | accepted |
| [0207](0207-localization-of-the-production-views-and-coverage-by-default.md) | Localization of the Production views and coverage by default | accepted |
| [0208](0208-settings-search-and-missing-service-lines.md) | Settings search, and a line for a missing service | accepted |
| [0209](0209-accessible-names-and-the-screen-reader-walk.md) | Accessible names, and the screen reader walk | accepted |
| [0212](0212-packet-store-medium-port-cursors-and-retention.md) | The packet store's medium port, cursors, retention and hand-off | accepted |
| [0213](0213-delayed-output-timeline-in-whole-frames.md) | The delayed output timeline in whole frames, and audio at splices | accepted |
| [0214](0214-chat-providers-moderation-sanitizing-and-rate-limits.md) | Chat providers, moderation, sanitizing and rate limits | accepted |
| [0215](0215-plugin-host-interface-over-stdio.md) | The plugin host interface, a versioned protocol on standard input and output | accepted |
| [0216](0216-upgrade-fixtures-soak-tests-and-the-hardware-test-plan.md) | Upgrade fixtures, soak and leak tests, and the hardware test plan | accepted |
| [0219](0219-graceful-shutdown-crash-logs-safe-mode-and-telemetry-consent.md) | Graceful shutdown, redacted crash logs, safe mode and the telemetry consent | accepted |
| [0220](0220-opt-in-adaptive-resource-policy.md) | An opt-in adaptive resource policy that never lowers a recording without leave | accepted |
| [0221](0221-benchmark-harness-and-objective-quality.md) | The benchmark harness, and PSNR and SSIM over decoded frames | accepted |
| [0223](0223-delay-ring-file-blocks-ram-window-and-activation.md) | The delay ring file: blocks, the RAM window and activation | accepted |
| [0224](0224-leak-guard-fallback-order-and-emergency-slate.md) | The leak guard, the fallback order and the emergency slate | accepted |
| [0225](0225-instant-delay-settings-page-and-user-presets.md) | The Instant Delay settings page, its saved settings and the user presets | accepted |
| [0226](0226-flac-lpc-and-lossless-tracks-in-recordings.md) | LPC in the FLAC encoder, and FLAC and PCM tracks in recordings | accepted |
| [0227](0227-creation-time-and-picture-exact-playback-checks.md) | The creation time of written files, and picture-exact playback checks | accepted |
| [0228](0228-recording-library-port-and-recycle-bin.md) | The recording library port, its adapter and the recycle bin | accepted |
| [0230](0230-instant-delay-controller-state-mailbox-and-transitions.md) | The Instant Delay controller: its state, its mailbox and how it changes the delay | accepted |
| [0231](0231-lanes-fed-by-a-cursor-of-the-packet-store.md) | Lanes fed by a cursor of the packet store | accepted |
| [0232](0232-chat-panel-and-chat-widget-source.md) | The chat panel, and the chat widget as a scene source | accepted |
| [0233](0233-plugin-packages-trust-and-registry.md) | Plugin packages as signed folders, the trust store and the registry index | accepted |
| [0234](0234-one-destination-stopped-and-started-while-live.md) | One destination stopped and started while live | accepted |
| [0235](0235-delay-per-destination-competitive-protection-and-delayed-audio.md) | A delay per destination, Competitive Protection and audio delayed with the video | accepted |
| [0236](0236-store-hook-quick-control-and-delay-shortcuts.md) | The packet store's hook, the quick control and the delay shortcuts | accepted |
| [0237](0237-media-foundation-h264-and-hevc-encoder-backends.md) | Media Foundation H.264 and HEVC encoder backends | accepted |
| [0238](0238-hdr-static-metadata-and-full-range-nv12.md) | HDR static metadata as data, and full-range NV12 canvases | accepted |
| [0239](0239-alerts-alert-widget-and-widget-editors.md) | Alerts, the alert widget, and the editors of the chat and alert widgets | accepted |
| [0240](0240-render-latency-producers-and-the-stats-panel.md) | Render latency producers, frames lost by stage and the Stats panel | accepted |
| [0241](0241-recycle-bin-refuses-a-delete-for-good.md) | The recycle bin refuses any delete for good | accepted |
| [0242](0242-delay-ring-io-on-windows-and-its-folder.md) | Delay ring I/O on Windows, chosen by benchmark, and the ring's folder | accepted |
| [0243](0243-sources-kept-live-past-instant-delay.md) | Sources kept live past Instant Delay | accepted |
| [0244](0244-smart-flashback-and-smart-skip-selection.md) | Smart Flashback and Smart Skip chosen from the keyframe index | accepted |
| [0245](0245-output-encoder-settings-and-rav1e-constant-bitrate.md) | Output encoder settings per backend, and a constant bitrate on rav1e | accepted |
| [0246](0246-output-stall-limit-and-recording-sharing-check.md) | The output stall limit, how outputs end, and when a recording shares the stream's encoder | accepted |
| [0247](0247-system-notifications-as-windows-toasts.md) | System notifications as Windows toasts | accepted |
| [0248](0248-shortcut-hints-and-background-shortcuts.md) | Shortcut hints that follow the user's keys, and shortcuts that work in the background | accepted |
| [0249](0249-kept-language-and-recovery-page-controls.md) | The kept language choice and the Recovery page's controls | accepted |
| [0253](0253-platform-accounts-on-the-accounts-page.md) | Platform accounts on the Accounts page | accepted |
| [0254](0254-monitor-output-owned-by-the-app-behind-a-feedback-guard.md) | The monitor output owned by the app, behind a feedback guard | accepted |
| [0255](0255-chat-joined-in-the-app-when-the-user-opens-it.md) | Chat joined in the app when the user opens it | accepted |
| [0256](0256-plugins-run-in-the-app-after-a-permission-prompt.md) | Plugins run in the app, after a permission prompt | accepted |
| [0258](0258-instant-delay-wired-into-go-live.md) | Instant Delay wired into Go Live | accepted |
| [0260](0260-fades-and-wipes-on-the-program-canvas.md) | Fades and wipes on the program canvas, for Record and Go Live | accepted |
| [0261](0261-free-space-watch-of-the-outputs-beside-a-recording.md) | A free-space watch for each output written beside a recording | accepted |
| [0262](0262-record-placed-by-the-sharing-check-and-told-while-live.md) | Record placed by the sharing check, and told which while live | accepted |
| [0263](0263-saved-encoder-settings-reach-record-and-go-live.md) | Saved encoder settings reach Record and Go Live | accepted |
| [0264](0264-classic-mp4-and-mov-recordings-finished-in-place.md) | Classic MP4 and MOV recordings, finished in place | accepted |
| [0265](0265-crash-logs-safe-mode-and-graceful-exit-in-the-app.md) | Crash logs, safe mode and the graceful exit in the app | accepted |
| [0266](0266-adaptive-policy-and-idle-release-in-the-app.md) | The adaptive resource policy and idle release in the app | accepted |
| [0267](0267-stats-panel-fed-in-the-app.md) | The Stats panel fed by the app's own producers | accepted |
| [0269](0269-plugin-processes-in-a-job-object.md) | Plugin processes in a job object, with their limits and only their pipes | accepted |
| [0271](0271-camera-and-capture-card-capture-sessions.md) | Camera and capture card capture sessions, shared by every view | accepted |
| [0272](0272-numeric-transform-editor-and-several-items-arranged-together.md) | Numeric transform editor, and several items arranged together | accepted |
| [0273](0273-studio-mode-in-the-app.md) | Studio mode in the app: Preview edits kept off the Program, the state kept between runs, and what follows the Program | accepted |
| [0274](0274-media-playlists-and-audio-file-sources.md) | Media playlists and audio file sources | accepted |
| [0276](0276-a-pipeline-per-running-canvas.md) | A program pipeline per running canvas | accepted |
| [0280](0280-chat-pictures-and-the-chat-widget-platform-filter.md) | Chat pictures, and the chat widget's platform filter | accepted |
| [0281](0281-benchmark-scenario-matrix-and-streaming-harness.md) | The benchmark's scenario matrix, its streaming harness and the OBS baseline protocol | accepted |
| [0282](0282-delay-leak-guard-fallback-and-delay-per-destination-in-go-live.md) | The leak guard, the fallback order and a delay per destination in Go Live | accepted |
| [0284](0284-mirrored-items-drawn-as-mirrored-layers.md) | Mirrored items drawn as mirrored layers | accepted |
| [0285](0285-audio-buffer-sizes-applied-in-the-app.md) | Audio buffer sizes applied in the app | accepted |
| [0290](0290-plugins-installed-from-their-files-in-settings.md) | Plugins installed from their files in Settings | accepted |
| [0291](0291-transition-settings-a-mobile-program-view-and-preview-switches.md) | Transition settings, a Mobile Program view and preview switches | accepted |
| [0292](0292-settings-sentences-follow-the-wiring.md) | Settings says what the wiring does, and offers nothing it ignores | accepted |
| [0293](0293-scale-filter-of-each-scene-item.md) | Scale filter of each scene item | accepted |
| [0294](0294-reasons-of-the-services-in-the-interface-language.md) | The reasons of the services in the language of the interface | accepted |
| [0295](0295-edited-sources-stay-on-air.md) | Sources stay on air while they are edited, and what plays goes on | accepted |
| [0296](0296-one-device-asked-for-in-two-formats.md) | One device asked for in two formats: one open, the running picture lent, and the words for it | accepted |
| [0300](0300-delay-changed-while-the-stream-runs.md) | The delay taken on, changed and let go while the stream runs | accepted |
| [0301](0301-delay-clips-replays-skips-and-content-at-another-speed.md) | Clips, chosen replays, marked skips and content at another speed in Instant Delay | accepted |
| [0302](0302-delay-profile-storage-budgets-and-preset-shortcuts.md) | The delay's profile, storage and budgets, and a shortcut for each preset | accepted |
| [0303](0303-hdr-sources-brought-down-to-the-sdr-program.md) | HDR sources brought down to the SDR program | accepted |
| [0304](0304-the-sound-of-the-scenes-and-sources-of-the-network.md) | The sound of the scenes, and sources of the network | accepted |
| [0305](0305-chat-written-to-its-alerts-and-the-widgets-motion.md) | Chats written to, their alerts, and the chat widget's motion and tall-canvas layout | accepted |
| [0306](0306-pictures-sound-and-streams-for-plugins.md) | Pictures, sound and streams for plugins, on their two pipes | accepted |
| [0310](0310-opus-encoder-and-opus-tracks.md) | An Opus encoder, and Opus tracks in recordings | accepted |
| [0311](0311-component-plugins-in-a-wasmtime-sandbox.md) | Component plugins run in a wasmtime sandbox, under the same supervisor | accepted |
| [0312](0312-srt-and-whip-publishing.md) | SRT and WHIP publishing | accepted |
| [0313](0313-browser-sources-through-the-systems-webview2.md) | Browser sources through the system's WebView2, in a process of their own | accepted |
| [0314](0314-one-instance-per-user-and-defaults-the-owner-chose.md) | One instance per user, and defaults the owner chose | accepted |
| [0315](0315-production-panels-in-windows-of-their-own.md) | Production panels in windows of their own | accepted |
| [0320](0320-browsing-the-plugin-registry-in-the-marketplace.md) | Browsing the plugin registry in the Marketplace | accepted |
| [0321](0321-scenes-on-the-software-encoder-and-encodes-per-destination.md) | Scenes on the software encoder, and an encode per destination that asks for one | accepted |
| [0322](0322-library-index-in-the-data-folder.md) | The recordings library keeps an index in the data folder | accepted |
| [0323](0323-sources-added-in-settings-application-audio-and-keyed-nodes.md) | Sources added in Settings, application audio, and keyed and conditional nodes | accepted |
| [0324](0324-media-foundation-encoders-in-the-app-and-vp8-vp9.md) | The Media Foundation encoders in the app, and VP8 and VP9 | accepted |
| [0325](0325-dependency-audit-test-runner-and-what-a-release-proves.md) | Dependency audit, test runner and what a release proves | accepted |
| [0326](0326-pinned-obs-baseline-and-the-owners-benchmark-runs.md) | A pinned OBS baseline, and the owner's benchmark runs in one command each | accepted |
| [0330](0330-a-graphics-cards-encoder-reads-the-composed-textures.md) | A graphics card's encoder reads the composed textures, and gives way with words | accepted |
| [0331](0331-chat-and-alert-widgets-on-every-canvas.md) | The chat and alert widgets on every canvas of the app | accepted |
| [0332](0332-one-set-of-scene-inputs-for-every-canvas.md) | One set of scene inputs for every canvas | accepted |
| [0333](0333-videos-heard-in-time-with-their-pictures.md) | Videos heard in time with their pictures | accepted |
| [0334](0334-projectors-opened-from-the-canvas-and-scene-menus.md) | Projectors opened from the canvas and scene menus | accepted |
| [0340](0340-the-sound-of-a-program-recording-starts-and-ends-with-its-picture.md) | The sound of a program recording starts and ends with its picture | accepted |
| [0341](0341-what-platforms-say-of-simultaneous-streams-and-titles-on-x.md) | What the platforms say of simultaneous streams, as information, and titles on X | accepted |
| [0342](0342-the-sound-of-a-plugin-as-an-input-of-the-routing.md) | The sound of a plugin as an input of the routing | Proposed |
| [0343](0343-recordings-in-vp9.md) | Recordings in VP9 | Proposed |
| [0344](0344-the-folder-of-repaired-copies-the-reserve-and-how-long-files-are-kept.md) | The folder of repaired copies, the size of the reserve and how long files are kept | Proposed |
| [0345](0345-changeable-keys-of-the-rail-and-preview-and-a-chosen-card-and-threads.md) | Changeable keys of the rail and the preview, and a chosen graphics card and threads | Proposed |
| [0346](0346-plugins-in-one-file-and-the-registrys-news.md) | Plugins in one file, and the registry's news | Proposed |
| [0347](0347-the-ci-workflow-runs-lints-and-groups-of-tests-side-by-side.md) | The ci workflow runs lints and groups of tests side by side | Proposed |
| [0348](0348-a-streams-titles-are-sent-once-it-runs.md) | A stream's titles are sent once it runs, and the notice names the channel | Proposed |
| [0349](0349-the-software-encoders-at-their-limits.md) | The software encoders at their limits | Proposed |
| [0350](0350-what-an-encoder-refused-is-kept-and-four-corrections.md) | What an encoder refused is remembered, not the encoder, and four corrections of earlier decisions | Proposed |
| [0351](0351-one-copy-of-a-settings-file-per-older-version.md) | One copy of a settings file is kept per older format version | Proposed |
| [0352](0352-links-that-read-a-strip-before-its-effects-and-links-duplicated-alone.md) | Links that read a strip before its effects, and links duplicated alone | Proposed |
| [0354](0354-the-library-tab-and-its-player.md) | The Library tab, what it lists, and its player | Proposed |
| [0355](0355-previews-share-one-graphics-device.md) | The previews share one graphics device, and captures stay on it | Proposed |
| [0356](0356-the-panel-says-which-memory-and-which-engine.md) | The performance panel says which memory and which engine | Proposed |
| [0357](0357-memory-given-back-and-video-decoded-on-the-card.md) | Memory is given back, and the player decodes on the card | Proposed |
| [0358](0358-less-processor-time-at-rest-and-while-recording.md) | Less processor time, at rest and while recording | Proposed |
| [0359](0359-every-picture-of-the-screen-has-its-slot.md) | Every picture of the screen has its slot in the recording | Proposed |
| [0360](0360-av1-on-nvidia-cards.md) | AV1 on the NVIDIA cards that encode it | Proposed |
| [0361](0361-several-monitoring-devices-and-devices-in-the-mixer.md) | Several monitoring devices, and the audio devices in the mixer | Proposed |
| [0362](0362-the-mit-license.md) | The MIT license | Accepted |
| [0363](0363-ask-to-update-at-startup.md) | Ask to update at startup | Accepted |
| [0364](0364-clips-without-a-recording.md) | Clips without a recording or a stream | Proposed |
| [0365](0365-portable-copies-update-themselves.md) | Portable copies update themselves | Proposed |
| [0366](0366-settings-one-row-and-fewer-words.md) | Settings: one row, fewer words | Proposed |
| [0367](0367-crash-and-error-reports-the-user-allows.md) | Crash and error reports the user allows | Accepted |
| [0368](0368-performance-statistics-the-user-allows.md) | Performance statistics the user allows | Proposed |
| [0369](0369-telemetry-version-2.md) | Statistics, second version | Proposed |
| [0370](0370-adding-a-channel-by-signing-in.md) | Adding a channel by signing in | Proposed |
| [0371](0371-an-installer-of-our-own.md) | An installer of our own | Proposed |
| [0372](0372-previews-as-fast-as-their-canvas.md) | Previews as fast as their canvas and their display | Proposed |
| [0373](0373-first-steps-in-the-app.md) | First steps in the app | Proposed |
| [0374](0374-rounded-window-corners.md) | Rounded window corners | Proposed |
| [0375](0375-telemetry-on-by-default.md) | Telemetry always on before stable, on by default after | Superseded by 0377 |
| [0376](0376-updates-look-like-the-installer.md) | Updates look like the installer | Proposed |
| [0377](0377-telemetry-only-after-a-yes.md) | Telemetry only after a yes | Proposed |
| [0378](0378-updates-from-the-releases-page.md) | Updates from the releases page when GitHub's API asks to wait | Proposed |
| [0379](0379-registrations-come-from-the-server.md) | The app's registrations come from its server | Proposed |
| [0380](0380-an-alpha-needs-its-reports.md) | An alpha or a beta opens only while it may send its reports | Proposed |
| [0381](0381-usage-totals-as-they-happen.md) | Usage totals are sent as things happen | Proposed |
| [0382](0382-one-program-pipeline-on-every-system.md) | One program pipeline on every system | Proposed |
| [0383](0383-linux-capture.md) | Linux capture: X11, the portal with PipeWire, and V4L2 | Proposed |
| [0384](0384-linux-audio-over-the-pulseaudio-protocol.md) | Linux audio over the PulseAudio protocol, spoken directly | Proposed |
| [0385](0385-macos-screen-and-camera-capture.md) | macOS captures with ScreenCaptureKit and AVFoundation | Proposed |
| [0386](0386-apples-encoders-through-videotoolbox-and-audiotoolbox.md) | Apple's encoders through VideoToolbox and AudioToolbox | Proposed |
| [0387](0387-core-audio-devices-and-process-taps.md) | Core Audio devices and process taps | Proposed |
| [0388](0388-vaapi-encoders-on-linux.md) | The graphics card encodes on Linux through VA-API | Proposed |
| [0389](0389-games-favourites-and-space-of-clips.md) | Games, favourites and the space of clips | Proposed |
| [0390](0390-cut-without-encoding-again.md) | Cut a video without encoding it again | Proposed |
| [0391](0391-open-record-without-its-window.md) | Open Record without its window | Proposed |
| [0392](0392-clips-of-the-mobile-canvas.md) | Clips of the Mobile canvas | Proposed |
| [0393](0393-compose-on-vulkan-and-metal.md) | Scenes are composed on the graphics card on Linux and macOS | Proposed |
| [0394](0394-files-and-streams-played-off-windows.md) | Files and network videos played off Windows | Proposed |
| [0396](0396-assembly-of-the-software-av1-encoder.md) | Assembly of the software AV1 encoder | Proposed |
| [0397](0397-system-adapters-on-linux-and-macos.md) | Notifications, shortcuts, staying awake and one instance on Linux and macOS | Proposed |
| [0398](0398-system-features-on-linux-and-macos.md) | System features on Linux and macOS | Proposed |
| [0399](0399-browser-sources-on-linux-and-macos.md) | Browser sources on Linux and macOS | Proposed |
| [0401](0401-nvenc-on-linux.md) | NVENC on Linux, from frames in CPU memory | Proposed |
| [0403](0403-late-frames-take-the-next-slot.md) | A frame that comes late takes the next free slot | Proposed |
| [0404](0404-clips-on-the-disk.md) | Long clips wait on the disk | Proposed |
| [0405](0405-cut-to-the-exact-frame.md) | Cut a video to the exact frame | Proposed |
| [0406](0406-vertical-version-of-a-video.md) | A vertical version of a video | Proposed |
| [0407](0407-nvdec-on-linux.md) | H.264 and HEVC files decoded by NVIDIA cards on Linux | Proposed |
| [0408](0408-screenshots-at-the-size-of-the-canvas.md) | Screenshots at the size of the canvas | Proposed |
| [0409](0409-locked-sessions-and-displays-off-on-linux-and-macos.md) | Locked sessions and displays off on Linux and macOS | Proposed |
| [0410](0410-screen-capture-comes-back-with-the-display-on-macos.md) | Screen capture comes back with the display on macOS | Proposed |
| [0411](0411-no-stream-without-a-scene-and-an-empty-scene-is-black.md) | No stream without a scene, and an empty scene is black | Proposed |
| [0412](0412-the-virtual-camera-shows-the-open-record-picture.md) | The virtual camera shows the Open Record picture | Proposed |
| [0413](0413-end-live-asks-and-lets-a-delayed-stream-finish.md) | End Live asks first and lets a delayed stream finish | Proposed |
| [0414](0414-performance-mode-for-the-delay-file.md) | Performance mode, a choice of how the delay's file uses the system cache | Proposed |
| [0415](0415-the-virtual-camera-stays-listed-while-open-record-is-closed.md) | The virtual camera stays listed while Open Record is closed | Proposed |
| [0416](0416-studio-mode-controls-in-the-preview.md) | Studio mode controls stand in the preview, not above it | Proposed |
| [0417](0417-only-errors-are-reported.md) | Only errors are reported, never warnings | Proposed |
| [0418](0418-a-composed-picture-has-the-time-of-its-slot.md) | A composed picture has the time of its slot | Proposed |
| [0419](0419-the-mobile-canvas-has-its-own-items.md) | The Mobile canvas has its own items | Proposed |
| [0420](0420-an-instant-delay-panel-for-all-channels-or-one.md) | An Instant Delay panel, for all channels or one at a time | Proposed |
| [0421](0421-one-folder-for-each-kind-of-file.md) | One folder for each kind of file | Proposed |
| [0422](0422-one-folder-for-plugins.md) | Everything of plugins in one folder | Proposed |
| [0423](0423-the-journal-of-a-whole-recording-is-removed.md) | The journal of a whole recording is removed | Proposed |
| [0424](0424-aac-on-linux-from-the-installed-ffmpeg.md) | AAC on Linux from the installed FFmpeg | Proposed |
| [0425](0425-scenes-of-obs-and-streamlabs.md) | Scenes of OBS Studio and Streamlabs | Proposed |
| [0426](0426-the-virtual-camera-is-listed-before-it-is-turned-on.md) | The virtual camera is listed before it is turned on | Proposed |
| [0427](0427-listening-in-one-press-and-a-patchbay-that-shows-the-way.md) | Listening in one press, devices on the strips, and a patchbay that shows the way of a sound | Proposed |
| [0428](0428-settings-and-clips-from-other-programs.md) | Settings and clips from other programs | Proposed |
| [0429](0429-a-still-scene-is-composed-once.md) | The picture of a still scene is sent again, not composed again | Proposed |
| [0430](0430-memory-of-stored-packets-follows-its-use.md) | The memory of stored packets follows its use | Proposed |
| [0431](0431-silent-hidden-and-idle-work-rests.md) | Silent, hidden and idle work rests | Proposed |
| [0432](0432-scene-videos-decoded-on-the-card.md) | The videos of a scene are decoded on the graphics card | Proposed |
| [0433](0433-a-fragmented-recording-says-its-length.md) | A fragmented recording says its length | Proposed |
| [0434](0434-windows-files-signed-through-signpath.md) | Windows files are signed through SignPath | Proposed |
| [0435](0435-av1-where-it-costs-the-least.md) | Recordings are in AV1 where the card encodes it | Proposed |
| [0436](0436-why-the-card-did-not-encode.md) | A report says why the graphics card did not encode | Proposed |
| [0437](0437-the-sound-against-the-picture.md) | How far the sound is from the picture is measured | Proposed |
| [0438](0438-a-preview-picture-redraws-the-preview-only.md) | A preview picture redraws the preview only | Proposed |
| [0439](0439-a-display-is-drawn-from-the-frame-windows-gives.md) | A display is drawn from the frame Windows gives | Proposed |
| [0440](0440-the-encoders-device-lives-while-an-output-runs.md) | The encoder's device lives while an output runs | Proposed |
| [0441](0441-the-driver-gives-back-what-it-keeps-of-gone-textures.md) | The driver gives back what it keeps of textures that are gone | Proposed |
| [0443](0443-a-preview-of-a-still-scene-sleeps.md) | A preview of a still scene sleeps | Proposed |
| [0444](0444-the-chat-panel-in-one-column.md) | The chat panel in one narrow column | Proposed |
| [0445](0445-the-performance-panel-to-the-thousandth.md) | The Performance panel, to the thousandth | Proposed |
| [0446](0446-a-blurred-background-behind-a-source.md) | A blurred background behind a source | Proposed |
| [0447](0447-plugins-listed-from-github-releases.md) | Plugins listed on the site, their files on GitHub | Proposed |
| [0448](0448-unvouched-plugins-and-the-or-command.md) | The site signs the list, other plugins come with a warning, and the `or` command | Proposed |
| [0449](0449-audio-effects-made-by-plugins.md) | Audio effects made by plugins, in the chains of the mixer | Proposed |
| [0450](0450-settings-of-a-plugin-source-and-viewers.md) | Settings for each source of a plugin, and the viewers of the streams | Proposed |
| [0451](0451-video-filters-made-by-plugins.md) | Video filters made by plugins, on the sources of a scene | Proposed |
| [0452](0452-plugins-as-destinations-of-go-live.md) | Plugins as destinations of Go Live | Proposed |
| [0453](0453-the-marketplaces-shop-window.md) | The Marketplace's shop window | Proposed |
| [0454](0454-script-plugins-in-javascript-and-lua.md) | Script plugins, in JavaScript and Lua | Proposed |
| [0455](0455-effects-of-plugins-on-the-graphics-card.md) | Effects of plugins on the graphics card | Proposed |
| [0456](0456-a-small-crate-for-plugins.md) | A small crate for plugins | Proposed |
| [0457](0457-report-of-an-import-from-obs.md) | The report of an import from OBS Studio | Proposed |
| [0458](0458-instances-of-a-source.md) | Instances of a source: placed again, an opacity, and which item stands for which | Proposed |
| [0459](0459-plugins-that-listen-to-a-sound.md) | Plugins that listen to a sound: levels, bands and a wave precise enough to be a rough copy, said in the consent | Proposed |
| [0460](0460-what-the-computer-plays-for-plugins.md) | What the computer plays, told to the plugins that may know it | Proposed |
| [0461](0461-inputs-shown-by-plugins.md) | Inputs shown by plugins: who is told, when, and how the user stops it | Proposed |
| [0462](0462-actions-and-scenes-for-plugins.md) | Actions of plugins the user gives shortcuts to, and the scenes told to plugins | Proposed |
| [0463](0463-the-motion-transition-and-the-animation-of-an-item.md) | The Motion transition: sources go from one scene to the next, two scenes may have their own; the animation of an item | Proposed |
| [0464](0464-layers-over-all-scenes.md) | Layers over all scenes: scenes that stay in front, by canvas and by output | Proposed |
| [0465](0465-recordings-of-sources.md) | Recordings of sources: several at once, each of its own target and settings | Proposed |
| [0466](0466-advanced-automation.md) | Advanced Automation: rules that say IF, THEN and ELSE | Proposed |
| [0467](0467-effects-of-plugins-on-the-items-of-a-scene.md) | Effects of plugins on the items of a scene: values for each item, ready before they are drawn, set in the inspector | Proposed |
| [0468](0468-controls-of-plugin-settings.md) | The controls of what plugins let the user set: numbers, colors, texts, files and sounds | Proposed |
| [0469](0469-choosing-where-open-record-is-installed.md) | Choosing where Open Record is installed | Proposed |
| [0470](0470-every-end-of-a-run-leaves-a-trace.md) | Every end of a run leaves a trace: native crashes, runs that end without closing, hangs and safe starts are reported under the consent of ADR-0367 | Proposed |
| [0471](0471-one-track-by-default-and-where-the-sound-ends.md) | One track by default, and the recording and the channels as boxes of the patchbay | Proposed |
| [0472](0472-a-copy-for-the-microsoft-store.md) | A copy for the Microsoft Store: the same program in a package Microsoft signs, without the virtual camera | Proposed |
| [0473](0473-a-scene-of-one-layer-has-no-canvas.md) | A scene of one layer has no canvas | Proposed |
| [0474](0474-the-preview-is-shown-from-the-graphics-card.md) | The preview is shown from the graphics card: a swap chain under the window's content, nothing read back | Proposed |
| [0475](0475-one-device-and-one-capture-for-what-is-shown-and-recorded.md) | One device and one capture for what is shown and recorded | Proposed |
| [0478](0478-a-start-and-the-heap-say-what-they-take.md) | A start says its times, and a build to measure with says what holds the heap | Proposed |
| [0479](0479-a-stop-waits-for-nothing-it-can-be-told.md) | A stop waits for nothing it can be told | Proposed |
| [0484](0484-a-tap-keeps-its-two-seconds-in-a-ring-it-rarely-writes.md) | A tap keeps its two seconds in a ring it rarely writes | Proposed |
| [0485](0485-the-mix-of-a-stream-opens-with-the-stream.md) | The mix of a stream opens with the stream | Proposed |
| [0486](0486-nothing-wakes-for-a-picture-that-says-nothing-new.md) | Nothing wakes for a picture that says nothing new | Proposed |
| [0487](0487-the-graphics-driver-loads-beside-the-start.md) | The graphics driver loads beside the start | Proposed |
| [0489](0489-closing-on-air-asks-first.md) | Closing on air asks first, on every system | Proposed |
| [0490](0490-a-text-chooses-its-plural.md) | A text chooses its own plural, and a language its numbers | Proposed |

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
