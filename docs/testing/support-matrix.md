# Systems and backends: what ran, what did not, what blocks a release

Every operating system and backend Open Record has code for, with the
strongest evidence there is, for `TASK.md` 15.8. V1 is Windows first
(owner decision, 2026-12-22): Linux and macOS are under "After V1" in
`TASK.md` and block no V1 release. They have sections of their own below.

State on 2026-12-30. Update a row in the commit that changes its
evidence. The commands are in the
[hardware test plan](hardware-test-plan.md); the measured figures are in
[`../benchmarks.md`](../benchmarks.md).

**Evidence**, strongest first:

- **run**: ran on real hardware on Windows 11 Pro 10.0.26300 (AMD Ryzen 7
  7800X3D, NVIDIA RTX 3090 Ti). One machine: every "run" below is that one.
- **reported**: a person said it works, or a report the app sent shows that it
  ran, on that machine or another. Nobody checked the result here.
- **component**: the real Windows component ran in a test, without a
  device (WARP for Direct3D 11, Microsoft's software codecs, a loopback
  server).
- **virtual**: ran for real, on a virtual screen, sound device or machine (a
  container on this computer, GitHub's Ubuntu or GitHub's Mac), never on a
  desktop someone uses.
- **fakes**: only tested over stand-ins, or compiled and tested in CI.
- **untested**: the code exists and no test runs it.
- **none**: no code.

