# Release review: open tasks, issues, licensing and release gates

The review `TASK.md` section 16 asks for: every unchecked box of V1, the
open issues, the state of the licences, what each release needs before it
goes out, and nothing dropped in silence.

- **Read at** `f02cd3ca` on `main`, 2026-12-22, with `TASK.md` as it stood
  there. Seven lanes were closing boxes of sections 2 to 17 at that hour:
  a row below that waits for code may already be done in `main` while its
  box still waits to be ticked. The code wins over this page.
- **It replaces** the review pinned to `786ab73a` of the same day (239
  boxes); that one stays in Git.
- **Decided by the owner since then** (2026-12-22): V1 is Windows first,
  with Linux and macOS under "After V1"; every decision record written
  until that day is accepted; Opus, wasmtime, SRT, WHIP, WebView2, ring and
  resvg may be dependencies; panels may open in their own window; one
  instance; Competitive Protection covers every public platform.

## Summary

| V1 boxes open in `TASK.md` | |
|---|---:|
| Parents, closed when their sub-items are | 51 |
| Waiting for code | 73 |
| Waiting for the owner's machine, devices or eyes | 49 |
| Waiting for an owner decision, an account or counsel | 14 |
| Waiting for a published release | 4 |
| Met at this commit, to be ticked (2.6c.2, 15.1, 15.3, 15.8, 15.9, 16.4, 17.11c) | 7 |
| **Total** | **198** |

- **No code box is dropped.** Each is listed below with what is left.
  What moved out of V1 is under "After V1" in `TASK.md`, by the owner's
  decision, and stays required for Linux and macOS.
