# Checks for the owner

What only the owner can do or decide, each thing once, the most important
first. The development sessions open no app window, open no real device,
install nothing and never use the graphics card's encoder, so none of the
checks below has been made unless its line says so. The state is that of
commit `4fd3d107` (2026-12-23), read again at `932a42ce`.

**How to use it.** Tick a line, or tell the next session, once it is
done; a failure is worth more than a success, so say what you saw.
Commands are for PowerShell in the repository folder. "The app" is:

```powershell
cargo run -p openrecord-desktop --release
```

**Already answered, no longer asked** (2026-12-22): every decision record
written until that day is accepted; Opus, wasmtime, SRT, WHIP, WebView2,
ring and resvg are allowed; V1 is Windows first; one instance; panels may
open in their own window on a click; Competitive Protection covers every
public platform; the camera format on air wins; the lower-delay shortcut
is Ctrl+Shift+J.

## 1. What blocks a release today

- [ ] **Record a display, then a window, ten seconds each, and play both
  files.** The picture is there. Until `6c3a8b7b` displays and windows
  were missing from Record and Go Live with NVENC and from the virtual
  camera, while the preview showed them. Tests on the software renderer
  show the repair; NVENC has not been run since.
- [ ] **Record with a microphone.** Settings > Audio > Sources, add it,
  record ten seconds and play the file. No microphone has ever been
  opened by Open Record.
