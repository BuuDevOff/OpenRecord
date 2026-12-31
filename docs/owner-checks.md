# Checks for the owner

What only the owner can do or decide, each thing once, the most important
first. The development sessions open no app window, open no real device,
install nothing and never use the graphics card's encoder, so none of the
checks below has been made unless its line says so. The state is that of
commit `bcc56c22` (2026-12-23).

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
  record ten seconds and play the file. Your voice was heard in the streams
  of 2026-12-28.
- [ ] **Name the copyright holder**, if you want a legal name or a company
  on the licence: it names the account `BuuDevOff` today, and a licence is
  easier to enforce for a person or a company.
  ([who owns what](licensing/ownership-and-contributions.md#what-the-owner-decides))
- [ ] **Confirm the response times** `SECURITY.md` still marks as drafts.
  Reports go to admin@openrecord.studio since 2026-12-27; GitHub's private
  vulnerability reporting is off and nothing links to it.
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
- [ ] Settings > Advanced: choose the AMD graphics and record, then the
  NVIDIA card and record again. Settings > Output names the encoder of the
  card chosen, or says why that card gives none and which one is used
  instead. Both files play. Only made-up cards were tried. (ADR-0345)
- [ ] Settings > Recording: VP9, at 1280×720 and 30 fps, for ten minutes
  into MKV or WebM. The file plays with its sound; say how long it
  took to finish and whether pictures are missing. (ADR-0343)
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
- [ ] In the mixer, press the headphones of your microphone, hear yourself, and
  press again: it stops. Then hear two sources and press **Stop listening**.
- [ ] Unplug a headset you listen on: its strip says so, and offers the others.
- [ ] Record a track that stays silent for a minute, then speak: the first word is
  whole and in time.
- [ ] Record a scene where nothing moves, then move a source and change a filter:
  each change shows at once in the file.
- [ ] Record a scene with a video file: it plays, loops and seeks as before.
- [ ] Listen to each effect on your voice, and check that a clap lines up
  with the picture; if not, set the source's delay. (ADR-0155)
- [ ] Unplug the headset or the microphone while recording, then plug it
  back. The recording goes on, a notification names the input, and another
  says that its sound is back; say whether it is.
- [ ] Leave a recording with real devices running for an hour. The sound
  is still in time at the end.

Scenes:

- [ ] Studio mode (Ctrl+Shift+S): Transition with a fade, a wipe and a
  stinger folder, on both canvases, while recording. The file shows them.
- [ ] A stinger whose folder is gone: choose one, close Open Record, rename
  its folder, start again. The studio row says that a cut is drawn, and
  why. Give the name back, choose Fade, then Stinger: it plays again.
- [ ] One of each source you use: video file and playlist with their
  sound, text, slideshow, a web page, a network video, the chat widget,
  the alert widget with **Test alerts**. Speech in an MP4 stays with the
  lips, in the preview and in the file.
- [ ] Edits while recording: a display's cursor switched off and on, its
  region changed, a camera's format changed, files of a playlist added,
  moved and removed. The picture may stand still for a moment; it does not
  go. The last file removed, the source asks for videos.
- [ ] The same camera twice in one scene, in two formats: both show a
  picture, and the source added first gets its format, after a restart
  too.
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
- [ ] Settings > Hotkeys: give a key to **Show scene 1 of the list**,
  switch it on in the background, and press it in a full-screen game while
  recording. The file changes scene.
- [ ] A plugin: build, sign and install the `widget` template as its
  [README](../templates/plugins/README.md) says, turn it on and add it
  to a scene as a Plugin source. Its text counts up.
- [ ] Start `openrecord --safe-mode` once: a strip above the tabs says
  so, and the saved scenes are back at the next normal start.

Virtual camera and installer:

- [ ] The virtual camera, by the
  [owner's test plan](adr/0033-virtual-camera-self-install.md#owners-test-plan)
  of ADR-0033: the permission prompt, the camera in the Camera app and in
  one meeting application, a rename, the removal. Its
  files are on this machine since 2026-12-22, and no session saw how the
  prompt went. On 2026-12-24 the owner reported that the camera works in
  the Windows Camera app, and on 2026-12-27 in Discord and other apps they
  did not name. Left: the rename and the removal.
- [ ] The virtual camera found by programs already open, by the
  [steps of ADR-0426](adr/0426-the-virtual-camera-is-listed-before-it-is-turned-on.md#steps-to-try-it):
  before it is turned on, the first time it appears, after a restart of
  Windows, and gone once its component is removed.
- [ ] The installer (ADR-0371), from the artifacts of a `release` run
  started by hand (`gh workflow run release.yml`, which publishes
  nothing): the permission prompt, an update over 0.1.0-alpha.2, then
  start, turn on system notifications (Settings > General), put
  another window in front and let a recording be converted (Settings >
  Recording): the toast shows. Then uninstall. Only an installed copy
  can show a toast (ADR-0247); the installer's whole life is checked in
  CI only.
- [ ] The `or` command (ADR-0448), after an installation: open a new
  terminal, type `or plugin`, add a plugin by its GitHub link or its folder,
  find it in the Marketplace tab, install it, then `or plugin delete` it.
- [x] The [pictures of the README](assets/screenshots/README.md), taken on
  2026-12-25 and 2026-12-27 with made-up scenes and channels.

## 3. With an account or a real server

- [x] **One Go Live to a real channel.** Done on YouTube, Twitch and Kick,
  each set up and tried, reported by the owner on 2026-12-28: they work, and
  YouTube's was said to be stable. Length, bitrate and codec were not noted.
  The other platforms are still to try.
- [ ] The same with an Instant Delay. Done on YouTube, reported by the owner
  on 2026-12-28: it works. Left, with a delay of 60 seconds: say what the platform
  shows while the delay builds, and after a drop of the network.
  (ADR-0282, ADR-0300)
- [ ] The same with your microphone kept live (Settings > Instant Delay,
  Balanced): your voice comes at once and the picture later. Then the
  emergency protection: nothing recent leaves until you choose a delay.
  (ADR-0243, ADR-0302)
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

- [x] (Done on 2026-12-28.) NVENC and the program, with a stream that joins and leaves:
  `cargo test -p openrecord-desktop --release -- --ignored --nocapture --test-threads=1 program_live`
- [ ] A camera, then a capture card, then the same as a source in a scene,
  unplugged and plugged back:
  `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`
- [ ] The sound devices; the second turns on the microphone's light, the
  third plays half a second of silence:
  `cargo test -p openrecord-audio-devices --test wasapi_details_live -- --ignored`,
  `cargo test -p openrecord-audio-devices --test wasapi_streams_live -- --ignored`,
  `cargo test -p openrecord-audio-devices --test wasapi_render_live -- --ignored`
- [x] (Done on 2026-12-28.) A web page through the system's WebView2, without a window:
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
- [ ] **On Windows 10 22H2** (or take it out of the release notes): one
  start, one recording, one Go Live.

An Intel card and an RTX 40 are in the
[checklist for hardware nobody here has](testing/hardware-checklist.md).

## 5. Measurements, on an idle computer

- [ ] The harness, NVENC included (about 80 minutes alone):
  `tools\bench\owner-run.ps1 build`, then
  `tools\bench\owner-run.ps1 harness`. The first idle run becomes the
  baseline the budgets are read against.
- [ ] Open Record beside OBS Studio 33.0.3, `S-02` first (about 40
  minutes): steps 3 to 8 of
  [the owner's runs](benchmarks/protocol.md#the-owners-runs-adr-0326). No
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
- [ ] Multitrack files in VLC (DaVinci Resolve and Premiere Pro are done):
  `$env:OPENRECORD_KEEP_MEDIA='1'; cargo test -p openrecord-muxing --test multitrack_layouts -- --nocapture`,
  then section 5 of
  [multitrack compatibility](architecture/multitrack-compatibility.md).

## 6. Decisions

Release and law:

- [ ] Decide a policy for the name and the logo: the MIT License, chosen on
  2026-12-25, covers the code only.
- [ ] The patent questions of H.264, HEVC and AAC, and four licence
  questions: [codecs](licensing/codec-patents-and-redistribution.md#owner-decisions),
  [dependencies](licensing/dependency-license-matrix.md#owner-decisions).
- [ ] Windows signatures: SignPath Foundation did not accept the project
  (2026-12-31). Choose another way, or stay unsigned. Until then a release says
  it is unsigned.
- [x] (Done on 2026-12-28.) `main` is protected: `tools/github/protect-main.sh`.
- [ ] Updates are checked by SHA-256 but not signed, and the elevated
  camera setup trusts a folder the user can write to: accept both for the
  alpha, or ask for a fix first.
  ([gaps](security/threat-model.md#7-gaps-most-serious-first))

- [ ] The decision records the [index](adr/README.md) still lists as
  proposed: accept them, or send them back. Every one written until
  2026-12-22 is accepted. They are 0342 (sound from plugins), 0343
  (recordings in VP9), 0345 (keys of the rail and the preview, the card and
  the threads), 0346 (a plugin in one file, news from the registry), 0347
  (CI in shares), 0348 (titles sent once the stream runs), 0349 (software
  encoders at their limits), 0351 (a copy of the settings files of an
  older version) and 0360 (AV1 on NVIDIA cards).

How it should behave:

- [ ] When the capture or the encoder fails while live, the stream ends
  and says why. Should it start again by itself?
- [ ] When a stream starts without sound, a notification says so
  (`61de5d4b`). Is that enough, or should the Live screen say it too?
- [ ] Four answers about Instant Delay that were built and never put to
  you: no new sequence header during a connection, a delay file that is
  not encrypted, a queue that is not purged when a delay starts, and a
  Replay Loop with the sound it was broadcast with.
  ([the table](architecture/instant-delay.md#18-the-open-questions-of-adr-0089-as-built))
- [x] Open Record runs a plugin registry: the site, which holds its key
  (2026-12-30, ADR-0448). Keep `registry.key` in the server's backups: without
  it, a new version of Open Record is needed.
- [ ] How a user trusts a plugin's publisher from the interface (today by
  editing `plugin-trust.json`).
- [ ] Audio plugins such as CLAP and VST3: after V1, or never. The licence
  statements to check first are in
  [audio plugins](architecture/audio-plugins.md#8-open-questions-for-the-owner).
- [ ] TikTok is a landscape platform in the catalog, so it gets the PC
  canvas by default; only Instagram gets the Mobile one. Right?
- [ ] The rest of the audio specification stops inside its section 6. If
  there is more, send it: it becomes new tasks.

## 7. The installer in another folder (ADR-0469)

No development session ran the installer with administrator rights: the
checks of the folder ran on real folders with the rights of an account,
and the page ran without a window. The release workflow runs part 4 of
`tools/release/windows/check-installer.ps1` on its runner. By hand, with
the `setup.exe` of a build of this branch, on a computer where Open Record
may be installed and removed (`D:` stands for a second disk in NTFS; use
`C:` if there is none):

- [ ] Run the setup and accept the terms. **Install in** shows
  `C:\Program Files\Open Record`, the room the program takes and the room
  free on `C:`. Tab reaches the field and **Browse**; a screen reader
  names both.
- [ ] **Browse**, pick `D:\`. The field and the line under it show
  `D:\Open Record`, and the room is that of `D:`.
- [ ] Write a folder of your documents, then `\\server\share`, then
  `D:\Apps` after making `D:\Apps` in the Explorer. Each is refused with a
  sentence that says what to choose, and **Install** is off.
- [ ] As an administrator, make a link and choose it; it is refused as a
  link:

  ```powershell
  New-Item -ItemType Directory D:\or-real
  New-Item -ItemType Junction -Path D:\or-link -Target D:\or-real
  ```

- [ ] Install in `D:\Open Record`. Then, in a PowerShell that is not an
  administrator's:

  ```powershell
  $dir = 'D:\Open Record'
  $entry = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{76FCCBDD-5E3B-4559-A0E8-1D5934B2F15A}_is1'
  (Get-ItemProperty $entry).InstallLocation   # D:\Open Record\
  (Get-Acl $dir).Sddl   # O:BAG:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)
  'x' > "$dir\try.txt"                        # refused
  Rename-Item $dir 'Other'                    # refused
  Test-Path 'C:\Program Files\Open Record'    # False
  ```

- [ ] The Start menu opens the program from `D:\Open Record`. A new
  terminal answers `or --version`. In the app, the virtual camera installs
  and another app shows it.
- [ ] `setup.exe /SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1`, the
  command of an update: the program is still in `D:\Open Record`, and
  opens.
- [ ] Run the setup again and choose `C:\Program Files`. The program is in
  `C:\Program Files\Open Record`, `D:\Open Record` is gone, the shortcut
  and `or` open the new one.
- [ ] `setup.exe /VERYSILENT /DIR=D:\` moves it back without a window
  (no quotes around a folder that ends with `\`).
- [ ] Once from the built-in Administrator account, or on a computer
  where Windows does not ask for permission: install in `D:\Open Record`.
  The installer gives what it writes to the administrators and reads it
  back. If it ends with "This disk does not keep who may change a file",
  say so: the files belonged to the account.
- [ ] Uninstall from Windows' settings: `D:\Open Record` is gone, and the
  entry of the list too. Remove `D:\or-link` and `D:\or-real`.

To decide:

- [ ] The folder ends with `Open Record`, the name the published versions
  install under, not `OpenRecord` as the request said. Keep it?
- [ ] `D:\Apps` made by your account is refused, because your account can
  rename it. The other way is for the installer to take such a folder over
  (give it to the administrators). Wanted?