- **Most of what the owner must do is one sitting** at the reference
  machine: [`../owner-checks.md`](../owner-checks.md), then the benchmark
  script of [`../benchmarks.md`](../benchmarks.md#the-owners-runs-adr-0326).
- **Two things stop any release today**, before every gate: no CI run on
  `main` has passed since `dc825184`, and the licence is a draft not in
  force.

## Open issues and pull requests

`gh issue list --state all` and `gh pr list --state all` return nothing:
the repository has never had an issue or a pull request. Known problems
are in documents only, and are part of the release criteria:

- [`../security/threat-model.md`](../security/threat-model.md), section
  7: the gaps, most serious first;
- [`../security/fuzzing.md`](../security/fuzzing.md), "Not covered yet";
- the "Not verified" lines of [`../progress.md`](../progress.md) and of each
  accepted decision record;
- [`../testing/support-matrix.md`](../testing/support-matrix.md): the
  systems and backends nobody has run, and the release each one blocks.

## CI

- Of the last 200 `ci` runs on `main` (`gh run list`, at the time of
  reading), 184 were cancelled by the next push, 15 failed and none
  passed. The last green one is still `dc825184` (2026-12-21).
- `release.yml` starts from a green `ci` run of `main`, so nothing can be
  released until one finishes. Either the pushes pause for one run, or
  `ci.yml` stops cancelling runs of `main` (`cancel-in-progress` only for
  pull requests): the owner's choice, one line.

## Licensing

- **`LICENSE` is 0.2-DRAFT and says it is not in force.** Open: the
  holder's legal name, CLA or DCO, governing law, counsel on 3.6, a
  conversion with time, trademark policy (1.5a, 1.6). The review of who
  owns what and of the agreements is
  [`../licensing/ownership-and-contributions.md`](../licensing/ownership-and-contributions.md).
- **Dependencies:** `cargo deny --offline check licenses bans sources
  advisories` passes at `b681a290`, with libopus in; no linked crate is
  under the GPL, LGPL or AGPL. CI refuses a licence that is not on the
  reviewed list. It passes again at `983fbf2f`, with the crates of SRT
  and WHIP, wasmtime and resvg in; WebView2's loader is not in
  `Cargo.lock` yet: read this again when it is.
- **In each package:** `THIRD-PARTY-NOTICES.html` with every licence text
  and the AV1 patent licence, `NOTICE`, `LICENSE`, and beside them a bill
  of materials, checksums and an attestation of where they were built.
- **For counsel or the owner:** the patent posture of H.264, HEVC and AAC
  (2.4c), each platform's brand rules for its mark, and the AppImage
  runtime's LGPL part, for the Linux file only.

## Release gates

`TASK.md` says to publish alpha, beta and stable only when their gates
pass and does not define them. **These are proposed; the owner accepts or
changes them** (they are listed in `../owner-checks.md`). A gate passes
when every line of it is true for the commit that sets the version, with
the evidence written in `../progress.md`.

**Every release.** `ci` and `cargo-deny` green on that commit; the
changelog section written; `docs/testing/support-matrix.md` read again and
its untested rows in the release notes; no row there still blocks this
release; `cargo run -p xtask -- check-secrets` clean.

### Alpha: someone else can try it on Windows

1. The licence text for testers is in force, with its holder named.
2. On the owner's machine, from the installer: install, start, record a
   display and a window with NVENC and play both files, record with a
   microphone, pause and resume, one Go Live to a test channel with a
   saved key, close while recording, uninstall
   (`../owner-checks.md`, "do these first" and "Install").
3. The README has its screenshots and says what is not there.
4. The version is `0.1.0-alpha.1`; the notes say unsigned, and pre-alpha
   where it is.

### Beta: V1 is complete, and measured

1. Every box waiting for code below is ticked, or moved out of V1 by the
   owner in `TASK.md`.
2. The owner's checks of `../owner-checks.md` are done, with a camera, a
   capture card and a second display.
3. `owner-run.ps1 harness` keeps every budget, the baseline is
   committed, and S-02, S-03, S-04 and S-07 have their three runs in both
   applications.
4. One recording on an AMD and one on an Intel GPU, and one session on
   Windows 10; or the release notes say NVIDIA and Windows 11 only.
5. An update from the alpha to the beta, and back.
6. The 8 h session with a delay (17.11b) ends with its memory flat.

### Stable: 1.0.0

1. The beta was used for two weeks without a recording lost, and every
   problem reported is closed or in the notes.
2. The final licence is approved by the owner and counsel; CLA or DCO in
   place if others contribute.
3. The Windows files are signed (`sign.ps1` waits for a certificate), or
   the owner records that 1.0.0 goes out unsigned.
4. `main` is protected (`tools/github/protect-main.sh --apply`).
5. The 24 h session, and S-08, end with their memory flat.
6. File formats and the plugin protocol are frozen under the rules of
   `CONTRIBUTING.md`.

Linux and macOS are not part of these gates: their files ship marked
untested, or not at all, until "After V1" is done.

## Every open box of V1

Parents are left out: they close with their sub-items. 2.6c.2 is one whose
sub-items are all ticked: its own box is to be read and ticked. "What is left" is
`TASK.md`'s own note of 2026-12-22 (`a88ed3de`), or, where that had moved,
what was found in the code. "Landed since" names the commits that answer
part of the note; whether the box is met is for its own section to say.

### 1. Repository and governance

| Box | What is left | Waits for |
|---|---|---|
| 1.5a Owner and legal approval of the final license | governing law (`LICENSE` 8.1), counsel on 3.6, CLA or DCO, conversion to open source with time, trademark policy | an owner decision, an account or counsel |
| Identify actual copyright holder | the holder's legal name; the rest is reviewed in `docs/licensing/ownership-and-contributions.md` | an owner decision, an account or counsel |
| 1.7b Branch protection on `main` with the `ci` and `cargo-deny` checks required | `bash tools/github/protect-main.sh --apply`, once nobody pushes straight to `main` | an owner decision, an account or counsel |
| Establish SemVer, release tags, signed releases where possible, SBOM and third-party … | the workflow makes tags, checksums, bill of materials, notices and attestations; no release has used it | a published release |

### 2. Research and architecture

| Box | What is left | Waits for |
|---|---|---|
| 2.1d.2b.3c Wiring on NVENC, the Record note for a scene that shows nothing, and a hardware run on … | the hardware tests `records_the_active_scene_on_the_program` and `an_empty_scene_records_black_and_says_so` (written, ignored by default) on an idle GPU, and the owner's run in the app | the owner's machine, devices or eyes |
| 2.1e.2b Media Foundation, AMF, Quick Sync, VA-API and VideoToolbox backends | the app offers these encoders; a run on AMD and Intel hardware; landed since this note: `b6a095a6`, `6b548722` | code |
| 2.4c Owner decisions listed in both documents | the choices listed at the end of both licensing documents | an owner decision, an account or counsel |
| 2.6d Adapters for the storage, platform and plugin ports of ADR-0063 to ADR-0065, and their … | OS adapters for keep-awake (`StayAwake` has only its stand-in) and system permissions, the `library.json` index, and macOS and Linux recycle bins (refused by name); landed since this note: `62a58e05`, `b6364855` | code |

### 3. Native platform foundation

| Box | What is left | Waits for |
|---|---|---|
| Implement capability detection and graceful fallback for unsupported GPU, OS version, … | the pipeline following the plan, the hardware Direct3D 11 and NVENC probes run once, and Linux and macOS probes | code |
| Implement native file dialogs, clipboard, notifications, shortcuts, DPI scaling, … | the restored window in the app, multi-monitor and DPI changes seen live, Linux and macOS | the owner's machine, devices or eyes |
| Implement versioned settings, atomic writes, migrations, backup and reset | the live OS credential store (9.3a), `studio.json` in the archive, and the owner's check of export, import and reset on screen; landed since this note: `0916377f` | the owner's machine, devices or eyes |
| Implement localization infrastructure (English/French initially), keyboard navigation, … | the files still in `NOT_COVERED` (parts of Production: channels, controls, drawers, hotkeys and others), a native speaker's review, reduce transparency, contrast and motion on Linux and macOS, and a check with a real screen reader; landed since this note: `621c79a1` | code |

### 4. Capture and GPU pipeline

| Box | What is left | Waits for |
|---|---|---|
| 4.1c Game capture adapter with explicit permissions and compatibility testing | games tried by the owner; an anti-cheat or an exclusive full screen may refuse a capture; landed since this note: `bc89bfa4` | the owner's machine, devices or eyes |
| 4.1f Window keys that survive a restart, the app switched to `display_capture_port` so it … | a live check of the pointer and of a restart, and the duplication branch run on a system without WGC | the owner's machine, devices or eyes |
| Implement camera/capture card enumeration, format negotiation, hotplug and reconnect … | the owner's webcam and capture card, a hotplug notification source, an NV12 texture path, V4L2 and AVFoundation; landed since this note: `1b4334c9` | the owner's machine, devices or eyes |
| 4.5b Windows | a monitor unplugged and a window resized during a live capture | the owner's machine, devices or eyes |
| 4.5c Region cropping | the ignored live test, a look at the picker on screen, Linux and macOS | the owner's machine, devices or eyes |
| 4.6b Zero-copy GPU texture interop (D3D11 shared textures, DMA-BUF, IOSurface/Metal) | the bridge on real GPUs (two devices on the RTX 3090 Ti, the AMD iGPU to the NVIDIA GPU), the counts in the app's metrics and log, and Linux and macOS (4.6b.2) | the owner's machine, devices or eyes |
| Implement GPU compositor | no filterer on the virtual camera's canvas, skewed, mirrored and nested-clipped items not drawn, a run on the hardware GPU, and other filtering (blur, sharpen, LUT); landed since this note: `b44f3043` | code |
| 4.8b HDR (P010, PQ/HLG), tone mapping, full range and GPU conversion | SEI, mdcv and clli writers, the nominal range in the Media Foundation encoder, metadata read from HDR captures, nothing in the app calls it, a run on the hardware GPU and a look on an HDR display; landed since this note: `0a6f86af`, `60f14322` | code |
| Implement frame pacing, dropped-frame accounting, GPU device loss recovery and preview … | a real GPU reset on hardware, and the program pipeline's lost frames feeding the preview's pressure signal | code |
| Verify protected content is handled according to platform restrictions | a real protected window, DRM video and permission prompt captured by the owner | the owner's machine, devices or eyes |

### 5. Scenes, sources and multi-canvas

| Box | What is left | Waits for |
|---|---|---|
| Implement scene collections, nested scenes, groups, ordering, visibility, lock, … | the owner's acceptance of ADR-0129 and a look on screen | the owner's machine, devices or eyes |
| Implement sources | the sound of video files and playlists, audio files other than WAV, game capture, browser, network and plugin sources; nothing heard on a real device or seen on screen; landed since this note: `7f25a64a`, `b757f0d5`, `83a4a977` | code |
| 5.2a Source kinds as data for display, window, video device, image, color and text (ADR-0026) | a real device opened (the owner's) | the owner's machine, devices or eyes |
| Browser source must be isolated optional media component, not a web UI shell | the isolated component (WebView2 is allowed since 2026-12-22) | code |
| Implement source inspector, filters, snapping, guides, safe areas, transform handles, … | a look on screen | the owner's machine, devices or eyes |
| Implement independent PC-only, mobile-only, dual-canvas and custom canvas modes | the canvases beside the program without NVENC, a run on hardware, the owner's look at the defaults; landed since this note: `6b548722` | code |
| Share capture resources across canvases | a real GPU capture shared between two compositions, a real camera | the owner's machine, devices or eyes |
| 5.7a Studio mode (owner request, 2026-12-21), as in OBS | a Mobile Program view in the app, the canvases beside the program following their own Program, a stinger folder control, and the owner's look; landed since this note: `99d7637b` | code |
| 5.7b Transitions for studio mode and scene switches on both canvases | the virtual camera's canvas, the Mobile Program and the rav1e path still cut; a stinger setting; the idle-GPU timing; a look in a recording; landed since this note: `3fb63226`, `c052a430` | code |
| Test simultaneous canvases and single-canvas mode without unnecessary rendering or … | the same on the running pipeline and on hardware | the owner's machine, devices or eyes |

### 6. Professional audio engine

| Box | What is left | Waits for |
|---|---|---|
| 6.1i Separate monitoring, recording, live streaming and VOD routing | a check against Twitch, the program pipeline encoding the stream's tracks, and a default-device change that makes Desktop Audio a loopback of the monitor's device, heard until the watcher guards again; landed since this note: `a19dcf22` | code |
| 6.1j An independent mix per streaming destination | a screen that picks a destination's mix (only the routing file sets one), and a run against a real server; landed since this note: `a19dcf22` | code |
| 6.1k Multitrack audio in one MP4, fragmented MP4, MKV, MOV or WebM file, within codec … | Opus in WebM and MKV from the app (allowed since 2026-12-22); landed since this note: `f3fa35a3`, `3450d461` | code |
| 6.1q Track isolation, solo monitoring and real-time stereo meters | the owner's choice between after-fader listen and solo-in-place and a look at the meters on screen; whether this closes the item is the lead's call | an owner decision, an account or counsel |
| 6.1t Compatibility checked with DaVinci Resolve, Adobe Premiere Pro, VLC and other supported … | the owner's checks in Resolve, Premiere, VLC and the others | the owner's machine, devices or eyes |
| 6.1v Benchmarks of CPU, memory, encoding overhead and latency with 1, 2, 6, 8 and 16 tracks | real devices with MMCSS, an idle machine, and Opus | the owner's machine, devices or eyes |
| 6.1x Real-time routing graph engine | those kinds in the routing document and the editor, network inputs and device outputs, the app driving conditional nodes, and a listening check on real devices; landed since this note: `0c275a23` | code |
| 6.1z Simple and Advanced modes over the same routing model (same document, section 6 | the rest of the specification, and a look on screen | code |
| 6.2b Microphone capture | a recording with a microphone | the owner's machine, devices or eyes |
| 6.2c Per-application audio | the list and the capture in the app, a run on real sessions, and PipeWire/PulseAudio and CoreAudio; landed since this note: `8714e4f8` | code |
| Implement sample-rate conversion, mono/stereo/multichannel layouts, channel mapping, … | a control in the UI, the owner's choice on negative offsets, and a check on real devices; landed since this note: `023bf550` | code |
| Implement mixer strips with gain, fader, mute, solo, pan, stereo meters, peak hold, … | the owner's check on real devices | the owner's machine, devices or eyes |
| Implement input/output buses, master bus, per-source monitoring, sends, routing matrix … | a run on real devices | the owner's machine, devices or eyes |
| Implement separate mixes per destination, VOD track where supported, track labels and … | choosing a destination's mix on screen, and a run against a real server and Twitch; landed since this note: `a19dcf22` | code |
| Implement EQ, compressor, limiter, gate, noise suppression, expander, delay and reverb | effects on a real device stream and the editor looked at on screen | the owner's machine, devices or eyes |
| 6.10b Buffer size configuration, monitoring latency and feedback prevention | `wasapi_details_live` and the live tests on real endpoints, the chosen buffer size stored (an `AudioDeviceSettings` adapter in the app) and passed to the streams, and hotplug on real hardware | the owner's machine, devices or eyes |
| 6.11b Long sessions on real devices | an hour or more on real devices | the owner's machine, devices or eyes |

### 7. Encoding and media output

| Box | What is left | Waits for |
|---|---|---|
| 7.1c.2 VP8/VP9, and H.264/HEVC on other GPUs and platforms | the app does not offer these backends (`windows_encoders` pushes NVENC and rav1e only), no hardware MFT was opened, VP8/VP9, Linux and macOS; landed since this note: `b6a095a6` | code |
| 7.2b AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox | a run on Intel and AMD hardware, the asynchronous MFT path, VA-API and VideoToolbox | the owner's machine, devices or eyes |
| Implement bitrate control, quality presets, CBR/VBR/CQP or equivalent, GOP/keyframes, … | NVENC's own validation on the shared check, an encode on NVENC or a Media Foundation MFT with saved settings, AMF, QSV, VA-API and VideoToolbox, and an external decode of the new rav1e streams | code |
| 7.4b Opus, FLAC and PCM, and AAC off Windows | a control for a track's codec in Settings, a recording with lossless tracks through the running app, the program recorder naming lossless codecs before the start, Opus, and AAC off Windows; landed since this note: `2de78d41`, `3450d461`, `e6cd0083` | code |
| 7.5j Recordings into MP4, MOV, MKV or WebM | no recording finished through the running app, NVENC files in each container, and a pass on the Linux CI runner | the owner's machine, devices or eyes |
| Implement independent recording/stream encoder profiles, shared encoded packets only … | the app's pipeline on the hub with a recording and a stream encoder of their own on the NVIDIA GPU, the counts in the app's own recording report and UI | the owner's machine, devices or eyes |
| Implement output lifecycle, flush, cancellation, reconnect and error propagation … | a stream ending when every destination failed for good, and a review of flush and cancellation; landed since this note: `49055a2e` | code |
| 7.8b Seeking, A/V sync, metadata and playback tests | a green run of the Linux job | code |
| 7.9d Owner verification of the in-app installation (ADR-0033) | the permission prompt and the camera seen in another application | the owner's machine, devices or eyes |
| 7.9g Feed the virtual camera from the program output once the scene compositor is wired | the owner's check in other applications; no filterer on the camera's canvas | the owner's machine, devices or eyes |

### 8. Recording and Smart Recovery

| Box | What is left | Waits for |
|---|---|---|
| 8.1f Configurable naming, file splitting, canvas and track selection | a canvas other than the program's without NVENC, split parts converted by the remux, and NVENC split runs on hardware; landed since this note: `6b548722` | code |
| Implement configurable 15-second encoded packet recovery/replay buffer with explicit … | the owner's answers to ADR-0121's three questions, and a run with real encoders | an owner decision, an account or counsel |
| 8.4b Wiring in the app | a real disk filling up in the app, and the owner's look at the Disk space section | the owner's machine, devices or eyes |
| On low space, stop safely and finalize using reserve | a real disk filling up | the owner's machine, devices or eyes |
| 8.6g "Dismiss" for unrecoverable recordings (needs a new on-disk format) and a repair … | the owner's approval of the marker format and a look at the buttons in the app; the lane reports this item can be ticked | the owner's machine, devices or eyes |
| Implement replay save, screenshot, recording library and optional automatic remux with … | the owner's checks in the app with real recordings, a delete and restore through the Recycle Bin; landed since this note: `b6364855` | the owner's machine, devices or eyes |

### 9. Multistream and accounts

| Box | What is left | Waits for |
|---|---|---|
| 9.2c SRT and WHIP | both transports (allowed since 2026-12-22) | code |
| Implement OAuth/PKCE where supported, manual stream keys, secure credential storage, … | the owner's registrations and a real sign-in, the account's name read from a platform, revocation before a destination's removal, and 9.3a | an owner decision, an account or counsel |
| 9.3a Manual stream keys in the OS credential store (Windows Credential Manager, macOS … | one write and read of the real Windows store: `os_credential_store_live` | the owner's machine, devices or eyes |
| 9.4b Canvas assignment, per-destination codec, bitrate, frame rate and audio profiles | a canvas beside the program on NVENC run on hardware, and without NVENC every output stays on the program; per-destination frame rate and audio profile; a stream with sound from the app to a real server; landed since this note: `72d37a4d` | code |
| Implement local direct fan-out and optional user-configured relay | a Settings page for the upload and the relay, a real relay, and 9.6a and 9.6c; landed since this note: `1c52ad0c` | code |
| 9.6c Record and Go Live on one capture and one encoder in the app | the owner's run in the app's window (Record, Pause, Go Live while recording), the recorded tracks with real devices on this path | the owner's machine, devices or eyes |
| Implement provider metadata/title/category where official APIs permit | an HTTPS sender with a sign-in, the API details and each platform's terms checked against official pages; landed since this note: `978ae3b1` | an owner decision, an account or counsel |
| Test against local RTMP/SRT/WHIP receivers | authorised accounts on the platforms; SRT and WHIP receivers with 9.2c | an owner decision, an account or counsel |

### 10. Global chat and widgets

| Box | What is left | Waits for |
|---|---|---|
| Implement provider chat adapters using authorized APIs | the other providers, writing, alerts from chat events (subscriptions, raids, bits), and a run against Twitch; landed since this note: `e2af23d0`, `b681a290`, `f02cd3ca` | code |
| Implement unified Chat Global with per-message platform badge, timestamps, avatars, … | avatars and emote pictures, author badges in the panel; not seen on screen; landed since this note: `4213fa57`, `97488c44` | code |
| Rename chat to provider-specific title only when exactly that provider is selected | the title and its dock rules | code |
| Implement detachable, dockable, resizable chat dialog, pinning and optional hide | a detachable window (no lane may open new windows) and resizing | code |
| Implement native chat widget editor | animations, per-canvas layouts, the platform filter in the menu, and the app's canvases and preview, which do not draw chat widgets yet; landed since this note: `e3c1bc3c`, `5ccca7f9` | code |
| Implement alert widgets and preview/test events | the scene inputs and the app's canvases do not draw alert widgets, the app gives the alert service no stream keys, and no provider produces alerts; landed since this note: `e3c1bc3c`, `f02cd3ca` | code |

### 11. GPUI design system and workspace

| Box | What is left | Waits for |
|---|---|---|
| 11.2c Persist the appearance settings (storage adapter), follow the system … | reduce transparency on Windows (Linux and macOS are under "After V1"); landed since this note: `db57bf11` | code |
| 11.3b Icons, tooltips, visible focus rings, measured WCAG AA contrast over busy backdrops | text on the bare window at low opacity, the splitter grip, a look on screen and a check with a real screen reader | code |
| 11.5e Detachable windows that stay open | the windows (allowed since 2026-12-22, on the user's click); landed since this note: `61ff8dac` | code |
| Implement bottom transport controls | dropped frames and encoder load in the bar itself, and a look on screen; landed since this note: `7bdb4749` | code |
| Implement Settings categories | 11.7f, the startup scan switch honoured by the app, and a look on screen | code |
| 11.7f Updates page and update notice (ADR-0036) | one update from a published release to the next | a published release |
| Implement Display settings for themes, layout, preview quality, UI scaling and … | a look on screen, and the owner's view on lowering the scale in small windows | the owner's machine, devices or eyes |
| Implement Marketplace browsing, search, categories, installed plugins, permissions, … | the Marketplace tab (still a placeholder), browsing, search, categories, and update and uninstall controls in the app | code |
| Validate UI at 720p/1080p/1440p/4K and multiple DPI settings | a look on real screens, and the mixer strip overlaps those tests found (clip over pan, trim over mute and clip) | the owner's machine, devices or eyes |

### 12. Plugin architecture and marketplace

| Box | What is left | Waits for |
|---|---|---|
| Define versioned plugin manifest, capability model, SDK and stable host interface | an SDK crate published apart from the host, templates for other languages, and the owner's acceptance of ADR-0215 | code |
| Evaluate WASM sandbox for control-plane extensions and isolated native processes for … | the evaluation (wasmtime is allowed since 2026-12-22) | code |
| Implement plugin lifecycle, permissions, resource quotas, crash containment and … | the app with a real installed plugin; Linux and macOS (unconfined launcher, no plugin offered); a plugin still runs with the user's rights; landed since this note: `31e5f407` | code |
| Implement signed package verification, hashes, trusted registry configuration, … | an install, update and uninstall control in the app, a single-file package reader, the registry's operator and keys and a network source (owner), and offline behaviour beyond reading what is installed | an owner decision, an account or counsel |
| Implement example source, audio effect, widget and destination plugins | protocol 1 carries no frames, samples or packets, so no example feeds media to Open Record; no published templates; landed since this note: `3c5d1798`, `6921ef33` | code |
| Threat-model marketplace supply chain and prevent arbitrary silent code execution | the marketplace's supply chain (registry operator, key custody, admission), and an AppContainer or restricted token for process plugins | an owner decision, an account or counsel |

### 13. Performance, reliability and security

| Box | What is left | Waits for |
|---|---|---|
| 13.1e.3 The app owns and feeds the media metrics and shows them | on screen; the canvases other than the program's are not read; a rav1e recording on its own pipeline has no capture-to-output figure; landed since this note: `14ae27c8` | the owner's machine, devices or eyes |
| 13.2e Not verified live | a display turned off and a locked session, tested with fakes only (one display state report was received at registration). A window raised in Z order by `SetWindowPos`, not moved, shown or activated, gave no event the tracker … | the owner's machine, devices or eyes |
| Implement opt-in adaptive resource policy | a real load relieved by the steps, real monitor and meter readings crossing the limits | the owner's machine, devices or eyes |
| Threat-model capture, credentials, browser sources, chat, plugins, updates and local IPC | the owner's review; minimised privileges for process plugins (12.6); landed since this note: `8c3b050f`, `3812b1e5` | an owner decision, an account or counsel |
| Run dependency audit, license checks, fuzzing of parsers and IPC, malformed media tests … | coverage-guided fuzzing, SRT, the chat providers, the Media Foundation readers and the packet store's records; cargo-audit (14.1b); landed since this note: `c68b1a46` | code |

### 14. Testing and CI/CD

| Box | What is left | Waits for |
|---|---|---|
| 14.1b cargo-audit (cargo-deny already checks RustSec advisories) and cargo-nextest once the … | settled by ADR-0325: cargo-deny replaces cargo-audit, `cargo test` stays | code |
| Add domain unit tests, adapter contract tests, integration tests, property tests, UI … | every kind of test exists; the lane decides whether the box is met | code |
| Configure release packaging | the Windows part is checked through a whole life in CI (ADR-0325); the rest is under "After V1" | code |
| Implement signing/notarization where credentials exist | a Windows certificate; `sign.ps1` waits for it (ADR-0325) | an owner decision, an account or counsel |
| 14.8b SBOM | the bill of materials is made (ADR-0325); upgrade and rollback between two published releases | a published release |

### 15. Benchmarks and acceptance

| Box | What is left | Waits for |
|---|---|---|
| Measure idle, preview-only, 1080p60, 1440p60, 4K60, mobile-only, dual canvas, … | `tools\bench\owner-run.ps1 harness`, then `app` and `obs` for each scenario, on an idle machine | the owner's machine, devices or eyes |
| Measure output quality using suitable objective metrics (VMAF/SSIM/PSNR) and visual review | the software encoder is measured; `tools\bench\owner-run.ps1 quality` for NVENC | the owner's machine, devices or eyes |
| Run repeated trials, record duration, variance, OS, hardware, driver, versions and raw … | the harness records all of it; the runs on an idle machine and the hardware GPU | the owner's machine, devices or eyes |
| Proposed initial goals (not guarantees) | `docs/benchmarks/budgets.json` holds the budgets; those relative to a baseline need the first idle run | the owner's machine, devices or eyes |

### 16. Documentation and release readiness

| Box | What is left | Waits for |
|---|---|---|
| Complete professional README with actual capabilities, screenshots, architecture, build … | the screenshots listed in the README | the owner's machine, devices or eyes |
| Publish alpha, beta and stable only when their respective acceptance gates pass | the gates below | a published release |

### 17. Instant Delay Engine

| Box | What is left | Waits for |
|---|---|---|
| 17.1a ADR-0089 accepted by the owner, with answers to its open questions (sequence headers … | its answers are applied (ADR accepted 2026-12-22) | code |
| 17.2c Program pipeline hook | the replay buffer keeps a store of its own and never holds the hook (17.2d), and the cost of a woken store on the fan-out is not measured (17.11a) | code |
| 17.2d The replay buffer of 8.3 delivered as a cursor of the store (save the last N seconds … | that store is the replay buffer's own, not the shared store behind the program's hook (`Holder::Replay` is never held), so a delay and the replay buffer keep two copies | code |
| 17.3b Windows I/O chosen by benchmark (overlapped I/O or an I/O thread, unbuffered or cached, … | the real `RingFile` and store under the benchmark (the harness repeats their I/O), frame times of the app or a game, an idle machine, overlapped I/O (it needs FFI the storage crate forbids) | the owner's machine, devices or eyes |
| 17.3e Folder choice, size estimate and free-space check before activation (with 8.4b), … | the size estimate is not shown before activation, no low-space warning on screen while delayed, and no test shows the ring file kept out of recordings and crash reports; landed since this note: `58325723` | code |
| 17.4a Output timeline per cursor | encoder packets from NVENC or Media Foundation (only rav1e and synthetic packets in tests), and 120 fps | code |
| 17.4b Splice rules | a real platform's ingest | an owner decision, an account or counsel |
| 17.5b Activation and increase | the controller is built and tested; the app's Instant Delay builds a delay at Go Live only | code |
| 17.5c Decrease | no clip writer, and not in the app (a lowered delay applies from the next Go Live) | code |
| 17.5d Return to live, immediate or gradual, behind a configurable confirmation | the app's Instant Delay does not change a running stream's delay, so return to live does nothing while live | code |
| 17.5e Stopping with content pending | none of it in the app; Stop ends the delayed stream at once | code |
| 17.6a Leak guard between cursor and lane, independent of the scheduler | a privacy test that decodes time-marked media at a loopback receiver under reconnects and configuration changes | code |
| 17.6b Fail-closed fallback order (valid delayed data, allowed flashback, emergency slate, … | no flashback or slate is prepared on the app's path | code |
| 17.6c Emergency slate and silent AAC frames prepared when the stream profile is set, matching … | the slate prepared when the stream profile is set (composition root), and NVENC or Media Foundation H.264 slates, whose headers are not checked | code |
| 17.7a Smart Flashback | the controller playing a chosen flashback, the REPLAY marker, a UI for marks and exclusions; not in the app | code |
| 17.7b Custom Media and a BRB scene as filler, pre-encoded to the stream profile or composed … | nothing in the app | code |
| 17.7c Smart Skip of marked or detected spans (menus, matchmaking, loading, BRB) | detection of spans, the controller making a jump, a UI for marks; not in the app | code |
| 17.7d Slow motion and time-stretched catch-up (x1.05 to x2) with pitch-corrected audio | nothing in the app; optional | code |
| 17.8a A delay and a cursor per destination over one store per compatible profile, and a … | not in the app, where one delay applies to every channel (ADR-0258) | code |
| 17.8b Competitive Protection | not in the app or the Settings page | code |
| 17.8c Isolation | per-destination cursors in the app's delayed Go Live, and a slow destination measured against a real store under load | code |
| 17.9a Every routed source delayed with the video by default (the streamed AAC mix stored with … | the offset at a splice on the app's path, decoded at a receiver | the owner's machine, devices or eyes |
| 17.9b Sources kept live (microphone, music, alerts), per bus or per destination, behind a … | the audio engine making the two mixes (9.4b), a Media Foundation adapter of the port, a mixed track through a real lane; not in the app | code |
| 17.10a Quick control in the transport bar | the delay changes only from the next Go Live (ADR-0258), so time left to build, Return to live and the degraded indicator have no running controller behind them; not seen on screen | code |
| 17.10b Settings | per-destination delays, storage mode, RAM and disk budgets with the size estimate, filler, emergency media, return policy, audio options, profile and failure behaviour; landed since this note: `58325723` | code |
| 17.10c User presets | binding one preset to a shortcut (a shortcut applies the next preset); landed since this note: `804c401c` | code |
| 17.10d Shortcuts | the commands change a running stream only from the next Go Live | code |
| 17.10e Keyboard navigation, screen reader labels and a confirmation before a large drop in … | a real screen reader | the owner's machine, devices or eyes |
| 17.11a Benchmark protocol of the specification (§ 15, scenarios B1 to B13) run on Windows … | the runs B1 to B13 on an idle machine | the owner's machine, devices or eyes |
| 17.11b Long sessions of 2, 8 and 24 h with a 20-minute delay | sessions of 2, 8 and 24 hours | the owner's machine, devices or eyes |

## Doing this review again

Before each gate: list the unchecked boxes of `TASK.md`, look for each
one's evidence in the code and not in its note, run `gh issue list`,
`gh run list --workflow ci --branch main` and `cargo deny check`, and pin
the page to the commit read. A box may leave this page ticked, or moved
by the owner; never otherwise.