**Blocks** says which release cannot go out with the row as it is: the
alpha, the beta or the stable of the gates in
[`../progress/release-review.md`](../progress/release-review.md#release-gates).
"No" means the row is stated in the release notes instead.

## Operating systems

| System | Evidence | Blocks | What clears it |
|---|---|---|---|
| Windows 11 x64 | run | no | – |
| Windows 10 x64 | handled in code (capture border, loopback capture below build 20348). One error report shows that the app started there and could not make its recordings folder; no recording is known | beta | one start, one recording and one Go Live on Windows 10 22H2, or Windows 10 removed from the release notes |
| Windows N editions | untested: no Media Foundation until the Media Feature Pack is installed, so sound is recorded in Opus and RTMP and SRT streams are refused | no | stated in [the redistribution notes](../licensing/codec-patents-and-redistribution.md#media-foundation-on-windows-n-editions) |
| Windows on Arm | untested: not built, only its dependencies' licences are checked | no | not offered |
| Linux x64 (Wayland, X11) | virtual: the app opened on an X11 screen in a container, recorded, played and cut an H.264 file with an NVIDIA card, streamed it over RTMP to FFmpeg on the same computer, saved a replay, and played and exported an AV1 one; never on Wayland, GNOME or KDE | no (after V1) | one recording on a real desktop of each |
| macOS (Apple silicon, Intel) | virtual: the app opened on GitHub's Mac (Apple silicon) recorded its screen and sound, played and cut the file, and streamed over RTMP to FFmpeg on the same Mac; Intel is not built | no (after V1) | one recording on a physical Mac |

## Windows: capture

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| Windows.Graphics.Capture, displays | run: three displays, GPU textures and CPU copies | no | – |
| Windows.Graphics.Capture, windows | run: a window of the test's own | no | the owner's check "record a window with NVENC, and play the file" (the app's window path was repaired in `6c3a8b7b` and not tried since) |
| Windows.Graphics.Capture, a region | fakes and component | no | the ignored `wgc_region_live` |
| Game capture: the full-screen game in front, through Windows.Graphics.Capture | reported: clips of FiveM and Counter-Strike 2 by the owner, 11 of them read; Valorant and Garry's Mod work too, by the owner's word (2026-12-29) | no | a game left and followed again |
| DXGI Desktop Duplication | run: the primary display; never on a system without WGC | no | – |
| Cameras and capture cards, Media Foundation | reported: the owner's webcam was seen in a recording (2026-12-24); no capture card | beta, for capture cards | `mf_video_device_capture_live` with one capture card, or a line in the release notes |
| Hybrid laptops, a display on another adapter than the encoder | component: the bridge between two devices on WARP (`d3d11_bridge`); no test passes a frame between two graphics cards | no | the owner's check of a display plugged into the motherboard, recorded with NVENC |

## Windows: drawing and encoding

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| Direct3D 11 compositor and preview, NVIDIA | run, and against the CPU reference on WARP | no | – |
| Direct3D 11 compositor and preview, AMD and Intel | component (WARP); reported: sessions on an Intel HD 630 | beta | the compositor's tests on one GPU of each, or a line in the release notes |
| CPU compositor and preview | run | no | – |
| NVENC H.264 | run: RTX 3090 Ti, 1080p60 to 2160p | no | – |
| NVENC HEVC | run: 1080p60 of a nearly still screen; not under motion | no | `gpu_nvenc_hevc_motion` |
| NVENC AV1, GeForce RTX 40 and later (ADR-0360) | recorded once, not played back: its structures are checked against the published layouts and its settings by tests, and one report tells of a recording of 295 s at 1080p60 on an RTX 4090 (0.9.0-alpha.4, 2026-12-29), whose file nobody said was played | no | the test `av1` of `nvenc_live`, that recording played back and one stream, on such a card |
| NVENC on another NVIDIA generation, or a laptop | reported: H.264 on an RTX 4080, an RTX 4090 and an RTX 5070 (2026-12-29); no laptop is known | no | one recording on a laptop; the driver's own capabilities decide what is offered |
| Media Foundation, hardware (AMD AMF, Intel Quick Sync) | AMD, run: H.264 of an integrated Radeon through `a_graphics_card_encodes_the_program` (2026-12-28). Intel, never seen to run: eighteen reports of 0.9.0-alpha.4 from Intel graphics all encoded on the processor (ADR-0436). Without NVENC the app takes the H.264 encoder the graphics driver registers (ADR-0324, ADR-0330); one that fails its trial gives way to Microsoft's software one | beta, for a machine without NVIDIA | one recording from the app's window on an AMD GPU; the same test and one recording on an Intel GPU, or a line in the release notes that Intel is not verified |
| Media Foundation, Microsoft's software H.264 | component: encodes and decodes in tests, the app's own launchers included; the app takes it when neither NVENC nor a graphics card's encoder works | no | – |
| Media Foundation, Microsoft's software HEVC | untested: needs the HEVC Video Extensions | no | – |
| Media Foundation, Microsoft's software VP9, for recordings only (ADR-0343) | component: WebM and MKV recorded through the app's launcher and decoded, where the VP9 Video Extensions are installed; not from the app's window | no | – |
| A graphics card chosen in Settings > Advanced (ADR-0345) | fakes: made-up cards, WARP and Microsoft's encoder; never a computer with two cards | no | one recording with each card of a computer that has two |
| rav1e AV1 (software) | run | no | quality at equal bitrates in [`../benchmarks/harness.md`](../benchmarks/harness.md#quality-at-equal-bitrates-adr-0326) |

## Windows: sound

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| WASAPI loopback (what the computer plays) | run | no | – |
| WASAPI microphones and line inputs | reported: the owner's voice was heard in streams of 2026-12-28, and a microphone unplugged and plugged back during a recording works (2026-12-29) | no | `wasapi_streams_live` |
| WASAPI, one application (process loopback) | fakes | beta | `wasapi_streams_live` |
| WASAPI output (monitoring) | fakes | beta | `wasapi_render_live`, then headphones |
| Media Foundation AAC: mono, stereo and 5.1; 7.1 is refused, as the encoder has no 8-channel input | component | no | – |
| A WAV sound served on the network, and the sound of a plugin | component: servers and example plugins on this computer, heard in the mix of the engine over simulated devices | no | – |
| Opus (libopus, built with the program) | component: encodes in tests; no recording with it from the app's window | no | – |
| FLAC and PCM | component, read back by FFmpeg | no | – |

## Windows: streaming

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| RTMP and Enhanced RTMP | component: to servers on this computer, FFmpeg included; reported: real streams to YouTube, Twitch and Kick by the owner (2026-12-28), whose protocol was not noted | no | – |
| RTMPS | component: a server on this computer with a certificate of its own. A real stream to YouTube, which is RTMPS when the channel was added by signing in, works and is stable, reported by the owner on 2026-12-28 | no | – |
| SRT | component: servers on this computer, FFmpeg's libsrt included (`srt_publish`); no real server | no | one session to a real server, or a line in the release notes |
| WHIP | component: a server of the test's own on this computer (`whip_publish`); no other WebRTC software | no | the same |
| Twitch chat | component: a server on this computer (`twitch_chat`); never Twitch itself | no | the owner's check of a real channel |
| YouTube and Kick chat, titles and sign-in | component: servers on this computer; no platform, no real account | no | the owner's checks with an account |
| Instant Delay, by encoder | in [`../benchmarks/components.md`](../benchmarks/components.md#instant-delay-encoders-and-systems-taskmd-1711c). A real delayed stream to YouTube works, reported by the owner on 2026-12-28; its encoder was not noted | no | – |

## Windows: around the app

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| Virtual camera, Windows 11 (`MFCreateVirtualCamera`) | component: the source inside a test process. The component is installed on the owner's machine (its library, dated 2026-12-22, and its key were read there); the owner saw the camera work in the Windows Camera app on 2026-12-24, and reports it in Discord (2026-12-27) and in a browser (2026-12-29) | no | its rename and its removal |
| Virtual camera, Windows 10 | none: Windows 10 has no such interface | no | stated in the app |
| Credential Manager | component: keys stored, replaced, read and deleted in the real store of a CI machine made for the run (`os_credential_store_live`, the `credential-store` workflow); never from the app, nor on a user's machine | alpha | one destination saved with a key, then Go Live after a restart |
| Video files, Media Foundation's decoders | component: files the workspace writes, and HDR10 ones (`video_file_source`, `hdr_video_file`) | no | a decoder the system lacks is refused by name |
| Plugins in a process of their own, or in the sandbox | component: example plugins, started and supervised by tests (`process_plugin`, `plugin_launcher`); none written by someone else | no | the owner's check with an installed plugin |
| Recycle Bin, notifications, background shortcuts | fakes | no | the owner's checks |
| Installer and uninstaller | run in CI, on its Windows runner; never on a user's machine | alpha | the owner's install, start and uninstall |
| Update from one published release to the next | run in CI, on its Windows runner, for each version up to 0.8.3-alpha.3 | no | – |

## Windows: clips

| Backend | Evidence | Blocks | What clears it |
|---|---|---|---|
| Telling the game in front, the icon near the clock, starting with Windows | fakes; none was tried by hand | no | the owner's check with a game |
| Clips of the Mobile canvas | fakes: no real encoder | no | one clip of each canvas |
| Clips kept on the disk | component: files on this computer with made-up packets; never 20 minutes, never a real encoder | no | a 20-minute clip |
| Cut to the exact frame | run: NVENC H.264, two files of the app's own launcher included, the NVIDIA encoder through Media Foundation, Microsoft's H.264 and rav1e; not Matroska, a replay clip, or an AMD or Intel card | no | the owner's check on a clip |
| Vertical version | run: the same encoders, from a generated H.264 file | no | the same |

## Linux

Containers ran on Windows through WSL2, so the graphics drivers are not the
native Linux ones.

| Backend | Evidence | What is left |
|---|---|---|
| Capture on X11, displays, windows and regions | virtual | a real desktop |
| Capture on Wayland, portal and PipeWire | virtual: a stand-in for the desktop's portal | GNOME, KDE |
| Cameras, V4L2 | virtual: a virtual camera | a real camera or capture card |
| Sound, PulseAudio 16.1, PipeWire 0.3.65 and 1.4.2 | virtual devices | real devices. No ALSA alone, no JACK alone; 16 streams at most |
| Vulkan compositor | component: lavapipe, a software driver | a graphics card |
| NVENC H.264 and HEVC | RTX 3090 Ti through WSL2, from the app: 1080p60 with sound | the native driver; AV1 |
| VA-API H.264 and HEVC | AMD and NVIDIA through Mesa 22.3.6 over WSL2 | the native Intel and AMD drivers |
| AAC-LC by the installed FFmpeg, mono and stereo (ADR-0424) | in a container: its times, its delay and its sound read back by Open Record's decoder | a real desktop, a streaming platform, other distributions' FFmpeg |
| Video and sound files | AV1 on the processor; H.264 and HEVC through WSL2, by VA-API and by NVIDIA's NVDEC (RTX 3090 Ti; files, seeks, cuts) | a native driver. Through WSL2 an AMD GPU shows H.264 with 8×8 scaling matrices wrongly, in FFmpeg too. No HLS, DASH, field-coded H.264 or 10-bit H.264 |
| Web pages | Chromium, Chrome, Edge and Chromium's snap | Brave, Vivaldi. Flatpak browsers are not found |
| Virtual camera, v4l2loopback | virtual: read back by FFmpeg on GitHub's Ubuntu | a meeting application |
| Global shortcuts | virtual on X11; the Wayland portal over a stand-in | GNOME, KDE |
| Notifications, trash, staying awake, one instance | virtual | a real desktop, a removable drive |
| Update of an unpacked copy | component | an update between two published versions |
| Streaming from the app's window | virtual, NVENC through WSL2: RTMP to FFmpeg on the same computer, 793 pictures sent and received, with sound | a real desktop; a platform |
| Replays | virtual: 10.2 s saved and listed, decoded by FFmpeg | a real desktop; clips in a game |
| Locked session, screen saver, display off | component: a logind and a screen saver of the test's own; display off is untested | GNOME, KDE, a display turned off on X11 |

## macOS

Everything ran on GitHub's virtual Macs (Apple silicon, macOS 15 and 26).

| Backend | Evidence | What is left |
|---|---|---|
| Capture of displays, windows and regions, ScreenCaptureKit | virtual, scale 1; a display recorded from the app | a physical Mac, a Retina display. A screen source fails until macOS is told yes and the app is opened again |
| Cameras, AVFoundation | untested: these Macs have none | a camera |
| The computer's sound, macOS 14.4 or later | virtual: recorded from the app | a physical Mac; one application alone |
| Microphones and playback, Core Audio | virtual devices | real devices |
| Metal compositor | virtual: Apple's paravirtual device | a real graphics card |
| H.264, HEVC and AAC, VideoToolbox and AudioToolbox | virtual: 1080p60 H.264 with AAC recorded from the app | a physical Mac. Constant quality makes larger files than Apple's own setting |
| Video and sound files | virtual | a physical Mac |
| Cut to the exact frame, vertical version | virtual: both saved from the Library of a file the app had recorded, decoded by FFmpeg | a physical Mac |
| Web pages, WebKit | virtual, macOS 26 | macOS 13 to 15 |
| Global shortcuts | virtual | a physical Mac |
| Notifications | untested: sent, never seen shown | from the app bundle, on a physical Mac |
| Virtual camera | none: it needs an extension signed with a paid Apple account | – |
| Streaming from the app's window | virtual: RTMP to FFmpeg on the same Mac, 758 pictures sent and received, with sound | a physical Mac; a platform |
| Replays | virtual: 8.2 s saved while recording and 15.1 s from clips kept ready, decoded by FFmpeg | a physical Mac; clips in a game |
| Display turned off, locked session | virtual: both told, the preview stopped and came back when the display woke; a recording showed the screen again too | a physical Mac, its lid closed |