- [ ] **Name the copyright holder**: your full legal name or a company,
  and the country. The licence draft cannot take effect without it.
  ([who owns what](licensing/ownership-and-contributions.md#what-the-owner-decides))
- [ ] **Turn on private vulnerability reporting**: GitHub > Settings >
  Advanced Security (or `gh api -X PUT
  repos/BuuDevOff/OpenRecord/private-vulnerability-reporting`). It is off
  (read on 2026-12-23), so the link `SECURITY.md` gives does not work.
  Then choose the contact address and confirm the response times that
  page still marks as drafts.
- [ ] **Accept or change the gates** of the alpha, the beta and the
  stable release: [release gates](progress/release-review.md#release-gates).

## 2. In the app, on this computer (about an hour)

Recording and files:

- [ ] Record with NVENC, Pause, Resume, Stop. The paused span is left out
  and the time under Record stops meanwhile.
- [ ] Record a scene with a display and a colour, then one whose only
  window is closed. The first shows the scene from its first picture; the
  second is black and the line under Record says that no source is drawn.
- [ ] Record into MKV, MP4 and MOV, then into MKV with a track in Opus,
  one in FLAC and one in PCM (Settings > Audio), and split a recording
  by one minute (Settings > Recording). Every file plays with its sound
  in your player.
- [ ] Several NVENC encoders at once: choose a constant bitrate
  (Settings > Output), PC and Mobile (Settings > Video) and Both
  (Settings > Recording > Canvases and tracks), then record while you
  stream to a test destination whose Stream section asks for another
  bitrate. Two files and the stream are whole, at the bitrates chosen;
  say if a start was refused.
- [ ] With a display plugged into the motherboard, on the processor's
  own graphics: record it with NVENC and say what the file shows. No
  test passes a frame between two graphics cards.
- [ ] Record a screen that does not move for a minute with 5 B-frames
  (Settings > Output). The recording goes on. (`1c09d891`)
- [ ] Press Win+Ctrl+Shift+B while a preview shows, then Record. It
  records without a restart. (`22e08fcf`)
- [ ] Save a replay while recording and close the window at once. The app
  waits and the replay is whole. Then close it while recording and
  streaming to a local server: the file is whole. (`20d0f578`, ADR-0265)
- [ ] Library (Ctrl+Shift+L): Convert to MP4, Export stems and Delete on
  recordings made for it. The deleted one is in the Recycle Bin and can
  be restored.
- [ ] End `openrecord.exe` in Task Manager while it records, then start it
  again: the report lists the recording and Repair to a copy gives a file
  that plays. Try Dismiss… on one that cannot be kept.
- [ ] Record to a small partition or USB drive until it is full. The app
  says that space is low, stops by itself, and the file plays.

Sound:

- [ ] Monitor one input with headphones (its **Mon** button). It is heard,
  and no feedback starts when you change the default device. (ADR-0254)
- [ ] Settings > Audio > Sources: add an application that plays sound and
  record it alone. Desktop Audio also holds it, so mute that one.
  (ADR-0323)
- [ ] Listen to each effect on your voice, and check that a clap lines up
  with the picture; if not, set the source's delay. (ADR-0155)
- [ ] Unplug the headset or the microphone while recording, then plug it
  back. The recording goes on; say whether its sound comes back.
- [ ] Leave a recording with real devices running for an hour. The sound
  is still in time at the end.

Scenes:

- [ ] Studio mode (Ctrl+Shift+S): Transition with a fade, a wipe and a
  stinger folder, on both canvases, while recording. The file shows them.
- [ ] One of each source you use: video file and playlist with their
  sound, text, slideshow, a web page, a network video, the chat widget,
  the alert widget with **Test alerts**.
- [ ] A game in full screen, through a window source's **Full-screen
  game**. It shows, goes when you leave the game and comes back. Say which
  game, and whether its anti-cheat refused.
- [ ] A window that protects itself (a banking app, a DRM video): it is
  black or left out, and the source says Protected or Excluded.
- [ ] A projector on a second display: edges, Escape, and unplugging it.
  (ADR-0334)
- [ ] With an HDR display: a scene with that display recorded and played
  on an SDR one keeps its white and its colours. (ADR-0303)

Window and settings:

- [ ] Look at every tab and Settings page at 100 and 150 % interface scale
  and in the smallest window, in Dark Glass and Light Glass, over a white
  and a black desktop. The text stays readable and nothing overlaps.
- [ ] In French (Settings > General > Language): the pages read naturally.
  The French was not read by a native speaker.
- [ ] Pull the chat and the mixer out into windows of their own, move
  them to another display, at another Windows scale if you have one,
  close the app and start it again. (ADR-0315)
- [ ] With Narrator, reach Record, a scene, a mixer strip and Settings
  from the keyboard alone.
- [ ] Settings > Advanced: export, import, then reset, restarting after
  each. The old files are kept beside the new ones and after the reset the
  stream keys are gone from Credential Manager. (ADR-0159)
- [ ] Turn on **In background** for one shortcut (Settings > Hotkeys),
  put another window in front and press it. It works.
- [ ] A plugin: build, sign and install the `widget` template as its
  [README](../templates/plugins/README.md) says, turn it on and add it
  to a scene as a Plugin source. Its text counts up.
- [ ] Start `openrecord --safe-mode` once: a strip above the tabs says
  so, and the saved scenes are back at the next normal start.

Virtual camera and installer:

- [ ] The virtual camera, by the
  [owner's test plan](adr/0033-virtual-camera-self-install.md#owners-test-plan)
  of ADR-0033: the permission prompt, the camera in the Camera app and in
  one meeting application, a rename, the removal. The install has run on
  this machine; no application has shown the camera yet.
- [ ] The installer, from the artifacts of a `release` run started by
  hand (`gh workflow run release.yml`, which publishes nothing):
  install, start, turn on system notifications (Settings > General), put
  another window in front and let a recording be converted (Settings >
  Recording): the toast shows. Then uninstall. Only an installed copy
  can show a toast (ADR-0247); the installer's whole life is checked in
  CI only.
- [ ] The [eight pictures of the README](assets/screenshots/README.md),
  about 20 minutes.

## 3. With an account or a real server

- [ ] **One Go Live to a test channel**, with a saved key, for ten
  minutes: the picture and the sound are right on the platform, and Stop
  ends it cleanly. No platform has ever received a stream from Open
  Record.
- [ ] The same with an Instant Delay of 60 seconds: say what the platform
  shows while the delay builds, and after a drop of the network.
  (ADR-0282, ADR-0300)
- [ ] Register Open Record with Twitch, YouTube, Kick and X as
  [OAuth](accounts/oauth.md) says and fill `oauth-providers.json`. Then
  Connect, set a title, Go Live, and Disconnect on a test account. Without
  it, titles, YouTube and Kick chats, and writing to Twitch do nothing.
- [ ] Open the chat on a live test channel: messages, badges, emote
  pictures, one message sent, one alert. Correct what
  [chat providers](accounts/chat-providers.md) marks *to verify*: it was
  written without reading the platforms' pages.
- [ ] Twitch with a VOD track (Settings > Audio > Channels and VOD): the
  recorded broadcast has the other mix. No official page was found that
  promises it. (ADR-0181)
- [ ] One SRT and one WHIP session to a real server, or a line in the
  release notes that says neither was tried. (ADR-0312)

## 4. Commands for the hardware

Nothing private should be on screen; close other work first. What each one
opens is in the [hardware test plan](testing/hardware-test-plan.md).

- [ ] NVENC and the program, with a stream that joins and leaves:
  `cargo test -p openrecord-desktop --release -- --ignored --nocapture --test-threads=1 program_live`
- [ ] A camera, then a capture card, then the same as a source in a scene,
  unplugged and plugged back:
  `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`
- [ ] The sound devices; the second turns on the microphone's light, the
  third plays half a second of silence:
  `cargo test -p openrecord-audio-devices --test wasapi_details_live -- --ignored`,
  `cargo test -p openrecord-audio-devices --test wasapi_streams_live -- --ignored`,
  `cargo test -p openrecord-audio-devices --test wasapi_render_live -- --ignored`
- [ ] A web page through the system's WebView2, without a window:
  `cargo test -p openrecord-platform --test browser_source -- --ignored --nocapture`
- [ ] The compositor on the graphics card against its reference:
  `cargo test --release -p openrecord-compositor --test d3d11_compositor --test d3d11_parity --test d3d11_transitions --test d3d11_preview_parity --test scene_composer`.
  Blend modes, filters, stingers and HDR have tests on the software
  renderer only: judge them by eye in the app.
- [ ] HEVC under motion:
  `cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1 gpu_nvenc_hevc_motion`
- [ ] The Recycle Bin, with a file made for it on the system drive, on a
  USB drive and on a network share; only the first goes to the bin:
  `$env:OPENRECORD_RECYCLE_CHECK='<file>'; cargo test -p openrecord-platform --lib live_recycle_of_a_file_named_by_hand -- --ignored --nocapture`
- [ ] **An AMD or Intel encoder** (or say in the release notes that none was
  tried). `TASK.md` 7.1c.2 and 7.2b wait for this run. The owner's computer
  has an AMD graphics chip beside its NVIDIA card, so it can be made there;
  `OPENRECORD_TEST_CARD` keeps the NVIDIA card from being taken instead.
  Keep what it prints:
  `$env:OPENRECORD_TEST_CARD='amd'; cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_the_program`
  Then one recording in the app on a computer with an AMD or Intel card
  and no NVIDIA one.
- [ ] **On Windows 10 22H2** (or take it out of the release notes): one
  start, one recording, one Go Live.

## 5. Measurements, on an idle computer

- [ ] The harness, NVENC included (about 80 minutes alone):
  `tools\bench\owner-run.ps1 build`, then
  `tools\bench\owner-run.ps1 harness`. The first idle run becomes the
  baseline the budgets are read against.
- [ ] Open Record beside OBS Studio 33.0.3, `S-02` first (about 40
  minutes): steps 3 to 8 of
  [the owner's runs](benchmarks.md#the-owners-runs-adr-0326). No
  comparison with OBS exists until then.
- [ ] The time a frame takes to compose on the graphics card, transitions
  included:
  `cargo test --release -p openrecord-compositor --test d3d11_measure --test d3d11_preview_measure -- --ignored --nocapture --test-threads=1`
- [ ] The quality of NVENC on a clip of yours:
  `tools\bench\owner-run.ps1 quality -Clip <a video>`
- [ ] Instant Delay with a game, B1 to B13:
  [how to run them](benchmarks/instant-delay.md).
- [ ] Long runs: 2, then 8, then 24 hours with a delay,
  `$env:OPENRECORD_DELAY_SOAK_HOURS='2'; cargo test --release -p openrecord-storage --test delay_long_session -- --ignored --nocapture`,
  and 30 minutes of recording and streaming,
  `$env:OPENRECORD_SOAK_MINUTES='30'; cargo test --release -p openrecord-streaming --test soak -- --ignored --nocapture recording_and_streaming_stay_bounded_for_minutes`
- [ ] Multitrack files in DaVinci Resolve, Premiere Pro and VLC:
  `$env:OPENRECORD_KEEP_MEDIA='1'; cargo test -p openrecord-muxing --test multitrack_layouts -- --nocapture`,
  then section 5 of
  [multitrack compatibility](architecture/multitrack-compatibility.md).

## 6. Decisions

Release and law:

- [ ] The final licence with counsel: governing law (`LICENSE` 8.1), the
  reach of 3.6, a conversion to open source with time, the trademark
  policy; and a CLA, a DCO or neither for contributors.
- [ ] The patent questions of H.264, HEVC and AAC, and four licence
  questions: [codecs](licensing/codec-patents-and-redistribution.md#owner-decisions),
  [dependencies](licensing/dependency-license-matrix.md#owner-decisions).
- [ ] A Windows signing certificate, or a release that says it is unsigned.
  With the secrets `WINDOWS_CERTIFICATE` and
  `WINDOWS_CERTIFICATE_PASSWORD` in the repository, the release signs by
  itself.
- [ ] Protect `main` once nobody pushes straight to it any more:
  `bash tools/github/protect-main.sh` shows the rules, `--apply` sets them.
- [ ] Updates are checked by SHA-256 but not signed, and the elevated
  camera setup trusts a folder the user can write to: accept both for the
  alpha, or ask for a fix first.
  ([gaps](security/threat-model.md#7-gaps-most-serious-first))

Decision records written on or after 2026-12-22 that still say Proposed,
to accept or to send back (the [index](adr/README.md) links them):

- [ ] Instant Delay: ADR-0300 (changed while live), ADR-0301 (clips and
  replays), ADR-0302 (profiles and storage).
- [ ] Encoding: ADR-0310 (Opus), ADR-0321 (scenes without NVENC),
  ADR-0324 (Media Foundation reaches the AMD and Intel encoders, without
  AMD's own kit) and ADR-0330 (the graphics card's encoder), ADR-0340
  (sound starts and ends with the picture).
- [ ] Scenes and capture: ADR-0284 (mirrored items), ADR-0291
  (transitions, Mobile Program), ADR-0293 (scale filters), ADR-0295
  (sources stay on air), ADR-0296 (camera formats), ADR-0303 (HDR),
  ADR-0304 and ADR-0333 (sound of videos, network sources), ADR-0313
  (browser sources), ADR-0331 and ADR-0332 (widgets and one set of
  inputs), ADR-0334 (projectors).
- [ ] Sound: ADR-0323 (sources in Settings, keyed nodes, device outputs).
- [ ] Streaming, chat and accounts: ADR-0280 (chat pictures), ADR-0305
  (chats written to), ADR-0312 (SRT and WHIP), ADR-0341 (platform rules
  and titles).
- [ ] Plugins: ADR-0290 (install from files), ADR-0306 (media protocol),
  ADR-0311 (component sandbox), ADR-0320 (Marketplace).
- [ ] App and project: ADR-0294 (reasons in French), ADR-0314 (one
  instance and your defaults), ADR-0315 (panels in windows), ADR-0322
  (library index), ADR-0325 (audits and releases), ADR-0326 (OBS
  baseline).

How it should behave:

- [ ] When the capture or the encoder fails while live, the stream ends
  and says why. Should it start again by itself?
- [ ] When the sound cannot start, only Record says so. Should the Live
  screen say it too?
- [ ] Does Open Record run a plugin registry? If so, who holds its key,
  and on [what terms](security/plugin-supply-chain.md#what-a-registry-has-to-do-before-open-record-names-one)?
  Until then the Marketplace browses only a registry the user names.
- [ ] How a user trusts a plugin's publisher from the interface (today by
  editing `plugin-trust.json`), and whether a plugin may be one file.
- [ ] Audio plugins such as CLAP and VST3: after V1, or never. The licence
  statements to check first are in
  [audio plugins](architecture/audio-plugins.md#8-open-questions-for-the-owner).
- [ ] TikTok is a landscape platform in the catalog, so it gets the PC
  canvas by default; only Instagram gets the Mobile one. Right?
- [ ] The rest of the audio specification stops inside its section 6. If
  there is more, send it: it becomes new tasks.
